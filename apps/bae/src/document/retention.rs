//! Project history policy. The link's durable client ID also identifies a returning editor.
use super::{Document, READ_ONLY_SHARED, SharedPlace, tr};
use bae_sync::{Access, HistoryRetention, ProjectVersion};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RetentionStatus {
    pub(crate) current: HistoryRetention,
    pub(crate) ask: bool,
    pub(crate) blockers: Vec<(String, String)>,
    pub(crate) writable: bool,
}

impl Document {
    pub(crate) fn retention_status(&self) -> RetentionStatus {
        let writable = !self.read_only() && self.viewing.is_none();
        let versions = self.versions.lock();
        let choice = versions.history.retention();
        let current = choice.unwrap_or_default();
        let ask = writable
            && choice.is_none()
            && self.sharing.as_ref().is_some_and(|s| {
                s.online
                    && s.access == Access::Write
                    && (s.others_here || matches!(s.place, SharedPlace::Hub { .. }))
            });
        let mut blockers = if current == HistoryRetention::All {
            Vec::new()
        } else {
            versions
                .history
                .blockers(&ProjectVersion::current(self.main_stage()))
        };
        if let Some(s) = &self.sharing {
            blockers.retain(|(id, _)| id != s.client.as_str());
        }
        RetentionStatus {
            current,
            ask,
            blockers,
            writable,
        }
    }

    pub(crate) fn set_retention(&mut self, value: HistoryRetention) -> Result<(), String> {
        if self.read_only() || self.viewing.is_some() {
            return Err(tr(READ_ONLY_SHARED).to_owned());
        }
        self.versions
            .lock()
            .history
            .set_retention_for(
                &self.author,
                value,
                self.main_stage(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs() as i64,
            )
            .map_err(|e| e.to_string())?;
        self.record_readers(true, false);
        Ok(())
    }

    pub(crate) fn legacy_editor(&self, id: &str) -> bool {
        self.versions.lock().history.legacy_editor(id)
    }

    pub(crate) fn history_too_big(&self) -> bool {
        self.saves.too_large
    }

    pub(crate) fn stop_waiting_for(&self, id: &str) -> Result<(), String> {
        let status = self.retention_status();
        if !status.writable {
            return Err(tr(READ_ONLY_SHARED).to_owned());
        }
        if status.blockers.iter().any(|(key, _)| key == id) {
            self.versions
                .lock()
                .history
                .stop_waiting(
                    &self.author,
                    id,
                    &ProjectVersion::current(self.main_stage()),
                )
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub(super) fn record_readers(&mut self, changed: bool, leaving: bool) {
        let Some(s) = &mut self.sharing else { return };
        if !s.online || s.access != Access::Write {
            return;
        }
        let due = leaving || s.receipt.is_none_or(|t| t.elapsed().as_secs() >= 1800);
        if !changed && !due {
            return;
        }
        let Some(c) = &s.connection else { return };
        let mut versions = self.versions.lock();
        let h = &mut versions.history;
        if !s.others_here && h.retention().unwrap_or_default() == HistoryRetention::All {
            return;
        }
        for peer in c.presence() {
            if let Err(e) = h.observe_editor(
                &self.author,
                &peer.client,
                &peer.state.name,
                peer.state
                    .extra
                    .get("historyFloor")
                    .and_then(|v| v.as_bool())
                    == Some(true),
            ) {
                tracing::warn!("recording an editor: {e}");
            }
        }
        if !due {
            return;
        }
        s.receipt = Some(std::time::Instant::now());
        let main = self
            .lines
            .stage(&bae_sync::Line::Main)
            .unwrap_or(&self.project.stage);
        if let Err(e) = h.confirm_read(
            &self.author,
            &s.client,
            &self.display_name,
            &ProjectVersion::current(main),
        ) {
            tracing::warn!("recording received edits: {e}");
        }
    }
}
