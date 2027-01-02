//! Per-installation plug-in preferences. The UI, scripts and panels share
//! live changes even while an older version of the file is being written.
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};

#[derive(Debug, Default)]
struct Pending {
    values: Map<String, Value>,
    writing: bool,
}

#[derive(Debug, Default)]
pub struct Local {
    path: PathBuf,
    pending: Mutex<Pending>,
    revision: AtomicU64,
}

impl Local {
    /// Ids come from installed manifests. The fallback arrow has the single
    /// segment "pointer", which cannot be the id of an installed package.
    pub fn open(dir: &Path, id: &str) -> Arc<Self> {
        static LIVE: Mutex<Vec<Weak<Local>>> = Mutex::new(Vec::new());
        if dir.as_os_str().is_empty()
            || id.is_empty()
            || !id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'.'))
        {
            return Arc::default();
        }
        let path = dir.join("plugin-settings").join(format!("{id}.json"));
        let mut live = LIVE.lock().unwrap();
        live.retain(|a| a.strong_count() > 0);
        if let Some(local) = live
            .iter()
            .filter_map(Weak::upgrade)
            .find(|a| a.path == path)
        {
            return local;
        }
        let values = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let local = Arc::new(Self {
            path,
            pending: Mutex::new(Pending {
                values,
                writing: false,
            }),
            revision: AtomicU64::default(),
        });
        live.push(Arc::downgrade(&local));
        local
    }

    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    pub fn get(&self, key: &str) -> Value {
        self.pending
            .lock()
            .unwrap()
            .values
            .get(key)
            .cloned()
            .unwrap_or_default()
    }

    /// Merge only the controls still present. A reset removes their overrides.
    pub fn change(self: &Arc<Self>, patch: &Value, reset: bool) {
        let Some(patch) = patch.as_object() else {
            return;
        };
        let mut pending = self.pending.lock().unwrap();
        for (key, value) in patch {
            if reset {
                pending.values.remove(key);
            } else {
                pending.values.insert(key.clone(), value.clone());
            }
        }
        self.revision.fetch_add(1, Ordering::Release);
        if self.path.as_os_str().is_empty() || pending.writing {
            return;
        }
        pending.writing = true;
        let local = self.clone();
        if let Err(e) = std::thread::Builder::new().spawn(move || local.write()) {
            pending.writing = false;
            tracing::warn!("could not save plug-in settings: {e}");
        }
    }

    // One writer per file. Never hold the values lock over filesystem calls.
    fn write(&self) {
        let mut pending = self.pending.lock().unwrap();
        loop {
            let revision = self.revision();
            let bytes = serde_json::to_vec(&pending.values).expect("JSON values");
            drop(pending);
            if let Err(e) = bae_platform::settings::write_atomic(&self.path, &bytes) {
                tracing::warn!("could not save plug-in settings: {e}");
            }
            pending = self.pending.lock().unwrap();
            if revision == self.revision() {
                pending.writing = false;
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn plugin_settings_survive_reopen_updates_reset_and_bad_files() {
        let dir = tempfile::tempdir().unwrap();
        let open = |id| Local::open(dir.path(), id);
        let id = "com.example.panel";
        let a = open(id);
        let path = a.path.clone();
        let wait = |a: &Local| {
            let start = std::time::Instant::now();
            while a.pending.lock().unwrap().writing {
                assert!(start.elapsed().as_secs() < 5);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        a.change(&json!({"old": true, "size": 80}), false);
        assert_eq!(open(id).get("size"), 80);
        assert_eq!(open("com.example.other").get("size"), Value::Null);
        for size in 81..=200 {
            a.change(&json!({"size": size}), false);
        }
        wait(&a);
        drop(a);
        let b = open(id);
        assert_eq!(b.get("size"), 200);
        b.change(&json!({"size": 100}), true);
        wait(&b);
        drop(b);
        let c = open(id);
        assert_eq!(c.get("old"), true);
        assert!(c.get("size").is_null());
        drop(c);
        std::fs::write(path, "{broken").unwrap();
        assert_eq!(open(id).get("old"), Value::Null);
    }
}
