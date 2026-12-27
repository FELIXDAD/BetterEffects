//! The file and message dialogs on Android, drawn by the activity (`BaeActivity`).
//!
//! The desktop's are in `dialogs.rs`, with the same names. Android has no open or save panel that
//! gives file-system paths. The activity's browser lists shared storage and gives real paths,
//! which projects and their footage references need.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use bae_android_host::Pick;
use bae_ui::files::{FilePicker, OpenRequest, SaveRequest};
use winit::window::Window;

use crate::files::{FileDialogs, NoDialogs, UnsavedChoice};
use crate::i18n::tr;

/// The dialogs of the file commands and the preferences.
pub struct Native;

/// The dialogs of the modules (File > Import and others).
pub struct NativePicker;

// (The activity owns them, not a window.)
impl Native {
    pub fn new(_: Option<Arc<Window>>) -> Self {
        Self
    }
}

impl NativePicker {
    pub fn new(_: Option<Arc<Window>>) -> Self {
        Self
    }
}

impl FileDialogs for Native {
    fn pick_project(&mut self) -> Option<PathBuf> {
        one(
            Pick::File,
            tr("Open Project"),
            &["bae", "baez", "json", "aep", "mogrt"],
            None,
        )
    }

    fn pick_save_path(&mut self, name: &str, dir: Option<&Path>) -> Option<PathBuf> {
        let kinds = ["bae", "baez", "aep"];
        pick(Pick::Save, tr("Save As"), &kinds, dir, name).pop()
    }

    fn ask_unsaved(&mut self, name: &str) -> UnsavedChoice {
        NoDialogs.ask_unsaved(name)
    }

    fn confirm_replace(&mut self, name: &str) -> bool {
        NoDialogs.confirm_replace(name)
    }

    fn error(&mut self, message: &str) {
        NoDialogs.error(message);
    }
}

impl Native {
    pub(super) fn pick_folder(&self, initial: Option<&Path>) -> Option<PathBuf> {
        one(Pick::Folder, tr("Choose Folder..."), &[], initial)
    }

    pub(super) fn pick_skin(&self) -> Option<PathBuf> {
        one(Pick::File, tr("BAE Skin"), &["toml"], None)
    }

    pub(super) fn save_skin(&self, name: &str) -> Option<PathBuf> {
        NativePicker.save(&SaveRequest {
            title: tr("BAE Skin").to_owned(),
            filters: vec![(String::new(), vec!["toml".to_owned()])],
            directory: None,
            file_name: format!("{name}.toml"),
        })
    }
}

impl FilePicker for NativePicker {
    fn pick_folder(&self, title: &str) -> Option<PathBuf> {
        one(Pick::Folder, title, &[], None)
    }

    fn open(&self, request: &OpenRequest) -> Vec<PathBuf> {
        let mode = match request.multiple {
            true => Pick::Files,
            false => Pick::File,
        };
        pick(mode, &request.title, &offered(&request.filters), None, "")
    }

    fn save(&self, request: &SaveRequest) -> Option<PathBuf> {
        let path = pick(
            Pick::Save,
            &request.title,
            &offered(&request.filters),
            request.directory.as_deref(),
            &request.file_name,
        )
        .pop()?;
        Some(request.with_extension(path))
    }
}

pub(super) fn show_message(title: &str, description: &str) {
    bae_android_host::message(title, description);
}

fn one(mode: Pick, title: &str, extensions: &[&str], dir: Option<&Path>) -> Option<PathBuf> {
    pick(mode, title, extensions, dir, "").pop()
}

/// The extensions of all `filters`; none if any file will do.
fn offered(filters: &[(String, Vec<String>)]) -> Vec<&str> {
    let all = filters.iter().flat_map(|(_, extensions)| extensions);
    let all: Vec<&str> = all.map(String::as_str).collect();
    match all.contains(&"*") {
        true => Vec::new(),
        false => all,
    }
}

fn pick(
    mode: Pick,
    title: &str,
    extensions: &[&str],
    dir: Option<&Path>,
    name: &str,
) -> Vec<PathBuf> {
    let extensions: Vec<String> = extensions.iter().map(|&e| e.to_owned()).collect();
    let dir = dir.map(Path::to_string_lossy).unwrap_or_default();
    bae_android_host::pick(mode, title, &extensions, &dir, name)
        .unwrap_or_default()
        .into_iter()
        .map(PathBuf::from)
        .collect()
}
