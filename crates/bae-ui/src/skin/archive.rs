//! A single TOML file for palettes, or an in-memory archive for skins with
//! assets. No archive entry is ever extracted to a filesystem path.
use super::{Arc, BTreeMap, Resources, Skin};
use std::io::{Cursor, Read, Write};
use std::sync::RwLock;

pub(super) const KEY: &str = "_skin_assets";
const MANIFEST: &str = "skin.toml";
const LIMIT: usize = 16 * 1024 * 1024;

// Preferences carry a content id, not a copy of each image in every draft.
// The host persists referenced archives only when the user confirms.
static LOADED: RwLock<BTreeMap<String, Arc<Resources>>> = RwLock::new(BTreeMap::new());

impl Skin {
    pub fn resource_key(value: &serde_json::Value) -> Option<&str> {
        value
            .get(KEY)?
            .as_str()
            .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
    }

    pub fn resources_loaded(key: &str) -> bool {
        LOADED
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains_key(key)
    }

    pub fn resource_id(&self) -> &str {
        &self.resources.key
    }

    pub fn keep_resources(&self) -> Option<String> {
        let key = &self.resources.key;
        if key.is_empty() {
            return None;
        }
        LOADED
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .entry(key.clone())
            .or_insert_with(|| self.resources.clone());
        Some(key.clone())
    }

    pub(super) fn restore_resources(&mut self, value: &serde_json::Value) -> Result<(), String> {
        if let Some(key) = Self::resource_key(value) {
            self.resources = LOADED
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get(key)
                .cloned()
                .ok_or("missing saved skin assets")?;
        }
        Ok(())
    }

    /// Drop resources that are no longer in the saved preferences or draft.
    pub fn retain_resources(prefs: &bae_prefs::Preferences) {
        Self::retain_referenced(&[prefs]);
    }

    /// During live reload keep the current draft and the saved settings for
    /// Cancel. Earlier versions of a background can then be released at once.
    pub fn retain_referenced(snapshots: &[&bae_prefs::Preferences]) {
        let mut loaded = LOADED
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        loaded.retain(|key, _| {
            snapshots.iter().any(|prefs| {
                prefs
                    .custom_skins()
                    .any(|(_, v)| Self::resource_key(v) == Some(key.as_str()))
            })
        });
    }

    pub fn file_extension(&self) -> &'static str {
        if self.resources.files.is_empty() {
            "toml"
        } else {
            "zip"
        }
    }

    pub fn export_bytes(&self) -> Result<Vec<u8>, String> {
        let text = self.to_toml();
        if self.resources.files.is_empty() {
            if self.extension.as_ref().is_some_and(|e| {
                !e.icons.is_empty() || e.background_file.is_some() || !e.actors.is_empty()
            }) {
                return Err("missing skin assets".into());
            }
            return Ok(text.into_bytes());
        }
        let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let mut write = |name: &str, data: &[u8]| -> Result<(), String> {
            out.start_file(
                name,
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored),
            )
            .map_err(|e| e.to_string())?;
            out.write_all(data).map_err(|e| e.to_string())
        };
        write(MANIFEST, text.as_bytes())?;
        for (name, bytes) in &self.resources.files {
            write(name, bytes)?;
        }
        Ok(out.finish().map_err(|e| e.to_string())?.into_inner())
    }

    pub(super) fn from_archive(id: &str, bytes: &[u8]) -> Result<Skin, String> {
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
        if archive.len() > 181 + 8 * 11 * 60 {
            return Err("too many assets".into());
        }
        let mut files = BTreeMap::new();
        let mut left = LIMIT;
        let mut actor_bytes = bae_prefs::skin::ACTOR_BYTES;
        for i in 0..archive.len() {
            let entry = archive.by_index(i).map_err(|e| e.to_string())?;
            let name = entry.name().map_err(|e| e.to_string())?.into_owned();
            let max = match name.as_str() {
                MANIFEST => 256 * 1024,
                n if n.starts_with("actors/") && n.ends_with(".png") => actor_bytes,
                "background.png" | "background.jpg" => 8 * 1024 * 1024,
                n if n.starts_with("icons/") && n.ends_with(".svg") => 32 * 1024,
                _ => return Err(format!("invalid skin file {name}")),
            };
            let max = usize::min(max, left);
            if !entry.is_file()
                || entry.is_symlink()
                || entry.encrypted()
                || entry.size() > max as u64
            {
                return Err(format!("invalid asset {name}"));
            }
            let mut data = Vec::new();
            entry
                .take(max as u64 + 1)
                .read_to_end(&mut data)
                .map_err(|e| e.to_string())?;
            if name.starts_with("actors/") {
                actor_bytes = actor_bytes
                    .checked_sub(data.len())
                    .ok_or("actors exceed 2 MiB")?;
            }
            left = left.checked_sub(data.len()).ok_or("skin too large")?;
            if data.len() > max || files.insert(name, data).is_some() {
                return Err("oversized or duplicate asset".into());
            }
        }
        let manifest = files.remove(MANIFEST).ok_or("missing skin.toml")?;
        let text = std::str::from_utf8(&manifest).map_err(|e| e.to_string())?;
        let mut skin = Self::from_toml(id, text).map_err(|e| e.to_string())?;
        skin.load_resources(|name, _| files.remove(name).ok_or_else(|| format!("missing {name}")))?;
        if !files.is_empty() {
            return Err("unreferenced skin assets".into());
        }
        Ok(skin)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn archive_round_trip_preserves_icon_and_rejects_spare_files() {
        let text = "skin_version = 2\n[icons]\nEye='icons/Eye.svg'";
        let mut skin = Skin::from_toml("custom-2", text).unwrap();
        skin.load_resources(|_, _| {
            Ok(b"<svg viewBox='0 0 16 16'><path d='M1 1L4 2L5 9Z'/></svg>".to_vec())
        })
        .unwrap();
        let bytes = skin.export_bytes().unwrap();
        assert_eq!(Skin::from_archive(&skin.id, &bytes).unwrap(), skin);
        let saved = skin.to_json();
        assert_eq!(Skin::from_json(&skin.id, &saved).unwrap(), skin);
        assert!(Skin::from_archive(&skin.id, &bytes[..12]).is_err());
        Arc::make_mut(&mut skin.resources)
            .files
            .insert("../extra".into(), vec![1]);
        assert!(Skin::from_archive(&skin.id, &skin.export_bytes().unwrap()).is_err());
    }
}
