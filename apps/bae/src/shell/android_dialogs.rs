//! The file and message dialogs on Android, drawn by the activity (`BaeActivity`).
//!
//! Android has no open or save panel that gives file-system paths. The activity's browser lists
//! shared storage and gives real paths, which projects and their footage references need.

use std::path::{Path, PathBuf};

use bae_android_host::Pick;
use bae_ui::files::{FilePicker, OpenRequest, SaveRequest};

use super::dialogs::{Native, NativePicker, offered, with_extension};
use crate::files::{FileDialogs, NoDialogs, UnsavedChoice};
use crate::i18n::tr;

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
        save(tr("Save As"), &["bae", "baez", "aep"], dir, name)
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
        save(tr("BAE Skin"), &["toml"], None, &format!("{name}.toml"))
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
        save(
            &request.title,
            &offered(&request.filters),
            request.directory.as_deref(),
            &request.file_name,
        )
    }
}

pub(super) fn show_message(title: &str, description: &str) {
    bae_android_host::message(title, description);
}

fn one(mode: Pick, title: &str, extensions: &[&str], dir: Option<&Path>) -> Option<PathBuf> {
    pick(mode, title, extensions, dir, "").pop()
}

/// A path to save at.
fn save(title: &str, extensions: &[&str], dir: Option<&Path>, name: &str) -> Option<PathBuf> {
    let path = pick(Pick::Save, title, extensions, dir, name).pop()?;
    Some(with_extension(path, extensions))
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
