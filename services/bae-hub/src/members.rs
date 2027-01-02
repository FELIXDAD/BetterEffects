//! Project-scoped invitations and per-installation grants. The data directory
//! is exclusive to one hub. Its lock plus the mutex below serialize redemptions
//! with revocation, including the atomic replacement on disk.
use crate::auth::{Auth, Grant};
use crate::config::{Access, generate_token};
use crate::{HubError, ProjectId};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use uuid::Uuid;

const LOCKOUT: Duration = Duration::from_secs(600);
const MAX_FAILURES: u8 = 5;
const MAX_PENDING: usize = 1024;
const MAX_MEMBERS: usize = 4096;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
enum Request {
    Invite {
        project: String,
        access: Access,
        hours: u16,
        uses: u16,
        #[serde(default)]
        version: Option<String>,
    },
    Redeem {
        project: String,
        ticket: String,
        name: String,
    },
    Members {
        project: String,
    },
    Remove {
        project: String,
        id: Uuid,
    },
}

#[derive(Clone, Serialize, Deserialize)]
struct Invitation {
    project: String,
    access: Access,
    expires: u64,
    remaining: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    version: Option<String>,
    ticket: [u8; 32],
    code: [u8; 32],
}

#[derive(Clone, Serialize, Deserialize)]
struct Member {
    id: Uuid,
    name: String,
    project: String,
    access: Access,
    key: [u8; 32],
    // Shared with live transports and in-flight WebSocket handshakes.
    #[serde(skip)]
    revoked: Arc<AtomicBool>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Records {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    retired: bool,
    invites: Vec<Invitation>,
    members: Vec<Member>,
}

/// One WebSocket owns this binding. No client-supplied field sets the
/// device ID and nothing about a live connection is written to disk.
pub(crate) struct Live {
    project: ProjectId,
    member: Option<(Uuid, Arc<AtomicBool>)>,
    client: OnceLock<bae_sync::ClientId>,
}

impl Live {
    pub(crate) fn revoked(&self) -> bool {
        self.member
            .as_ref()
            .is_some_and(|(_, flag)| flag.load(Ordering::Acquire))
    }

    pub(crate) fn accepts(&self, message: &bae_sync::Message) -> bool {
        use bae_sync::Message;
        match message {
            Message::Hello { client, .. } => self.client.get_or_init(|| client.clone()) == client,
            Message::Presence { client, .. } => self.client.get() == Some(client),
            _ => true,
        }
    }
}

struct State {
    records: Records,
    live: Vec<Weak<Live>>,
    failures: HashMap<IpAddr, (Instant, u8)>,
}

pub(crate) struct Membership {
    path: PathBuf,
    state: Mutex<State>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Error {
    Invalid,
    Forbidden,
    Expired,
    Locked,
    Storage,
    Full,
}

fn unix_time() -> Result<u64, Error> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .map_err(|_| Error::Storage)
}

fn digest(secret: &str) -> blake3::Hash {
    blake3::hash(secret.as_bytes())
}

fn pairing_code() -> String {
    // Use the random first four bytes, avoiding the UUID version/variant bits.
    loop {
        let n = Uuid::new_v4().as_fields().0;
        if n < 4_294_000_000 {
            return format!("{:06}", n % 1_000_000);
        }
    }
}

impl Membership {
    pub(crate) fn load(dir: &Path) -> Result<Self, HubError> {
        let path = dir.join("members.json");
        let records = match fs::read(&path) {
            Ok(bytes) => bae_model::read_json(&bytes)
                .map_err(|_| HubError::Config("invalid membership file".into()))?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Records::default(),
            Err(e) => return Err(HubError::io(&path)(e)),
        };
        if records.retired {
            return Err(HubError::Config("this local share has moved".into()));
        }
        Ok(Self {
            path,
            state: Mutex::new(State {
                records,
                live: Vec::new(),
                failures: HashMap::new(),
            }),
        })
    }

    pub(crate) fn connected(&self, project: ProjectId, grant: Grant) -> Arc<Live> {
        let link = Arc::new(Live {
            project,
            member: grant.member,
            client: OnceLock::new(),
        });
        if let Ok(mut state) = self.state.lock() {
            state.live.retain(|entry| entry.strong_count() != 0);
            state.live.push(Arc::downgrade(&link));
        }
        link
    }

    fn save(&self, state: &mut State, next: Records) -> Result<(), Error> {
        let temp = self.path.with_extension(format!("{}.tmp", Uuid::new_v4()));
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temp)
            .map_err(|_| Error::Storage)?;
        let result = (|| -> io::Result<()> {
            file.write_all(&serde_json::to_vec(&next)?)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temp, &self.path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(temp);
            return Err(Error::Storage);
        }
        state.records = next;
        Ok(())
    }

    /// Make the transition durable before disconnecting any live devices.
    /// All invitations, pairing codes and previously redeemed keys belong
    /// to this local service only. Its project data remains on disk.
    pub(crate) fn retire(&self) -> Result<(), Error> {
        let mut state = self.state.lock().map_err(|_| Error::Storage)?;
        let revoked: Vec<_> = state
            .records
            .members
            .iter()
            .map(|m| m.revoked.clone())
            .collect();
        self.save(
            &mut state,
            Records {
                retired: true,
                ..Records::default()
            },
        )?;
        for flag in revoked {
            flag.store(true, Ordering::Release);
        }
        Ok(())
    }

    pub(crate) fn authenticate(&self, key: &str) -> Option<Grant> {
        let hash = digest(key);
        let state = self.state.lock().ok()?;
        let member = state
            .records
            .members
            .iter()
            .find(|m| hash == blake3::Hash::from(m.key))?;
        Some(Grant::member(
            member.id,
            member.access,
            &member.project,
            member.revoked.clone(),
        ))
    }

    pub(crate) fn request(
        &self,
        auth: &Auth,
        token: Option<&str>,
        addr: IpAddr,
        body: &[u8],
    ) -> Result<Value, Error> {
        let req: Request = bae_model::read_json(body).map_err(|_| Error::Invalid)?;
        let project = match &req {
            Request::Invite { project, .. }
            | Request::Redeem { project, .. }
            | Request::Members { project }
            | Request::Remove { project, .. } => project,
        };
        let id = ProjectId::new(project).map_err(|_| Error::Invalid)?;
        if !matches!(req, Request::Redeem { .. }) && !auth.can_manage(token, &id) {
            return Err(Error::Forbidden);
        }
        let mut state = self.state.lock().map_err(|_| Error::Storage)?;
        let now = unix_time()?;
        let records = &state.records;
        if records.retired {
            return Err(Error::Expired);
        }
        match req {
            Request::Members { project } => {
                let rows = records
                    .members
                    .iter()
                    .filter(|m| m.project == project)
                    .map(|m| {
                        let online = Arc::strong_count(&m.revoked) > 1;
                        json!({"id": m.id, "name": m.name, "access": m.access, "online": online})
                    })
                    .collect::<Vec<_>>();
                // A Hello is self-reported. Any collision, including one
                // with a fixed token, makes the shortcut ambiguous.
                let mut clients = serde_json::Map::new();
                for link in state.live.iter().filter_map(Weak::upgrade) {
                    if link.project != id || link.revoked() {
                        continue;
                    }
                    if let Some(client) = link.client.get() {
                        clients
                            .entry(client.as_str())
                            .and_modify(|v| *v = Value::Null)
                            .or_insert_with(|| json!(link.member.as_ref().map(|(id, _)| id)));
                    }
                }
                Ok(json!({"members":rows, "clients":clients, "revokes_invites":true}))
            }
            Request::Remove { project, id } => {
                let mut next = records.clone();
                let i = next
                    .members
                    .iter()
                    .position(|m| m.id == id && m.project == project)
                    .ok_or(Error::Invalid)?;
                let removed = next.members.swap_remove(i);
                // Both forms of each invitation share one record. Publish
                // the new grants and tickets together under the redemption lock.
                next.invites.retain(|i| i.project != project);
                self.save(&mut state, next)?;
                removed.revoked.store(true, Ordering::Release);
                Ok(json!({"removed":true,"invites_revoked":true}))
            }
            Request::Invite {
                project,
                access,
                hours,
                uses,
                version,
            } => {
                if !(1..=168).contains(&hours)
                    || !(1..=100).contains(&uses)
                    || version.as_deref().is_some_and(|v| {
                        !(1..=48).contains(&v.len())
                            || !v.starts_with(|c: char| c.is_ascii_digit())
                            || !v.bytes().all(|c| {
                                c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'+')
                            })
                    })
                {
                    return Err(Error::Invalid);
                }
                let mut next = records.clone();
                next.invites.retain(|i| i.expires > now && i.remaining > 0);
                if next.invites.len() >= MAX_PENDING {
                    return Err(Error::Full);
                }
                let ticket = generate_token();
                let code = loop {
                    let code = pairing_code();

                    if !next.invites.iter().any(|i| {
                        blake3::keyed_hash(&i.ticket, code.as_bytes()) == blake3::Hash::from(i.code)
                    }) {
                        break code;
                    }
                };
                let expires = now + u64::from(hours) * 3600;
                let salt = *digest(&ticket).as_bytes();
                next.invites.push(Invitation {
                    project,
                    access,
                    expires,
                    remaining: uses,
                    version,
                    ticket: salt,
                    code: *blake3::keyed_hash(&salt, code.as_bytes()).as_bytes(),
                });
                self.save(&mut state, next)?;
                Ok(json!({"ticket":ticket,"code":code,"expires":expires}))
            }
            Request::Redeem {
                project,
                ticket,
                name,
            } => {
                let name = name.trim();
                if name.is_empty()
                    || name.len() > 96
                    || name.contains(char::is_control)
                    || !(ticket.len() == 6 && ticket.bytes().all(|b| b.is_ascii_digit())
                        || ticket.len() == 64 && ticket.bytes().all(|b| b.is_ascii_hexdigit()))
                {
                    return Err(Error::Invalid);
                }
                let addr = addr.to_canonical();
                let now_tick = Instant::now();
                state
                    .failures
                    .retain(|_, (since, _)| now_tick.duration_since(*since) < LOCKOUT);
                if state
                    .failures
                    .get(&addr)
                    .is_some_and(|(_, n)| *n >= MAX_FAILURES)
                {
                    return Err(Error::Locked);
                }
                let hash = digest(&ticket);
                let Some(i) = state.records.invites.iter().position(|i| {
                    i.project == project
                        && i.remaining > 0
                        && now < i.expires
                        && (if ticket.len() == 6 {
                            blake3::keyed_hash(&i.ticket, ticket.as_bytes())
                                == blake3::Hash::from(i.code)
                        } else {
                            hash == blake3::Hash::from(i.ticket)
                        })
                }) else {
                    if state.failures.len() >= 8192 && !state.failures.contains_key(&addr) {
                        return Err(Error::Locked);
                    }
                    let (since, count) = state.failures.entry(addr).or_insert((now_tick, 0));
                    *count += 1;
                    if *count >= MAX_FAILURES {
                        *since = now_tick;
                        return Err(Error::Locked);
                    }
                    return Err(Error::Expired);
                };
                let mut next = state.records.clone();
                if next.members.len() >= MAX_MEMBERS {
                    return Err(Error::Full);
                }
                let access = next.invites[i].access;
                let version = next.invites[i].version.clone();
                next.invites[i].remaining -= 1;
                if next.invites[i].remaining == 0 {
                    next.invites.swap_remove(i);
                }
                let id = Uuid::new_v4();
                let key = generate_token();
                next.members.push(Member {
                    id,
                    project,
                    access,
                    name: name.into(),
                    key: *digest(&key).as_bytes(),
                    revoked: Arc::default(),
                });
                self.save(&mut state, next)?;
                Ok(json!({"id":id,"key":key,"access":access,"version":version}))
            }
        }
    }
}
