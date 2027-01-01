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

#[derive(Default, Serialize, Deserialize)]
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
        let list = file.load().value;
        Ok(Self { file, list, keys })
    }

    pub fn entries(&self) -> &[Team] {
        &self.list.teams
    }
    pub fn remember(
        &mut self,
        _name: &str,
        _place: Place,
        _project: &str,
        _secret: Option<&str>,
    ) -> Result<Uuid, Error> {
        Err(Error::Missing)
    }
    pub fn secret(&self, _id: Uuid) -> Result<Option<String>, Error> {
        Err(Error::Missing)
    }
    pub fn remove(&mut self, _id: Uuid) -> Result<(), Error> {
        Err(Error::Missing)
    }
    pub fn rename(&mut self, _id: Uuid, _name: &str) -> Result<(), Error> {
        Err(Error::Missing)
    }
    pub fn pin(&mut self, _id: Uuid, _pinned: bool) -> Result<(), Error> {
        Err(Error::Missing)
    }
}
impl std::fmt::Debug for Team {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Team")
    }
}
#[cfg(test)]
mod tests;
