//! Point tracker discovery. A tracker-only plug-in has no resident process.
pub use bae_aex_host::input::{TrackFrame, TrackPoint, Worker as Runner};
use bae_aex_host::stay::Tracker;
use parking_lot::Mutex;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Method {
    pub options: bool,
    pub plugin: PathBuf,
    pub name: String,
    pub match_name: String,
}

static METHODS: LazyLock<Mutex<Arc<[Method]>>> = LazyLock::new(|| Mutex::new(Arc::default()));

pub(super) fn show(plugin: &Path, trackers: &[Tracker]) {
    let mut methods = METHODS.lock();
    if trackers.is_empty() && !methods.iter().any(|m| m.plugin == plugin) {
        return;
    }
    let mut all: Vec<_> = methods
        .iter()
        .filter(|m| m.plugin != plugin)
        .cloned()
        .collect();
    all.extend(trackers.iter().map(|t| Method {
        options: t.options,
        plugin: plugin.to_owned(),
        name: t.name.clone(),
        match_name: t.match_name.clone(),
    }));
    all.sort_unstable_by(|a, b| {
        (&a.name, &a.plugin, &a.match_name).cmp(&(&b.name, &b.plugin, &b.match_name))
    });
    *methods = all.into();
}

pub fn methods() -> Arc<[Method]> {
    Arc::clone(&METHODS.lock())
}

#[test]
fn replacing_a_tracker_preserves_an_open_options_snapshot() {
    let path = Path::new("test-point.aex");
    let tracker = Tracker {
        options: false,
        name: "Test".into(),
        match_name: "test.point".into(),
    };
    show(path, &[tracker]);
    let previous = methods();
    show(path, &[]);
    assert!(
        previous
            .iter()
            .any(|m| m.plugin == path && m.match_name == "test.point")
    );
    assert!(!methods().iter().any(|m| m.plugin == path));
}
