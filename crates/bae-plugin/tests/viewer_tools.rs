//! Installation checks use the same path as the market and the live registrar.

use bae_plugin::{DirSource, MemorySource, Package};
use std::path::Path;

#[test]
fn viewer_tool_examples_install_on_their_own_shelves() {
    for (folder, kind, category) in [
        ("bspline", "tool", "mask-path"),
        ("framing", "viewer-guide", "composition"),
        ("portrait-safe", "viewer-guide", "safe-area"),
    ] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../plugins/examples")
            .join(folder);
        let package =
            Package::load(&DirSource::new(path)).unwrap_or_else(|e| panic!("{folder}: {e:?}"));
        assert_eq!(package.manifest.shelves(), [(kind, Some(category.into()))]);
        assert!(package.warnings.is_empty(), "{:?}", package.warnings);
    }
}

#[test]
fn viewer_tool_requires_a_writable_installed_module_and_a_known_slot() {
    let source = include_str!("../../../plugins/examples/bspline/bae-plugin.toml");
    let loads = |manifest: &str, js: &str| {
        let files = MemorySource::new("pen")
            .with_file("bae-plugin.toml", manifest)
            .with_file("tool.js", js);
        Package::load(&files).is_ok()
    };
    let js = "throw Error('must not run at install'); export function onEvent() {}";
    assert!(loads(source, js));
    for (before, after) in [
        ("path.pen", "transform"),
        ("mask-path", "speed-graph"),
        ("write", "read"),
        ("1.2", "1.1"),
        ("tool.js", "../tool.js"),
    ] {
        assert!(!loads(&source.replace(before, after), js), "{before}");
    }
    for broken in [
        "throw 1",
        "export function onEvent(",
        "import 'fs'; export function onEvent() {}",
    ] {
        assert!(!loads(source, broken));
    }
}

#[test]
fn viewer_tool_rejects_bad_guide_geometry() {
    let base = include_str!("../../../plugins/examples/portrait-safe/bae-plugin.toml");
    for invalid in [
        "[[0.0, 0.1]]",
        "[[nan, 0.0], [1.0, 1.0]]",
        "[[0.0, 0.0], [1.1, 0.5]]",
    ] {
        let manifest = format!(
            "{}draw = [{{ kind = 'line', points = {invalid} }}]",
            base.split_once("draw =").unwrap().0
        );
        let files = MemorySource::new("guide").with_file("bae-plugin.toml", manifest);
        assert!(Package::load(&files).is_err());
    }
}
