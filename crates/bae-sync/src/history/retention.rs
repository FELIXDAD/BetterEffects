//! Per-project policy and durable receipts. These are history metadata like names and
//! layout, outside the user's undo stack. A relay acknowledging a message is not a
//! receipt from another editor.
use super::{History, ProjectVersion, VersionJson};
use crate::{ClientId, SyncError};
use bae_model::{
    AuthorId, ColdSort as _,
    loro::{LoroValue, ValueOrContainer},
};

const SETTINGS: &str = "edit-history";
const READERS: &str = "edit-readers";
const RECEIPTS: &str = "edit-receipts";
const MODERN: &str = "edit-modern";
const KEEP: &str = "keep-original";
const RELEASED: &str = "edit-released";

/// How much individual editing history the project keeps between checkpoints.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HistoryRetention {
    #[default]
    All,
    Week,
    Day,
    Hour,
}
impl HistoryRetention {
    pub fn seconds(self) -> Option<i64> {
        match self {
            Self::All => None,
            Self::Week => Some(604800),
            Self::Day => Some(86400),
            Self::Hour => Some(3600),
        }
    }
}

impl History {
    /// None means no decision yet. An explicit All must not prompt again.
    pub fn retention(&self) -> Option<HistoryRetention> {
        let ValueOrContainer::Value(LoroValue::I64(n)) =
            self.doc().get_map(SETTINGS).get("seconds")?
        else {
            return None;
        };
        Some(match n {
            3600 => HistoryRetention::Hour,
            86400 => HistoryRetention::Day,
            604800 => HistoryRetention::Week,
            _ => HistoryRetention::All,
        })
    }
    /// Legacy authors predate the durable client IDs in the history. Use
    /// the author itself (a colon cannot occur in a ClientId) until its
    /// first receipt, independent of display names.
    pub fn set_retention_for(
        &mut self,
        author: &AuthorId,
        value: HistoryRetention,
        stage: &bae_model::Stage,
        now_seconds: i64,
    ) -> Result<(), SyncError> {
        const SEEDED: &str = "seeded";
        let settings = self.doc().get_map(SETTINGS);
        if value != HistoryRetention::All && settings.get(SEEDED).is_none() {
            let mut authors = std::collections::BTreeSet::new();
            for layer in stage.sublayers() {
                let doc = layer.doc();
                let floor = doc.shallow_since_vv().to_vv();
                for s in floor.get_missing_span(&doc.oplog_vv()) {
                    let mut end = s.counter.end;
                    while end > s.counter.start {
                        let Some(c) =
                            doc.try_get_change(bae_model::loro::ID::new(s.peer, end - 1))?
                        else {
                            return Err(SyncError::Crdt(
                                "could not identify earlier editors".into(),
                            ));
                        };
                        if c.timestamp > 0 && c.timestamp < now_seconds.saturating_sub(30 * 86400) {
                            break;
                        }
                        if let Some(person) = crate::ops::parse_message(c.message.as_deref()).0
                            && person.is_user()
                            && &person != author
                        {
                            authors.insert(person);
                        }
                        end = c.id.counter;
                    }
                }
            }
            let readers = self.doc().get_map(READERS);
            let seen = self.doc().get_map("edit-authors");
            for person in authors {
                let id = person.as_str();
                if seen.get(id).is_none() {
                    let label = self
                        .name_of(&person)
                        .unwrap_or_else(|| id.trim_start_matches("user:").to_owned());
                    readers.insert(id, label)?;
                }
            }
            settings.insert(SEEDED, true)?;
        }
        self.set_retention(author, value)
    }
    pub fn set_retention(
        &mut self,
        author: &AuthorId,
        value: HistoryRetention,
    ) -> Result<(), SyncError> {
        if self.retention() != Some(value) {
            self.doc()
                .get_map(SETTINGS)
                .insert("seconds", value.seconds().unwrap_or(0))?;
            self.commit(author, "history.retention");
        }
        Ok(())
    }
    /// Even a reader that has never sent a receipt must prevent truncation.
    pub fn note_reader(
        &mut self,
        author: &AuthorId,
        client: &ClientId,
        name: &str,
    ) -> Result<(), SyncError> {
        let readers = self.doc().get_map(READERS);
        if readers.get(client.as_str()).is_none() {
            readers.insert(client.as_str(), name)?;
            self.commit(author, "history.reader");
        }
        Ok(())
    }
    /// Store the last observed capability, including a return on an old build.
    /// Missing capability is treated conservatively as a legacy editor.
    pub fn observe_editor(
        &mut self,
        author: &AuthorId,
        client: &ClientId,
        name: &str,
        modern: bool,
    ) -> Result<(), SyncError> {
        self.note_reader(author, client, name)?;
        if self.legacy_editor(client.as_str()) == modern {
            self.doc().get_map(MODERN).insert(client.as_str(), modern)?;
            self.commit(author, "history.capability");
        }
        Ok(())
    }
    /// Stale records from a writer who has left cannot be attributed by presence.
    pub fn unmerged_writer(
        &self,
        docs: &dyn crate::DocSet,
        notes: &crate::LinkNotes,
    ) -> Option<String> {
        notes.missing_logs.iter().find_map(|(key, client, logged)| {
            let d = docs.document(key)?;
            if !d.is_shallow()
                || logged.includes_vv(&d.shallow_since_vv().to_vv())
                || d.oplog_vv().includes_vv(logged)
            {
                return None;
            }
            Some(match self.doc().get_map(READERS).get(client.as_str()) {
                Some(ValueOrContainer::Value(LoroValue::String(s))) if !s.is_empty() => {
                    s.to_string()
                }
                _ => client.as_str().to_owned(),
            })
        })
    }
    pub fn legacy_editor(&self, id: &str) -> bool {
        !matches!(
            self.doc().get_map(MODERN).get(id),
            Some(ValueOrContainer::Value(LoroValue::Bool(true)))
        )
    }
    pub(super) fn released_at(&self, id: &str) -> Option<ProjectVersion> {
        let ValueOrContainer::Value(LoroValue::String(raw)) =
            self.doc().get_map(RELEASED).get(id)?
        else {
            return None;
        };
        ProjectVersion::from_json(&serde_json::from_str::<VersionJson>(&raw).ok()?).ok()
    }
    pub fn released(&self, id: &str) -> bool {
        self.doc().get_map(RELEASED).get(id).is_some()
    }
    pub(super) fn keep_original(&self) -> bool {
        self.doc().get_map(SETTINGS).get(KEEP).is_some()
    }
    pub fn confirm_read(
        &mut self,
        author: &AuthorId,
        client: &ClientId,
        name: &str,
        version: &ProjectVersion,
    ) -> Result<(), SyncError> {
        let key = client.as_str();
        let data = serde_json::to_string(&version.to_json()).expect("version");
        let ack = self.doc().get_map(RECEIPTS);
        let release = self.doc().get_map(RELEASED);
        let readers = self.doc().get_map(READERS);
        if author.is_user() {
            let known = self.doc().get_map("edit-authors");
            if known.get(author.as_str()).is_none() {
                known.insert(author.as_str(), true)?;
            }
            if readers.get(author.as_str()).is_some() {
                readers.delete(author.as_str())?;
                if let Some(ValueOrContainer::Value(v)) = release.get(author.as_str()) {
                    release.insert(key, v)?;
                    release.delete(author.as_str())?;
                }
            }
        }
        if !matches!(readers.get(key),Some(ValueOrContainer::Value(LoroValue::String(s))) if s.as_str()==name)
        {
            readers.insert(key, name)?;
        }
        if !matches!(ack.get(key),Some(ValueOrContainer::Value(LoroValue::String(s))) if s.as_str()==data)
        {
            ack.insert(key, data)?;
        }
        // Reconnecting alone does not mean the editor received the
        // missing edits. Keep their release until they cross that revision.
        if let Some(ValueOrContainer::Value(LoroValue::String(raw))) = release.get(key)
            && let Ok(json) = serde_json::from_str::<VersionJson>(&raw)
            && let Ok(at) = ProjectVersion::from_json(&json)
            && version.includes(&at)
        {
            release.delete(key)?;
        }
        self.commit(author, "history.receipt");
        Ok(())
    }
    /// A malformed or missing receipt is an empty version, never permission to prune.
    pub(super) fn readers(&self) -> Vec<(String, String, ProjectVersion)> {
        let LoroValue::Map(readers) = self.doc().get_map(READERS).get_value() else {
            return Vec::new();
        };
        let ack = self.doc().get_map(RECEIPTS);
        let release = self.doc().get_map(RELEASED);
        let mut waiting = Vec::new();
        for (id, display) in readers.iter() {
            if release.get(id).is_some() {
                continue;
            }
            let version = match ack.get(id) {
                Some(ValueOrContainer::Value(LoroValue::String(s))) => {
                    serde_json::from_str::<VersionJson>(&s)
                        .ok()
                        .and_then(|v| ProjectVersion::from_json(&v).ok())
                        .unwrap_or_default()
                }
                _ => ProjectVersion::default(),
            };
            let name = match display {
                LoroValue::String(s) if !s.is_empty() => s.to_string(),
                _ => id.to_string(),
            };
            waiting.push((id.to_string(), name, version));
        }
        waiting
    }
    pub fn blockers(&self, wanted: &ProjectVersion) -> Vec<(String, String)> {
        let mut waiting: Vec<_> = self
            .readers()
            .into_iter()
            .filter(|(_, _, known)| !known.includes(wanted))
            .map(|(id, name, _)| (id, name))
            .collect();
        waiting.cold_sort();
        waiting
    }
    pub fn stop_waiting(
        &mut self,
        author: &AuthorId,
        id: &str,
        wanted: &ProjectVersion,
    ) -> Result<bool, SyncError> {
        if !self.blockers(wanted).iter().any(|(key, _)| key == id) {
            return Ok(false);
        }
        self.doc().get_map(RELEASED).insert(
            id,
            serde_json::to_string(&wanted.to_json()).expect("version"),
        )?;
        self.doc().get_map(SETTINGS).insert(KEEP, true)?;
        self.commit(author, "history.stop_waiting");
        Ok(true)
    }
}
