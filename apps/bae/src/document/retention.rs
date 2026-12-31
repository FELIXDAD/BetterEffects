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
        self.saves
            .too_large
            .load(std::sync::atomic::Ordering::Acquire)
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
        let main = self
            .lines
            .stage(&bae_sync::Line::Main)
            .unwrap_or(&self.project.stage);
        let version = if leaving {
            ProjectVersion::current(main)
        } else if let Some(version) = ProjectVersion::try_current(main) {
            version
        } else {
            return;
        };
        match h.confirm_read(&self.author, &s.client, &self.display_name, &version) {
            Ok(()) => s.receipt = Some(std::time::Instant::now()),
            Err(e) => tracing::warn!("recording received edits: {e}"),
        }
    }
}

/// Publish the whole recovered project without ever replacing another writer's
/// file. The temporary file lives beside the destination, including on a NAS.
fn save_offline(
    contents: bae_model::ProjectContents,
    dir: &std::path::Path,
    stem: &str,
) -> anyhow::Result<std::path::PathBuf> {
    let tmp = dir.join(format!(
        ".offline-{}.tmp",
        bae_sync::ClientId::random().as_str()
    ));
    let result = (|| {
        contents.write(&tmp, bae_model::WriteJob::default())?;
        bae_model::Project::open(&tmp)?;
        for n in 1..=999 {
            let suffix = if n == 1 {
                String::new()
            } else {
                format!(" {n}")
            };
            let path = dir.join(format!("{stem}{suffix}.bae"));
            match bae_model::durable::publish_new(&tmp, &path) {
                Ok(()) => return Ok(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        }
        anyhow::bail!("no free offline copy name")
    })();
    let _ = std::fs::remove_file(tmp);
    result
}

impl Document {
    /// Separate incompatible edits before any future save. Dropping the
    /// connection here deliberately avoids the normal final upload.
    pub(super) fn keep_offline_edits(&mut self) {
        let Some(link) = self.sharing.take() else {
            return;
        };
        *self.local_events.lock().unwrap() = None;
        let dir = self
            .location()
            .and_then(std::path::Path::parent)
            .map(std::path::Path::to_owned);
        let who = if self.display_name.trim().is_empty() {
            self.author.as_str().trim_start_matches("user:")
        } else {
            &self.display_name
        };
        let safe: String = who
            .chars()
            .take(50)
            .map(|c| {
                if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                    '_'
                } else {
                    c
                }
            })
            .collect();
        let name = tr("{name}'s offline edits").replace("{name}", &safe);
        let contents = self.contents();
        self.recovered = Some(super::Recovered {
            name: name.clone(),
            dir: dir.clone(),
        });
        let Some(dir) = dir else {
            self.notices.push(super::SharingNotice::OfflineCopy(None));
            return;
        };
        let (tx, rx) = std::sync::mpsc::channel();
        self.offline_copies.push(rx);
        let wake = link.wake;
        let _ = std::thread::Builder::new()
            .name("offline-copy".into())
            .spawn(move || {
                let result = save_offline(contents, &dir, &name);
                if let Err(e) = &result {
                    tracing::warn!("offline copy: {e:#}");
                }
                let _ = tx.send(result.ok());
                wake();
            });
    }

    pub(super) fn poll_offline_copies(&mut self) {
        self.offline_copies.retain(|rx| {
            match rx.try_recv() {
                Err(std::sync::mpsc::TryRecvError::Empty) => return true,
                result => self
                    .notices
                    .push(super::SharingNotice::OfflineCopy(result.ok().flatten())),
            }
            false
        });
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn offline_copy_keeps_the_edited_stage_and_does_not_replace_a_namesake() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = bae_model::Project::new();
        let cmd = bae_model::CommandRegistry::with_builtins();
        cmd.execute(
            &mut p.stage,
            &bae_model::AuthorId::system(),
            "prim.create",
            serde_json::json!({"path":"/Offline","prim_type":"Comp"}),
        )
        .unwrap();
        let occupied = dir.path().join("Bob.bae");
        std::fs::write(&occupied, b"existing").unwrap();
        let path = super::save_offline(p.contents(), dir.path(), "Bob").unwrap();
        assert_eq!(std::fs::read(occupied).unwrap(), b"existing");
        assert!(
            bae_model::Project::open(&path)
                .unwrap()
                .stage
                .prim(&"/Offline".parse().unwrap())
                .is_some()
        );
    }
}
