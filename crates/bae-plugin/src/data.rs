//! Validation shared by the package inspector and the installer.
//! Typed readers are supplied by the host to keep this crate independent of the UI.

use crate::{Diagnostic, PackageSource, manifest::DataDecl};
use std::{path::Path, sync::OnceLock};

pub type Payload = std::sync::Arc<dyn std::any::Any + Send + Sync>;
type Reader = fn(&str, &Path, &[u8]) -> Result<Payload, String>;
static READER: OnceLock<Reader> = OnceLock::new();

pub fn set_reader(reader: Reader) {
    let _ = READER.set(reader);
}

pub(crate) fn check(item: &DataDecl, source: &dyn PackageSource) -> Result<Payload, Diagnostic> {
    let fail = |reason: &str| Diagnostic::error(&item.file, reason);
    let path = source
        .root()
        .unwrap_or_else(|| Path::new(""))
        .join(&item.file);
    if let Some(root) = source.root() {
        let local = path
            .canonicalize()
            .and_then(|p| root.canonicalize().map(|dir| p.starts_with(dir)));
        if !local.unwrap_or(false) || !path.is_file() {
            return Err(fail("expected a file inside this package"));
        }
    }
    let read = || -> std::io::Result<Vec<u8>> {
        if source.root().is_none() {
            return source.read_text(&item.file).map(String::into_bytes);
        }
        use std::io::Read as _;
        let mut bytes = Vec::new();
        std::fs::File::open(&path)?
            .take(item.file_limit() + 1)
            .read_to_end(&mut bytes)?;
        Ok(bytes)
    };
    let bytes = read().map_err(|e| fail(&e.to_string()))?;
    if bytes.is_empty() || bytes.len() as u64 > item.file_limit() {
        return Err(fail("empty or oversized data file"));
    }
    if let Some(reader) = READER.get() {
        return reader(&item.kind, &path, &bytes).map_err(|e| fail(&e));
    } else if item.file.ends_with(".json") {
        let v: serde_json::Value =
            serde_json::from_slice(&bytes).map_err(|e| fail(&e.to_string()))?;
        if !v.is_object() {
            return Err(fail("expected a JSON object"));
        }
    }
    Ok(std::sync::Arc::new(()))
}
