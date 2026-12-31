//! Run the same ordinary and interactive registrations as the AE probe.
mod install;

use bae_aex_host::ipc::Runner;
use install::{RUNNER, install};
use std::path::Path;

#[test]
fn discovery_reports_both_renderers_without_menu_or_idle_hooks() {
    let dir = tempfile::tempdir().unwrap();
    let plugin = install(dir.path(), "artisan", true);
    let mut runner = Runner::start(Path::new(RUNNER)).unwrap();
    let found = runner.stay(&plugin, 0).unwrap();
    assert!(found.commands.is_empty());
    assert!(!found.idle);
    // Inspect the public cache record: returning success alone is not discovery.
    let saved = serde_json::to_value(found).unwrap();
    let renderers = saved["artisans"].as_array().expect("renderer descriptions");
    for (key, name, interactive) in [
        ("BAE Test Scene", "BAE Scene", false),
        ("BAE Test View", "BAE View", true),
    ] {
        let r = renderers.iter().find(|r| r["match_name"] == key).unwrap();
        assert_eq!(r["name"], name);
        assert_eq!(r["interactive"], interactive);
        assert_eq!(r["api"], serde_json::json!([1, 0]));
        assert_eq!(r["version"], serde_json::json!([1, 3]));
        assert_eq!(r["query"], true);
    }
}
