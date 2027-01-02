//! Only a desktop session arms these breadcrumbs. Ordinary UI events and
//! successful render calls do no file I/O. There is one slot per source:
//! an exited helper must survive the parent exiting normally.
use super::{NATIVE, Product};
use crate::AppDirs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const PACKAGE: u8 = 4;
const ACTIVE: &str = "active-extension.json";
const HELPER: &str = "failed-helper.json";
const LAST: &str = "repair-last";
static STATE: OnceLock<PathBuf> = OnceLock::new();

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Incident {
    pub product: Product,
    pub step: String,
    #[serde(skip)]
    pub helper: bool,
    #[serde(skip)]
    pub repeated: bool,
}

impl Incident {
    fn write(product: Product, step: &str, path: &Path) {
        let note = Self {
            product,
            step: step.into(),
            helper: false,
            repeated: false,
        };
        if let Ok(bytes) = serde_json::to_vec(&note) {
            let _ = crate::settings::write_atomic(path, &bytes);
        }
    }

    /// The process has exited, as opposed to a timeout, a rejected request
    /// or the host intentionally retiring a runner.
    pub fn crashed(plugin: &Path, step: &str) {
        if let Some(state) = STATE.get() {
            Self::write(Product::file(NATIVE, plugin), step, &state.join(HELPER));
        }
    }

    pub fn package_crashed(id: &str, step: &str) {
        if let Some(state) = STATE.get() {
            Self::write(package(id, id), step, &state.join(HELPER));
        }
    }

    pub fn begin(dirs: &AppDirs, interrupted: bool) -> Option<Self> {
        let _ = STATE.set(dirs.state.clone());
        Self::take(&dirs.state, interrupted)
    }

    fn take(state: &Path, interrupted: bool) -> Option<Self> {
        let read = |key| -> Option<Self> {
            let file = state.join(key);
            let bytes = std::fs::read(&file).ok()?;
            let _ = std::fs::remove_file(file);
            serde_json::from_slice(&bytes).ok()
        };
        let helper = read(HELPER);
        let active = interrupted.then(|| read(ACTIVE)).flatten();
        let mut note = active.or_else(|| {
            helper.map(|mut n| {
                n.helper = true;
                n
            })
        })?;
        if note.product.name.trim().is_empty() {
            return None;
        }
        let last = state.join(LAST);
        let id = note.product.files.first().map_or_else(
            || note.product.id.clone(),
            |path| path.to_string_lossy().into_owned(),
        );
        note.repeated = !id.is_empty() && std::fs::read_to_string(&last).is_ok_and(|s| s == id);
        let _ = std::fs::write(last, id);
        Some(note)
    }

    /// An ordinary close breaks a streak, the repair dialog's relaunch does not.
    pub fn end() {
        if let Some(state) = STATE.get()
            && !state.join(HELPER).exists()
        {
            let _ = std::fs::remove_file(state.join(LAST));
        }
    }
}

pub fn package(id: &str, name: &str) -> Product {
    Product {
        kind: PACKAGE,
        id: id.into(),
        name: name.into(),
        ..Default::default()
    }
}

/// A main-thread operation that can run third-party code. Scopes may nest.
#[must_use]
pub struct Running(Option<Vec<u8>>);

pub fn running(step: &str, product: Product) -> Option<Running> {
    let path = STATE.get()?.join(ACTIVE);
    let parent = std::fs::read(&path).ok();
    Incident::write(product, step, &path);
    Some(Running(parent))
}

impl Drop for Running {
    fn drop(&mut self) {
        if std::thread::panicking() {
            return;
        }
        let Some(state) = STATE.get() else { return };
        let path = state.join(ACTIVE);
        if let Some(parent) = self.0.take() {
            let _ = crate::settings::write_atomic(&path, &parent);
        } else {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[test]
fn helper_exits_and_interrupted_calls_are_distinguished_and_consumed_once() {
    let tmp = tempfile::tempdir().unwrap();
    let state = tmp.path();
    let named = |name| Product::file(NATIVE, Path::new(name));
    Incident::write(named("Echo.aex"), "Render", &state.join(HELPER));
    let first = Incident::take(state, false).unwrap();
    assert!(first.helper && !first.repeated);
    assert_eq!(first.product.name, "Echo");
    assert!(Incident::take(state, true).is_none());
    Incident::write(named("Echo.aex"), "Idle", &state.join(ACTIVE));
    let second = Incident::take(state, true).unwrap();
    assert!(!second.helper && second.repeated);
    Incident::write(named("Other.aex"), "Load", &state.join(HELPER));
    assert!(!Incident::take(state, false).unwrap().repeated);
    std::fs::write(state.join(HELPER), b"{").unwrap();
    assert!(Incident::take(state, false).is_none());
}
