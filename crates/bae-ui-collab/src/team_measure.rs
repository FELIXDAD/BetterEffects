#![allow(dead_code)]
use bae_platform::{AppDirs, connections::{Peer, Place, Team}, invitation::Invitation};
mod teams {
    use bae_platform::connections::Error;
    use bae_ui::tr;
pub(crate) fn message(e: Error) -> &'static str {
    tr(match e {
        Error::Keychain => "Cannot access the system credential store. Reconnect manually.",
        Error::Settings => "Cannot read or save teams. Check the settings folder.",
        Error::Invalid => "Check the team name, address and project.",
        Error::Missing => "The saved connection is no longer available.",
        Error::Unavailable => "Cannot connect. Install Tailscale or specify a server.",
    })
}

pub(crate) fn project_id(name: &str) -> String {
    let stem: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(*c, '-' | '_'))
        .take(32)
        .collect();
    let stem = if stem.is_empty() { "BAE" } else { &stem };
    format!(
        "{stem}-{}",
        &uuid::Uuid::new_v4().simple().to_string()[..12]
    )
}

}
mod members {
use uuid::Uuid;

struct Member {
    id: Uuid,
    name: String,
    write: bool,
    online: bool,
}

pub(crate) struct List {
    rows: Vec<Member>,
    selected: Option<Uuid>,
}

pub(crate) enum Action {
    Remove(Uuid),
    Refresh,
    Back,
}

impl List {
    #[cfg(any(windows, target_os = "macos", test))]
    pub(crate) fn from_response(data: &serde_json::Value) -> Option<Self> {
        let values = data.get("members")?.as_array()?;
        if values.len() > 4096 {
            return None;
        }
        let mut ids = std::collections::BTreeSet::new();
        let mut rows = Vec::with_capacity(values.len());
        for v in values {
            let id = Uuid::parse_str(v.get("id")?.as_str()?).ok()?;
            let name = v.get("name")?.as_str()?.trim();
            if !ids.insert(id)
                || name.is_empty()
                || name.len() > 96
                || name.contains(char::is_control)
            {
                return None;
            }
            let write = match v.get("access")?.as_str()? {
                "write" => true,
                "read" => false,
                _ => return None,
            };
            rows.push(Member {
                id,
                name: name.to_owned(),
                write,
                online: v.get("online")?.as_bool()?,
            });
        }
        rows.sort_by(|a, b| b.online.cmp(&a.online).then(a.name.cmp(&b.name)));
        Some(Self {
            rows,
            selected: None,
        })
    }

}
}
const INVALID: &str = "This invitation is invalid. Ask for a new one.";
const UNAVAILABLE: &str = "Cannot connect. Install Tailscale or specify a server.";
const KEYCHAIN: &str = "Cannot access the system credential store. The key was not saved.";

#[cfg(any(windows, target_os = "macos"))]
fn describe(error: bae_platform::invitation::tls::Error) -> &'static str {
    use bae_platform::invitation::tls::Error;
    match error {
        Error::Fingerprint => "Server key mismatch. Connection stopped.",
        Error::Locked => "Five failed attempts. Wait ten minutes.",
        Error::Expired => INVALID,
        Error::Forbidden => "Only the project owner can invite or remove members.",
        _ => UNAVAILABLE,
    }
}

#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
enum Work {
    Members(Team, Option<uuid::Uuid>),
    Issue(Team, usize, bool, u16, u16),
    Redeem(Invitation, String),
    Server(Vec<String>, String, Option<String>, bool),
    Publish(String),
}

#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
enum Done {
    Members(members::List),
    Removed(uuid::Uuid),
    Open(Peer, String, Option<String>, bool),
    Created(String, String),
    Configure,
}

type Response = Result<Done, &'static str>;

#[cfg(any(windows, target_os = "macos"))]
fn owner(dirs: &AppDirs, team: &Team) -> Result<(Peer, String), &'static str> {
    let book = bae_platform::connections::Book::open(dirs).map_err(teams::message)?;
    let saved = book
        .entries()
        .iter()
        .find(|t| t.id == team.id && t.place == team.place && t.project == team.project)
        .ok_or(INVALID)?;
    let Place::Secure(peer) = &saved.place else {
        return Err(UNAVAILABLE);
    };
    let key = book
        .secret(team.id)
        .map_err(teams::message)?
        .ok_or(KEYCHAIN)?;
    Ok((peer.clone(), key))
}

#[cfg(any(windows, target_os = "macos"))]
fn publish(
    dirs: &AppDirs,
    name: String,
    project: String,
    mut peer: Peer,
    key: String,
    previous: Option<(Peer, String)>,
) -> Response {
    use bae_platform::connections::Book;
    use bae_platform::invitation::tls::race;
    let book = Book::open(dirs).map_err(teams::message)?;
    book.check_credentials().map_err(|_| KEYCHAIN)?;
    // Reject a wrong pin, an unreachable destination and a scoped or
    // read-only key before changing the current sharing session.
    let response = race(&peer.addresses, &peer.fingerprint)
        .map_err(describe)?
        .request(
            Some(&key),
            serde_json::json!({"op":"members","project":project}),
        )
        .map_err(describe)?;
    if !response["members"].is_array() {
        return Err(UNAVAILABLE);
    }
    if let Some((old, project_id)) = previous {
        if old.fingerprint == peer.fingerprint {
            return Err("Choose a different server.");
        }
        let source = book
            .entries()
            .iter()
            .find(|t| t.project == project_id && matches!(&t.place, Place::Secure(p) if p == &old))
            .ok_or(INVALID)?;
        let retire = old
            .retire
            .lock()
            .map_err(|_| UNAVAILABLE)?
            .clone()
            .ok_or(UNAVAILABLE)?;
        retire().map_err(teams::message)?;
        peer.moved_from = Some(source.id);
    }
    peer.managed = true;
    peer.share_name = Some(name);
    Ok(Done::Open(peer, project, Some(key), false))
}

#[cfg(any(windows, target_os = "macos"))]
fn run(work: Work, dirs: &AppDirs, previous: Option<(Peer, String)>) -> Response {
    use bae_platform::connections::Book;
    use bae_platform::invitation::tls::{race, server};
    use serde_json::json;
    match work {
        Work::Publish(name) => {
            let book = Book::open(dirs).map_err(teams::message)?;
            let Some(team) = book.server() else {
                return Ok(Done::Configure);
            };
            let (peer, key) = owner(dirs, team)?;
            let project = teams::project_id(&name);
            publish(dirs, name, project, peer, key, previous)
        }
        Work::Server(addresses, project, token, join) => {
            let primary = addresses.first().ok_or(INVALID)?.clone();
            let channel = server(primary).map_err(describe)?;
            let mut peer = Peer::new(addresses, channel.fingerprint.clone());
            if !join {
                let key = token.ok_or("Enter an owner key to share this project.")?;
                return publish(dirs, project.clone(), project, peer, key, previous);
            }
            // Existing fixed-token servers may have no team endpoint.
            // They remain joinable but cannot become a publishing target.
            if let Some(key) = &token {
                peer.managed = channel
                    .request(Some(key), json!({"op":"members","project":project}))
                    .is_ok_and(|v| v["members"].is_array());
            }
            Ok(Done::Open(peer, project, token, true))
        }
        Work::Members(team, remove) => {
            let (peer, key) = owner(dirs, &team)?;
            let request = match remove {
                Some(id) => json!({"op":"remove","project":team.project,"id":id}),
                None => json!({"op":"members","project":team.project}),
            };
            let response = race(&peer.addresses, &peer.fingerprint)
                .map_err(describe)?
                .request(Some(&key), request)
                .map_err(describe)?;
            if let Some(id) = remove {
                return if response["removed"] == true {
                    Ok(Done::Removed(id))
                } else {
                    Err("Could not remove this device. Refresh the list and try again.")
                };
            }
            members::List::from_response(&response)
                .map(Done::Members)
                .ok_or("Could not read the member list. Try again.")
        }
        Work::Issue(team, route, write, hours, uses) => {
            let (peer, key) = owner(dirs, &team)?;
            let addresses = if route == 0 {
                peer.addresses.clone()
            } else {
                vec![peer.addresses.get(route - 1).ok_or(UNAVAILABLE)?.clone()]
            };
            let request = json!({
                "op": "invite",
                "version": bae_platform::VERSION,
                "access": if write { "write" } else { "read" },
                "project": team.project,
                "hours": hours,
                "uses": uses,
            });
            let response = race(&addresses, &peer.fingerprint)
                .map_err(describe)?
                .request(Some(&key), request)
                .map_err(describe)?;
            let code = response["code"]
                .as_str()
                .filter(|s| is_code(s))
                .ok_or(INVALID)?;
            let invite = Invitation {
                addresses,
                project: team.project,
                fingerprint: peer.fingerprint.clone(),
                ticket: response["ticket"].as_str().ok_or(INVALID)?.to_owned(),
            };
            let link = invite.web_link();
            Invitation::parse(&link).ok_or(INVALID)?;
            Ok(Done::Created(link, code.into()))
        }
        Work::Redeem(invitation, name) => {
            // Detect a locked credential store before spending a one-use ticket.
            let mut book = Book::open(dirs).map_err(teams::message)?;
            book.check_credentials().map_err(|_| KEYCHAIN)?;
            let Invitation {
                project,
                addresses,
                fingerprint,
                ticket,
            } = invitation;
            let response = race(&addresses, &fingerprint)
                .map_err(describe)?
                .request(
                    None,
                    json!({
                        "op":"redeem","project":project,"ticket":ticket,"name":name,
                    }),
                )
                .map_err(describe)?;
            let key = response["key"]
                .as_str()
                .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                .ok_or(INVALID)?;
            let mut peer = Peer::new(addresses, fingerprint);
            peer.version = response["version"]
                .as_str()
                .filter(|s| bae_platform::connections::valid_version(s))
                .map(str::to_owned);
            // Save now: cancelling a subsequent save prompt cannot lose the
            // sole copy of a redeemed credential.
            book.remember(&project, Place::Secure(peer.clone()), &project, Some(key))
                .map_err(teams::message)?;
            Ok(Done::Open(peer, project, Some(key.to_owned()), true))
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn run(_: Work, _: &AppDirs, _: Option<(Peer, String)>) -> Response {
    Err(UNAVAILABLE)
}

fn is_code(s: &str) -> bool {
    s.len() == 6 && s.bytes().all(|b| b.is_ascii_digit())
}


pub fn keep() {
    std::hint::black_box(run as fn(Work, &AppDirs, Option<(Peer, String)>) -> Response);
}
