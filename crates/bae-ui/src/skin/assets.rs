//! Resolve assets once, relative to their skin file. Keep original bytes for
//! an exported copy. No file names or file handles reach the widget painters.
use super::{Arc, BTreeMap, Skin};
use bae_prefs::skin::{SkinIcon, parse_icon};
use std::io::Read;
use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Resources {
    pub files: BTreeMap<String, Vec<u8>>,
    pub icons: BTreeMap<String, SkinIcon>,
}

/// Read only a regular file. Reject links in the package, including the
/// icons directory, and limit actual bytes even if a file is being replaced.
fn read(path: &Path, max: usize) -> Result<Vec<u8>, String> {
    let meta = path.symlink_metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > max as u64 {
        return Err("expected a bounded regular skin file".into());
    }
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    file.take(max as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > max {
        return Err("skin file too large".into());
    }
    Ok(bytes)
}

impl Skin {
    /// Read a local or packaged skin, including every referenced resource.
    pub fn from_path(id: &str, path: &Path) -> Result<Self, String> {
        let bytes = read(path, 256 * 1024)?;
        let text = std::str::from_utf8(&bytes).map_err(|e| e.to_string())?;
        let mut skin = Self::from_toml(id, text).map_err(|e| e.to_string())?;
        if skin.name.is_empty() {
            skin.name = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .chars()
                .take(64)
                .collect();
        }
        let root = path.parent().ok_or("missing skin folder")?;
        skin.load_resources(|name, max| {
            if name.starts_with("icons/")
                && !root
                    .join("icons")
                    .symlink_metadata()
                    .is_ok_and(|meta| meta.is_dir())
            {
                return Err("expected a regular icons directory".into());
            }
            read(&root.join(name), max)
        })?;
        Ok(skin)
    }

    /// The caller can supply packaged files, local files or built-in bytes.
    /// Replace the previous set only after every asset has been validated.
    pub fn load_resources(
        &mut self,
        mut load: impl FnMut(&str, usize) -> Result<Vec<u8>, String>,
    ) -> Result<(), String> {
        let mut set = Resources::default();
        if let Some(extra) = &self.extension {
            for (key, path) in &extra.icons {
                let bytes = load(path, 32 * 1024)?;
                set.icons.insert(key.clone(), parse_icon(&bytes)?);
                set.files.insert(path.clone(), bytes);
            }
        }
        self.resources = Arc::new(set);
        Ok(())
    }
}
