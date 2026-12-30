//! The reader announces an AEIO file type, but no effect, menu or idle hook.
//! AE 26.2.1 arm64, first reader (one extension, no Mac file kind):
//! AcquireSuite("AEGP Register Suite", 6) = 0, AEGP_RegisterIO(B3fr) = 0.
//! AE rejected three.b3f before VerifyFileImportable. BAE still accepts
//! an extension-only candidate. Success here only tests registration.
mod install;

use bae_aex_host::ipc::Runner;
use install::{RUNNER, install};
use std::path::Path;

#[test]
fn startup_reports_a_reader_even_when_it_does_not_stay() {
    let dir = tempfile::tempdir().unwrap();
    let plugin = install(dir.path(), "aeio_reader", true);
    let mut runner = Runner::start(Path::new(RUNNER)).unwrap();
    let stays = runner.stay(&plugin, 0).unwrap();
    assert!(!stays.idle);
    assert!(stays.commands.is_empty());
    // Check exactly what a future start can read from the cache, including
    // the AEGP_RegisterIO signature. No runner-local handles are serialized.
    let cached = serde_json::to_value(stays).unwrap();
    let formats = cached["formats"]
        .as_array()
        .expect("missing registered file formats");
    assert_eq!(formats.len(), 1);
    let reader = &formats[0];
    assert_eq!(reader["index"], 0);
    assert_eq!(reader["signature"], i32::from_be_bytes(*b"B3fr"));
    assert_eq!(reader["name"], "BAE Three");
    assert_eq!(reader["extensions"], serde_json::json!(["b3f"]));
    assert!(reader["creates"].is_null());
}
