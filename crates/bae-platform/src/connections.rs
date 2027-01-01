//! Saved teams. All file and credential operations belong on a worker thread.
use crate::{AppDirs, SettingsFile, VersionedSettings};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use uuid::Uuid;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Place {
    Hub(String),
    Secure(Peer),
    Folder(PathBuf),
}

/// Available only inside a live local sharing session. The callback holds
/// a weak handle so an invitation dialog cannot keep the service running.
pub type Retire = Arc<dyn Fn() -> Result<(), Error> + Send + Sync>;

#[derive(Clone, Serialize, Deserialize)]
pub struct Peer {
    pub addresses: Vec<String>,
    pub fingerprint: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip)]
    pub bytes_per_second: Arc<std::sync::atomic::AtomicU64>,
    /// Hosted locally only when this computer possesses the matching key.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hosted: bool,
    /// Set only after verifying a manually configured owner's access.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub managed: bool,
    #[serde(skip)]
    pub retire: Arc<std::sync::Mutex<Option<Retire>>>,
    #[serde(skip)]
    pub moved_from: Option<Uuid>,
    /// Worker-only launch details. Never accept a data directory from disk.
    #[serde(skip)]
    pub host_dir: Option<PathBuf>,
    #[serde(skip)]
    pub share_name: Option<String>,
    /// The current connection can change without rewriting credentials.
    #[serde(skip)]
    selected: Arc<std::sync::atomic::AtomicUsize>,
}

impl PartialEq for Peer {
    fn eq(&self, other: &Self) -> bool {
        self.hosted == other.hosted
            && self.managed == other.managed
            && self.addresses == other.addresses
            && self.fingerprint == other.fingerprint
    }
}
impl Eq for Peer {}

pub fn valid_version(version: &str) -> bool {
    (1..=48).contains(&version.len())
        && version.starts_with(|c: char| c.is_ascii_digit())
        && version
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'+'))
}

impl Peer {
    pub fn new(addresses: Vec<String>, fingerprint: String) -> Self {
        Self {
            addresses,
            fingerprint,
            hosted: false,
            managed: false,
            retire: Arc::default(),
            moved_from: None,
            host_dir: None,
            share_name: None,
            selected: Arc::default(),
            bytes_per_second: Arc::default(),
            version: None,
        }
    }

    pub fn selected(&self) -> Option<&str> {
        self.addresses
            .get(self.selected.load(std::sync::atomic::Ordering::Relaxed))
            .map(String::as_str)
    }

    pub fn connected(&self, address: &str) {
        if let Some(i) = self.addresses.iter().position(|a| a == address) {
            self.selected.store(i, std::sync::atomic::Ordering::Relaxed);
        }
    }

    pub fn valid(&self) -> bool {
        !(self.hosted && self.managed)
            && (1..=3).contains(&self.addresses.len())
            && self
                .addresses
                .iter()
                .all(|a| crate::invitation::authority(a))
            && crate::invitation::hex(&self.fingerprint)
            && self.version.as_deref().is_none_or(valid_version)
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Team {
    pub id: Uuid,
    pub name: String,
    pub project: String,
    pub pinned: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_root: Option<PathBuf>,
    pub place: Place,
    key: Option<Uuid>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct List {
    teams: Vec<Team>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    server: Option<Uuid>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    local: bool,
}

impl List {
    fn destination(&mut self, team: &Team) {
        if let Place::Secure(peer) = &team.place {
            if peer.managed && (self.server.is_none() || peer.share_name.is_some()) {
                self.server = Some(team.id);
                self.local = false;
            } else if peer.hosted && peer.share_name.is_some() && self.server.is_some() {
                self.local = true;
            }
        }
    }
}

impl VersionedSettings for List {
    const KIND: &'static str = "team-connections";
    const VERSION: u32 = 1;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Error {
    Keychain,
    Settings,
    Invalid,
    Missing,
    Unavailable,
}

trait Keys: Send + Sync {
    fn insert(&self, id: &str, secret: &[u8]) -> Result<(), Error>;
    fn read(&self, id: &str) -> Result<Vec<u8>, Error>;
    fn delete(&self, id: &str) -> Result<(), Error>;
}

pub struct Book {
    file: SettingsFile<List>,
    list: List,
    keys: Arc<dyn Keys>,
}

impl Book {
    fn with_keys(dirs: &AppDirs, keys: Arc<dyn Keys>) -> Result<Self, Error> {
        let file = SettingsFile::<List>::new(dirs.config_file("teams.json"));
        let loaded = file.load();
        if !matches!(
            loaded.status,
            crate::settings::LoadStatus::Loaded | crate::settings::LoadStatus::Missing
        ) {
            return Err(Error::Settings);
        }
        let list = loaded.value;
        for team in &list.teams {
            team.place.validate(&team.project)?;
            check_name(&team.name)?;
            if team.key.is_some() && matches!(team.place, Place::Folder(_)) {
                return Err(Error::Invalid);
            }
        }
        Ok(Self { file, list, keys })
    }

    /// Check the live credential store before spending a single-use ticket.
    pub fn check_credentials(&self) -> Result<(), Error> {
        let id = Uuid::new_v4().simple().to_string();
        let value = Uuid::new_v4();
        self.keys.insert(&id, value.as_bytes())?;
        let verified = self.keys.read(&id);
        self.keys.delete(&id)?;
        if verified.is_ok_and(|bytes| bytes.as_slice() == value.as_bytes()) {
            Ok(())
        } else {
            Err(Error::Keychain)
        }
    }

    pub fn server(&self) -> Option<&Team> {
        let id = self.list.server?;
        self.list.teams.iter().find(|t| {
            t.id == id && t.key.is_some() && matches!(&t.place, Place::Secure(p) if p.managed)
        })
    }

    pub fn share_locally(&self) -> bool {
        self.list.local || self.server().is_none()
    }

    pub fn entries(&self) -> &[Team] {
        &self.list.teams
    }

    pub fn open(dirs: &AppDirs) -> Result<Self, Error> {
        Self::with_keys(dirs, Arc::new(SystemKeys))
    }

    /// Invited keys are project-scoped. Legacy servers and shared folders
    /// retain a single entry pointing at the last project.
    /// Always write the new credential under a fresh account before committing
    /// settings, so a failed save cannot overwrite a working credential.
    pub fn remember(
        &mut self,
        name: &str,
        mut place: Place,
        project: &str,
        secret: Option<&str>,
    ) -> Result<Uuid, Error> {
        place.validate(project)?;
        check_name(name)?;
        if let Some(value) = secret
            && (matches!(place, Place::Folder(_)) || value.is_empty() || value.len() > 2560)
        {
            return Err(Error::Invalid);
        }
        let mut next = self.list.clone();
        let mut team = if let Some(i) = next.teams.iter().position(|t| match (&t.place, &place) {
            (Place::Secure(a), Place::Secure(b)) => {
                t.project == project
                    && (a == b || (a.hosted && b.hosted && a.fingerprint == b.fingerprint))
            }
            _ => t.place == place,
        }) {
            let mut existing = next.teams.remove(i);
            // Setup metadata may be omitted on a plain reconnect. Keep the
            // latest known version even when a local adapter changes.
            if let (Place::Secure(saved), Place::Secure(incoming)) =
                (&mut existing.place, &mut place)
            {
                if incoming.version.is_some() {
                    saved.version.clone_from(&incoming.version);
                } else {
                    incoming.version.clone_from(&saved.version);
                }
            }
            if existing.place == place
                && existing.project == project
                && self
                    .secret(existing.id)
                    .is_ok_and(|value| value.as_deref() == secret)
            {
                let id = existing.id;
                existing.place = place;
                next.destination(&existing);
                next.teams.insert(0, existing);
                self.commit(next, None)?;
                return Ok(id);
            }
            existing
        } else {
            Team {
                id: Uuid::new_v4(),
                name: name.trim().to_owned(),
                place: place.clone(),
                project: String::new(),
                key: None,
                pinned: false,
                media_root: None,
            }
        };
        let old = team.account();
        team.place = place;
        team.project = project.to_owned();
        team.key = secret.map(|_| Uuid::new_v4());
        let new = team.account();
        if let (Some(key), Some(value)) = (&new, secret) {
            self.keys.insert(key, value.as_bytes())?;
        }
        let id = team.id;
        next.destination(&team);
        next.teams.insert(0, team);
        let result = self.commit(next, old);
        if result.is_err()
            && let Some(key) = new
        {
            let _ = self.keys.delete(&key);
        }
        result.map(|()| id)
    }

    pub fn secret(&self, id: Uuid) -> Result<Option<String>, Error> {
        let team = self
            .list
            .teams
            .iter()
            .find(|t| t.id == id)
            .ok_or(Error::Missing)?;
        let Some(key) = team.account() else {
            return Ok(None);
        };
        let bytes = self.keys.read(&key).map_err(|_| Error::Keychain)?;
        if bytes.is_empty() {
            return Err(Error::Keychain);
        }
        String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| Error::Keychain)
    }

    pub fn remove(&mut self, id: Uuid) -> Result<(), Error> {
        let mut next = self.list.clone();
        let i = next
            .teams
            .iter()
            .position(|t| t.id == id)
            .ok_or(Error::Missing)?;
        let old = next.teams.remove(i).account();
        if next.server == Some(id) {
            next.server = None;
            next.local = false;
        }
        self.commit(next, old)
    }

    pub fn rename(&mut self, id: Uuid, name: &str) -> Result<(), Error> {
        check_name(name)?;
        let mut next = self.list.clone();
        next.teams
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or(Error::Missing)?
            .name = name.trim().to_owned();
        self.commit(next, None)
    }

    pub fn media_root(&mut self, id: Uuid, root: PathBuf) -> Result<(), Error> {
        if !root.is_absolute() {
            return Err(Error::Invalid);
        }
        let mut next = self.list.clone();
        let team = next
            .teams
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or(Error::Missing)?;
        team.media_root = Some(root);
        self.commit(next, None)
    }

    pub fn pin(&mut self, id: Uuid, pinned: bool) -> Result<(), Error> {
        let mut next = self.list.clone();
        next.teams
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or(Error::Missing)?
            .pinned = pinned;
        self.commit(next, None)
    }

    fn commit(&mut self, mut next: List, old: Option<String>) -> Result<(), Error> {
        next.teams.sort_by_key(|t| !t.pinned);
        self.file.save(&next).map_err(|_| Error::Settings)?;
        if let Some(key) = old
            && let Err(error) = self.keys.delete(&key)
        {
            self.file.save(&self.list).map_err(|_| Error::Settings)?;
            return Err(error);
        }
        self.list = next;
        Ok(())
    }
}

fn check_name(name: &str) -> Result<(), Error> {
    if name.trim().is_empty() || name.len() > 1024 || name.contains(char::is_control) {
        Err(Error::Invalid)
    } else {
        Ok(())
    }
}

impl Team {
    // Bind the lookup to the destination too: editing teams.json must never
    // cause a stored credential to be sent to a different peer or project.
    fn account(&self) -> Option<String> {
        let key = self.key?;
        let mut h = blake3::Hasher::new();
        h.update(key.as_bytes());
        match &self.place {
            Place::Hub(address) => {
                h.update(address.as_bytes());
            }
            Place::Secure(peer) => {
                if peer.hosted {
                    h.update(b"owner\0");
                } else if peer.managed {
                    h.update(b"managed\0");
                }
                h.update(b"secure\0").update(peer.fingerprint.as_bytes());
                for address in &peer.addresses {
                    h.update(&[0]).update(address.as_bytes());
                }
            }
            Place::Folder(_) => return None,
        }
        h.update(&[0]).update(self.project.as_bytes());
        Some(h.finalize().to_hex().to_string())
    }
}

impl std::fmt::Debug for Team {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Team")
            .field("pinned", &self.pinned)
            .finish_non_exhaustive()
    }
}

impl Place {
    pub fn validate(&self, project: &str) -> Result<(), Error> {
        let valid = match self {
            Place::Hub(_) | Place::Secure(_) => {
                let valid = match self {
                    Place::Hub(address) => valid_address(address),
                    Place::Secure(peer) => peer.valid(),
                    Place::Folder(_) => false,
                };
                valid
                    && (1..=64).contains(&project.len())
                    && project
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            }
            Place::Folder(path) => {
                path.is_absolute()
                    && std::path::Path::new(project).file_name()
                        == Some(std::ffi::OsStr::new(project))
                    && !project.contains(['/', '\\', '\0', ':'])
                    && std::path::Path::new(project)
                        .extension()
                        .is_some_and(|ext| {
                            ext.eq_ignore_ascii_case("bae") || ext.eq_ignore_ascii_case("baez")
                        })
            }
        };
        if valid { Ok(()) } else { Err(Error::Invalid) }
    }
}

/// A plain host and numeric port. Never store URL paths, userinfo, fragments
/// or query strings (even the legacy token syntax) in connection metadata.
pub fn valid_address(address: &str) -> bool {
    let Some((host, port)) = address.rsplit_once(':') else {
        return false;
    };
    if port.len() > 5
        || !port.bytes().all(|b| b.is_ascii_digit())
        || port.parse::<u16>().unwrap_or(0) == 0
    {
        return false;
    }
    if let Some(v6) = host.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
        return v6.parse::<std::net::Ipv6Addr>().is_ok();
    }
    host.len() <= 253
        && host.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

struct SystemKeys;

#[cfg(any(windows, target_os = "macos"))]
pub(crate) fn identity(
    id: &str,
    generate: impl FnOnce() -> Option<Vec<u8>>,
) -> Result<Vec<u8>, Error> {
    let account = format!("identity/{id}");
    match SystemKeys.read(&account) {
        Ok(data) => Ok(data),
        Err(Error::Missing) => {
            let bytes = generate().ok_or(Error::Keychain)?;
            SystemKeys.insert(&account, &bytes)?;
            Ok(bytes)
        }
        // Never rotate a key just because access is temporarily denied.
        Err(_) => Err(Error::Keychain),
    }
}

#[cfg(all(test, any(windows, target_os = "macos")))]
pub(crate) fn forget_identity(id: &str) -> Result<(), Error> {
    SystemKeys.delete(&format!("identity/{id}"))
}

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
pub use mac::keychain_waiting;
#[cfg(windows)]
mod windows;

#[cfg(not(any(windows, target_os = "macos")))]
impl Keys for SystemKeys {
    fn insert(&self, _: &str, _: &[u8]) -> Result<(), Error> {
        Err(Error::Keychain)
    }
    fn read(&self, _: &str) -> Result<Vec<u8>, Error> {
        Err(Error::Keychain)
    }
    fn delete(&self, _: &str) -> Result<(), Error> {
        Err(Error::Keychain)
    }
}

/// The port `bae-hub` listens on unless told otherwise (its
/// `config::DEFAULT_PORT`; `deploy/README.md`).
pub const HUB_PORT: u16 = 7341;

/// A hub's address as typed in the dialog, as `host:port`: without a port
/// the hub's own ([`HUB_PORT`]; ws:// would mean 80). Spaces, a `ws://` in
/// front and a `/` after are dropped; a bare IPv6 address gets brackets.
pub fn hub_address(typed: &str) -> String {
    let a = typed.trim();
    let a = a.strip_prefix("ws://").unwrap_or(a).trim_end_matches('/');
    if let Some(rest) = a.strip_prefix('[') {
        // [v6] or [v6]:port
        return match rest.split_once(']') {
            Some((_, port)) if port.starts_with(':') => a.to_owned(),
            _ => format!("{a}:{HUB_PORT}"),
        };
    }
    match a.matches(':').count() {
        0 => format!("{a}:{HUB_PORT}"),
        1 => a.to_owned(),
        // A bare IPv6 address (no brackets, so no port).
        _ => format!("[{a}]:{HUB_PORT}"),
    }
}

#[cfg(test)]
mod tests;
