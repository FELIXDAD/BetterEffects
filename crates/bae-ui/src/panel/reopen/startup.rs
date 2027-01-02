//! Startup pacing shared by ScriptUI, CEP and web panels. Only an actual
//! presentation advances the clock, never a repeated layout pass.
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
use std::time::{Duration, Instant};

const SCRIPT: u8 = 3;

struct Opening {
    // The host may be recording this initialization for crash recovery.
    _activity: Box<dyn Send + Sync>,
    key: String,
    began: Instant,
    reported: bool,
}

use crate::{PanelId, tr};

pub struct Startup {
    frames: AtomicU8,
    file: PathBuf,
    script: Mutex<Option<Opening>>,
    slow: Mutex<Vec<String>>,
    held: Mutex<Vec<String>>,
    pub interrupted: bool,
}

impl Startup {
    pub fn new(file: PathBuf, interrupted: bool, restored: &[PanelId]) -> Self {
        let slow: Vec<String> = std::fs::read(&file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let mut held = slow.clone();
        if interrupted {
            for id in restored {
                let key = id.kind();
                if (key.starts_with("cep.")
                    || key.starts_with("scriptui.")
                    || key.starts_with("extension.cep."))
                    && !held.iter().any(|k| k == key)
                {
                    held.push(key.to_owned());
                }
            }
        }
        // Keep the notice across clean restarts until a manual retry succeeds.
        if held != slow {
            save(&file, &held);
        }
        Self {
            frames: AtomicU8::new(0),
            file,
            script: Mutex::default(),
            slow: Mutex::new(held.clone()),
            held: Mutex::new(held),
            interrupted,
        }
    }

    pub fn presented(&self) {
        let n = self.frames.load(Relaxed);
        if n < 2 {
            self.frames.store(n + 1, Relaxed);
        }
    }

    /// The script is queued during layout. Pages are created after presenting.
    /// In either order a complete frame separates two starts.
    pub fn take(&self) -> bool {
        self.frames.compare_exchange(2, 0, Relaxed, Relaxed).is_ok()
    }

    /// ScriptUI can yield to the event loop many times before showing its
    /// first window. Keep this slot until the script shows it or ends.
    pub fn script_started(&self, key: &str, began: Instant, activity: impl Send + Sync + 'static) {
        self.frames.store(SCRIPT, Relaxed);
        *self.script.lock().unwrap() = Some(Opening {
            _activity: Box::new(activity),
            key: key.to_owned(),
            began,
            reported: false,
        });
    }

    /// The script host already has this frame's windows. A missing window
    /// means initialization failed or was stopped before the first display.
    pub fn observe_script<'a>(&self, find: impl FnOnce(&str) -> Option<(&'a str, bool)>) {
        if self.frames.load(Relaxed) != SCRIPT {
            return;
        }
        let mut state = self.script.lock().unwrap();
        let Some(opening) = state.as_mut() else {
            return;
        };
        let elapsed = opening.began.elapsed();
        let window = find(&opening.key);
        if let Some((name, true)) = window {
            if !opening.reported && elapsed >= Duration::from_secs(3) {
                tracing::warn!("ScriptUI initialization still running after 3s: {name}");
                opening.reported = true;
            }
            return;
        }
        self.finished(&opening.key, elapsed, window.is_some());
        *state = None;
        self.frames.store(0, Relaxed);
    }

    pub fn held(&self, key: &str) -> bool {
        self.held.lock().unwrap().iter().any(|id| id == key)
    }

    /// Call only after all trust checks. An explicit retry is not approval.
    pub fn ready(&self, ui: &mut egui::Ui, key: &str) -> bool {
        if !self.held(key) {
            return true;
        }
        ui.label(tr(
            "This panel opened slowly last time. Click here to open it.",
        ));
        if !ui.button(tr("Open Panel")).clicked() {
            return false;
        }
        self.held.lock().unwrap().retain(|id| id != key);
        true
    }

    /// Do not write anything on ordinary opens. A fast retry must succeed
    /// before it removes a previous warning. Save keys, never page paths.
    pub fn finished(&self, key: &str, elapsed: Duration, ok: bool) {
        let mut slow = self.slow.lock().unwrap();
        let was = slow.iter().any(|id| id == key);
        let late = elapsed >= Duration::from_secs(3);
        if !ok && !self.held(key) {
            self.held.lock().unwrap().push(key.to_owned());
        }
        if late && !was {
            slow.push(key.to_owned());
        } else if ok && !late && was {
            slow.retain(|id| id != key);
        } else {
            return;
        }
        save(&self.file, &slow);
    }
}

fn save(file: &std::path::Path, slow: &[String]) {
    if !file.as_os_str().is_empty()
        && let Err(e) = std::fs::write(file, serde_json::to_vec(slow).unwrap())
    {
        tracing::warn!("cannot save slow panel list: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_presented_frame_spaces_out_script_and_page_creation() {
        let starts = Startup::new(PathBuf::new(), false, &[]);
        for _ in 0..3 {
            assert!(!starts.take());
            starts.presented();
            assert!(!starts.take());
            starts.presented();
            assert!(starts.take());
        }
    }
    #[test]
    fn yielding_during_script_initialization_is_not_a_successful_retry() {
        let file = std::env::temp_dir().join(format!("bae-yield-{}", std::process::id()));
        let read = || Startup::new(file.clone(), false, &[]);
        let starts = read();
        let id = "scriptui.1";
        starts.script_started(id, Instant::now() - Duration::from_secs(4), ());
        for _ in 0..3 {
            starts.presented();
            starts.observe_script(|key| (key == id).then_some(("test.jsx", true)));
            assert!(!starts.take());
        }
        starts.observe_script(|_| Some(("test.jsx", false)));
        assert!(read().held(id));
        starts.presented();
        assert!(!starts.take());
        starts.presented();
        assert!(starts.take());
        starts.script_started(id, Instant::now(), ());
        starts.observe_script(|_| None);
        assert!(starts.held(id) && read().held(id));
        starts.script_started(id, Instant::now(), ());
        starts.observe_script(|_| Some(("test.jsx", false)));
        assert!(!read().held(id));
        std::fs::remove_file(file).unwrap();
    }
    #[test]
    fn recovery_only_holds_restored_panels_and_fast_success_clears_the_slow_one() {
        let file = std::env::temp_dir().join(format!("bae-reopen-{}", std::process::id()));
        let panels = [
            PanelId::new("extension.cep.2.web:2"),
            PanelId::new("scriptui.1"),
            PanelId::new("cep.3"),
            PanelId::new("timeline"),
        ];
        let read = |bad| Startup::new(file.clone(), bad, &panels);
        let first = read(true);
        assert!(
            first.held("extension.cep.2.web") && first.held("scriptui.1") && !first.held("new")
        );
        assert!(read(false).held("cep.3"));
        assert!(!first.held("timeline"));
        first.finished("extension.cep.2.web", Duration::ZERO, true);
        assert!(!read(false).held("extension.cep.2.web"));
        first.finished("extension.cep.2.web", Duration::from_secs(60), true);
        first.finished("scriptui.1", Duration::from_millis(20), true);
        let next = read(false);
        assert!(next.held("extension.cep.2.web") && !next.held("scriptui.1"));
        next.finished("extension.cep.2.web", Duration::ZERO, false);
        assert!(read(false).held("extension.cep.2.web"));
        next.finished("extension.cep.2.web", Duration::ZERO, true);
        assert!(!read(false).held("extension.cep.2.web"));
        std::fs::remove_file(file).unwrap();
    }
}
