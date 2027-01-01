//! Point tracker discovery. A tracker-only plug-in has no resident process.
pub use bae_aex_host::ipc::{Runner, TrackFrame, TrackPoint};
use bae_aex_host::stay::Tracker;
use parking_lot::Mutex;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Method {
    pub plugin: PathBuf,
    pub name: String,
    pub match_name: String,
}

static METHODS: LazyLock<Mutex<Arc<Vec<Method>>>> = LazyLock::new(|| Mutex::new(Arc::default()));

pub(super) fn show(plugin: &Path, trackers: &[Tracker]) {
    let mut methods = METHODS.lock();
    if trackers.is_empty() && !methods.iter().any(|m| m.plugin == plugin) {
        return;
    }
    let all = Arc::make_mut(&mut *methods);
    all.retain(|m| m.plugin != plugin);
    all.extend(trackers.iter().map(|t| Method {
        plugin: plugin.to_owned(),
        name: t.name.clone(),
        match_name: t.match_name.clone(),
    }));
    all.sort_by(|a, b| {
        (&a.name, &a.plugin, &a.match_name).cmp(&(&b.name, &b.plugin, &b.match_name))
    });
}

pub fn methods() -> Arc<Vec<Method>> {
    Arc::clone(&METHODS.lock())
}
