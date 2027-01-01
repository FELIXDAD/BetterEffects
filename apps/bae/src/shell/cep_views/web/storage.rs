//! Only the trusted package id contributes to a settings path. Never expose
//! that path, or feed a page-supplied path into a file operation.

use crate::cep::WebPage;
use crate::document::Document;
use bae_model::PrimPath;
use bae_motion::extension_data;
use bae_platform::AppDirs;
use bae_script::ProjectAccess;
use bae_ui::files::{OpenRequest, SaveRequest, SharedFilePicker};
use serde_json::{Map, Value, json};
use std::io::Read;
use std::path::Path;

const LOCAL: usize = 64 * 1024;
pub(super) const FILE: usize = 16 * 1024 * 1024;

fn read(path: &Path, max: usize) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path).map_err(|_| "file unavailable")?;
    if !file
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= max as u64)
    {
        return Err("file size limit".into());
    }
    file.take(max as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "file unavailable")?;
    if bytes.len() > max {
        return Err("file size limit".into());
    }
    Ok(bytes)
}

fn entry(value: Option<Value>) -> Value {
    // Omit the field for a missing key. JSON null remains a valid value.
    value.map_or_else(|| json!({}), |v| json!({"value":v}))
}

fn local(path: &Path, key: &str, action: &str, value: Option<&Value>) -> Result<Value, String> {
    let mut map: Map<String, Value> = if path.exists() {
        serde_json::from_slice(&read(path, LOCAL)?).map_err(|_| "invalid local settings")?
    } else {
        Map::new()
    };
    if action == "get" {
        return Ok(entry(map.remove(key)));
    }
    if let Some(value) = value {
        map.insert(key.to_owned(), value.clone());
    } else if map.remove(key).is_none() {
        return Ok(Value::Null);
    }
    let bytes = serde_json::to_vec(&map).map_err(|_| "invalid settings")?;
    if bytes.len() > LOCAL || map.len() > extension_data::MAX_KEYS {
        return Err("local storage limit exceeded".into());
    }
    bae_platform::settings::write_atomic(path, &bytes).map_err(|_| "local settings unavailable")?;
    Ok(Value::Null)
}

pub(super) fn store(
    page: &WebPage,
    doc: &mut Document,
    app: &bae_app::App,
    request: &Value,
) -> Result<Value, String> {
    if !page.permissions.storage {
        return Err("storage permission required".into());
    }
    let key = request["key"]
        .as_str()
        .filter(|s| extension_data::valid_key(s))
        .ok_or("invalid key")?;
    let action = request["action"].as_str().ok_or("invalid action")?;
    let value = match action {
        "get" | "remove" => None,
        "set" => Some(request.get("value").ok_or("expected JSON value")?),
        _ => return Err("invalid action".into()),
    };
    if request["scope"] == "local" {
        let dirs = app
            .resource::<AppDirs>()
            .ok_or("local settings unavailable")?;
        let path = dirs.config_file(&format!("extensions/{}.json", page.plugin));
        return local(&path, key, action, value);
    }
    let access = page.permissions.project.unwrap_or(ProjectAccess::Read);
    if access == ProjectAccess::None || (action != "get" && access != ProjectAccess::Write) {
        return Err("project permission required".into());
    }
    let path: Option<PrimPath> =
        serde_json::from_value(request["scope"].clone()).map_err(|_| "invalid scope")?;
    if action == "get" {
        return extension_data::get(doc.stage(), &page.plugin, path.as_ref(), key)
            .map(entry)
            .map_err(|e| e.to_string());
    }
    doc.panel_edit(&page.title, |tx| {
        extension_data::set(tx, &page.plugin, path.as_ref(), key, value)
    })?;
    Ok(Value::Null)
}

fn picker<'a>(
    app: &'a bae_app::App,
    page: &WebPage,
    grant: &str,
) -> Result<&'a SharedFilePicker, String> {
    if !page.permissions.filesystem.iter().any(|g| g == grant) {
        return Err("user-picked file permission required".into());
    }
    app.resource().ok_or_else(|| "picker unavailable".into())
}

/// Binary transfers start with a little-endian name length, then UTF-8 name
/// bytes and the payload. Zero response bytes mean the user cancelled.
pub(super) fn open(app: &bae_app::App, page: &WebPage) -> Result<Vec<u8>, String> {
    let picker = picker(app, page, "read:user-picked")?;
    let Some(path) = picker
        .0
        .open(&OpenRequest {
            title: page.title.clone(),
            ..Default::default()
        })
        .pop()
    else {
        return Ok(Vec::new());
    };
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("invalid name")?;
    let bytes = read(&path, FILE)?;
    let mut out = Vec::with_capacity(4 + name.len() + bytes.len());
    out.extend_from_slice(&(name.len() as u32).to_le_bytes());
    out.extend_from_slice(name.as_bytes());
    out.extend_from_slice(&bytes);
    Ok(out)
}

fn unpack(bytes: &[u8]) -> Option<(&str, &[u8])> {
    let (len, data) = bytes.split_at_checked(4)?;
    let len = u32::from_le_bytes(len.try_into().ok()?) as usize;
    let (name, body) = data.split_at_checked(len)?;
    let name = std::str::from_utf8(name).ok()?;
    (body.len() <= FILE
        && (1..=255).contains(&len)
        && !name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        && !name.chars().any(char::is_control)
        && !name.starts_with(['.', '~'])
        && name.trim() == name)
        .then_some((name, body))
}

// Check both the suggestion and the user's final name. Windows strips
// trailing dots/spaces and treats a colon as a stream separator.
static BLOCKED_SUFFIXES: &[&str] = &[
    "app",
    "applescript",
    "appx",
    "bash",
    "bat",
    "bundle",
    "cmd",
    "com",
    "command",
    "cpl",
    "desktop",
    "dll",
    "dmg",
    "dylib",
    "exe",
    "fish",
    "hta",
    "jar",
    "js",
    "jse",
    "jsx",
    "jsxbin",
    "lnk",
    "msi",
    "msix",
    "msp",
    "pif",
    "pkg",
    "pl",
    "ps1",
    "psm1",
    "py",
    "rb",
    "reg",
    "scpt",
    "scr",
    "sh",
    "so",
    "url",
    "vbe",
    "vbs",
    "workflow",
    "wsf",
    "wsh",
    "zsh",
];

fn safe_name(path: &Path) -> Result<(), String> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("invalid filename")?;
    let trimmed = name.trim_end_matches([' ', '.']);
    let suffix = trimmed
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if name.contains(':') || BLOCKED_SUFFIXES.binary_search(&suffix.as_str()).is_ok() {
        return Err("permission denied: panels cannot save executable files or shortcuts".into());
    }
    Ok(())
}

pub(super) fn save(app: &bae_app::App, page: &WebPage, bytes: &[u8]) -> Result<Value, String> {
    let picker = picker(app, page, "write:user-picked")?;
    let (name, body) = unpack(bytes).ok_or("invalid filename or file size limit")?;
    safe_name(Path::new(name))?;
    let Some(path) = picker.0.save(&SaveRequest {
        title: page.title.clone(),
        file_name: name.into(),
        ..Default::default()
    }) else {
        return Ok(Value::Null);
    };
    safe_name(&path)?;
    bae_platform::settings::write_atomic(&path, body).map_err(|_| "file unavailable")?;
    Ok(Value::Bool(true))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn panel_suffix_lookup_matches_the_original_blocklist() {
        const OLD: [&str; 45] = [
            "exe",
            "bat",
            "cmd",
            "com",
            "scr",
            "ps1",
            "psm1",
            "vbs",
            "vbe",
            "lnk",
            "msi",
            "msp",
            "msix",
            "appx",
            "app",
            "command",
            "sh",
            "bash",
            "zsh",
            "fish",
            "pkg",
            "dmg",
            "dll",
            "cpl",
            "hta",
            "pif",
            "reg",
            "url",
            "js",
            "jse",
            "jsx",
            "jsxbin",
            "wsf",
            "wsh",
            "jar",
            "py",
            "pl",
            "rb",
            "scpt",
            "applescript",
            "workflow",
            "dylib",
            "bundle",
            "so",
            "desktop",
        ];
        let sorted = |names: &[&str]| names.windows(2).all(|pair| pair[0] < pair[1]);
        assert!(sorted(BLOCKED_SUFFIXES));
        assert!(!sorted(&["sh", "app"]));
        assert!(!sorted(&["js", "js"]));
        let mut expected = OLD;
        expected.sort_unstable();
        assert_eq!(expected.as_slice(), BLOCKED_SUFFIXES);
        let reason = "permission denied: panels cannot save executable files or shortcuts";
        for suffix in OLD {
            for name in [
                format!("a.{suffix}"),
                format!("a.b.{}. ", suffix.to_ascii_uppercase()),
            ] {
                assert_eq!(safe_name(Path::new(&name)).unwrap_err(), reason);
            }
            assert!(safe_name(Path::new(&format!("a.{suffix}.json"))).is_ok());
        }
        // The original policy is a denylist. A new suffix is not itself executable.
        for name in ["notes.unknown", "photo.ExEa", "no_suffix", "image.png"] {
            assert!(safe_name(Path::new(name)).is_ok());
        }
    }

    #[test]
    fn panel_save_refuses_executables_even_after_the_picker_renames_a_file() {
        for ext in [
            "exe", "bat", "cmd", "com", "scr", "ps1", "vbs", "lnk", "msi", "app", "command", "sh",
            "pkg", "dmg", "jse", "js", "jsx", "scpt", "url",
        ] {
            assert!(
                safe_name(Path::new(&format!(
                    "frame.png.{}.",
                    ext.to_ascii_uppercase()
                )))
                .is_err()
            );
        }
        assert!(safe_name(Path::new("frame.png:stream")).is_err());
        assert!(safe_name(Path::new("notes.exe.json")).is_ok());
    }
    #[test]
    fn panel_local_settings_and_file_envelope() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("prefs.json");
        local(&path, "a", "set", Some(&Value::Null)).unwrap();
        assert_eq!(
            local(&path, "a", "get", None).unwrap(),
            json!({"value":null})
        );
        assert!(local(&path, "a", "set", Some(&json!("x".repeat(LOCAL)))).is_err());
        local(&path, "a", "remove", None).unwrap();
        assert_eq!(local(&path, "a", "get", None).unwrap(), json!({}));
        for name in ["..", "a/b", r"a\b", "c:x", "a\0b"] {
            let bytes = [&(name.len() as u32).to_le_bytes()[..], name.as_bytes()].concat();
            assert!(unpack(&bytes).is_none());
        }
        assert_eq!(unpack(b"\x01\0\0\0x\0\xff"), Some(("x", &b"\0\xff"[..])));
    }
}
