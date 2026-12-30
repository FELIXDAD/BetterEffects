//! Persistent per-plugin panel settings. An uninstall and a page write use
//! the same lock: work queued by an old page cannot recreate deleted data.
use serde_json::Value;
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

const LIMIT: usize = 256 * 1024;
static TURN: Mutex<()> = Mutex::new(());

fn file(data: &Path, id: &str) -> io::Result<PathBuf> {
    let denied = || io::Error::from(io::ErrorKind::PermissionDenied);
    if crate::id::check_plugin_id(id).is_err() || bae_model::is_windows_device_name(id) {
        return Err(denied());
    }
    let mut path = data.to_owned();
    for part in ["plugin-data", id, "settings.json"] {
        path.push(part);
        match path.symlink_metadata() {
            Ok(m) => {
                if m.is_symlink() {
                    return Err(denied());
                }
                #[cfg(windows)]
                if std::os::windows::fs::MetadataExt::file_attributes(&m) & 0x400 != 0 {
                    return Err(denied());
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e),
        }
    }
    Ok(path)
}

/// Read the whole value or atomically replace it. Call off the event thread.
pub fn access(
    data: &Path,
    id: &str,
    revoked: &AtomicBool,
    set: Option<Value>,
) -> io::Result<Value> {
    let _turn = TURN.lock().unwrap();
    if revoked.load(Ordering::Acquire) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let path = file(data, id)?;
    let invalid = || io::Error::from(io::ErrorKind::InvalidData);
    if let Some(value) = set {
        let bytes = serde_json::to_vec(&value)?;
        if bytes.len() > LIMIT {
            return Err(invalid());
        }
        bae_platform::settings::write_atomic(&path, &bytes)?;
        return Ok(Value::Null);
    }
    let mut bytes = Vec::new();
    match fs::File::open(path) {
        Ok(f) => f.take(LIMIT as u64 + 1).read_to_end(&mut bytes)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Value::Null),
        Err(e) => return Err(e),
    };
    if bytes.len() > LIMIT {
        return Err(invalid());
    }
    Ok(serde_json::from_slice(&bytes)?)
}

/// Called only after successful removal, page revocation and explicit consent.
pub fn clear(data: &Path, id: &str) -> io::Result<()> {
    let _turn = TURN.lock().unwrap();
    match fs::remove_file(file(data, id)?) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

#[test]
fn settings_are_private_bounded_and_stay_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    let old = AtomicBool::new(false);
    let save = |n| access(data, "test.one", &old, Some(Value::String("x".repeat(n))));
    let get = |id| access(data, id, &AtomicBool::new(false), None).unwrap();
    save(262_142).unwrap();
    assert!(save(262_143).is_err());
    assert_eq!(get("test.one").as_str().unwrap().len(), 262_142);
    assert_eq!(get("test.two"), Value::Null);
    assert!(file(data, "../other").is_err());
    #[cfg(unix)]
    {
        let other = data.join("plugin-data/test.two");
        std::os::unix::fs::symlink(data.join("plugin-data/test.one"), other).unwrap();
        assert!(access(data, "test.two", &old, None).is_err());
        assert!(clear(data, "test.two").is_err());
    }
    old.store(true, Ordering::Release);
    clear(data, "test.one").unwrap();
    assert!(save(1).is_err());
    assert_eq!(get("test.one"), Value::Null);
}
