//! Saved teams. All file and credential operations belong on a worker thread.
use crate::{AppDirs, SettingsFile, VersionedSettings};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use uuid::Uuid;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Place {
    Hub(String),
    Folder(PathBuf),
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Team {
    pub id: Uuid,
    pub name: String,
    pub project: String,
    pub pinned: bool,
    pub place: Place,
    key: Option<Uuid>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct List {
    teams: Vec<Team>,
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
            if team.key.is_some() && !matches!(team.place, Place::Hub(_)) {
                return Err(Error::Invalid);
            }
        }
        Ok(Self { file, list, keys })
    }

    pub fn entries(&self) -> &[Team] {
        &self.list.teams
    }

    pub fn open(dirs: &AppDirs) -> Result<Self, Error> {
        Self::with_keys(dirs, Arc::new(SystemKeys))
    }

    /// Call after a successful connection only. A team's address is its identity.
    /// Always write the new credential under a fresh account before committing
    /// settings, so a failed save cannot overwrite a working credential.
    pub fn remember(
        &mut self,
        name: &str,
        place: Place,
        project: &str,
        secret: Option<&str>,
    ) -> Result<Uuid, Error> {
        place.validate(project)?;
        check_name(name)?;
        if let Some(value) = secret
            && (!matches!(place, Place::Hub(_)) || value.is_empty() || value.len() > 2560)
        {
            return Err(Error::Invalid);
        }
        let mut next = self.list.clone();
        let mut team = if let Some(i) = next.teams.iter().position(|t| t.place == place) {
            next.teams.remove(i)
        } else {
            Team {
                id: Uuid::new_v4(),
                name: name.trim().to_owned(),
                place,
                project: String::new(),
                key: None,
                pinned: false,
            }
        };
        let old = team.account();
        team.project = project.to_owned();
        team.key = secret.map(|_| Uuid::new_v4());
        let new = team.account();
        if let (Some(key), Some(value)) = (&new, secret) {
            self.keys.insert(key, value.as_bytes())?;
        }
        let id = team.id;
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
        let bytes = self.keys.read(&key)?;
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
        let Place::Hub(address) = &self.place else {
            return None;
        };
        let mut h = blake3::Hasher::new();
        h.update(key.as_bytes())
            .update(address.as_bytes())
            .update(&[0])
            .update(self.project.as_bytes());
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
            Place::Hub(address) => {
                valid_address(address)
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
#[cfg(target_os = "macos")]
mod mac;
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
