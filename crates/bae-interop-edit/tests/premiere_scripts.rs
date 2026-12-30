//! The scripts that run in Premiere (`bridges/pr`) without Premiere:
//! `bridges/pr/tests/harness.js` runs them against a small mock of its
//! scripting with ES3's functions only. Without node that is skipped and says so.

use std::path::{Path, PathBuf};
use std::process::Command;

fn bridge() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bridges/pr")
}

fn node() -> Option<Command> {
    let node = std::env::var_os("BAE_NODE").unwrap_or_else(|| "node".into());
    if Command::new(&node).arg("--version").output().is_err() {
        eprintln!("skipped: no node (BAE_NODE)");
        return None;
    }
    Some(Command::new(node))
}

#[test]
fn scripts_against_a_mock_of_premiere() {
    let Some(mut node) = node() else { return };
    let out = node
        .current_dir(bridge().join("tests"))
        .arg("harness.js")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    let errors = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success() && said.contains(" checks, 0 failed"),
        "{said}{errors}"
    );
}

/// ExtendScript reads a script without a byte order mark in the system's
/// encoding.
#[test]
fn scripts_are_ascii() {
    let bytes = std::fs::read(bridge().join("panel/host.jsx")).unwrap();
    let at = bytes.iter().position(|b| !b.is_ascii());
    let line = at.map(|at| bytes[..at].iter().filter(|b| **b == b'\n').count() + 1);
    assert_eq!(line, None, "not ASCII");
}

/// The panel as it is installed: all of its files, signed as they are. (After
/// a change there: `python3 bridges/pr/sign.py`.)
#[test]
fn the_panel_is_signed_and_whole() {
    use bae_interop_edit::panel::{install, installed};
    let folder = tempfile::tempdir().unwrap();
    let extensions = folder.path().join("CEP/extensions");
    assert_eq!(installed(&extensions), None);
    install(&extensions).unwrap();
    assert_eq!(installed(&extensions), Some(true));
    let panel = extensions.join("org.bae.premiere");
    assert_eq!(
        bae_cep::signature::check(&panel),
        bae_cep::signature::Signature::Matches
    );
    let names = |dir: &Path| {
        let mut out = Vec::new();
        let mut dirs = vec![dir.to_owned()];
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(d).unwrap() {
                let path = e.unwrap().path();
                if path.is_dir() {
                    dirs.push(path);
                } else {
                    out.push(path.strip_prefix(dir).unwrap().to_owned());
                }
            }
        }
        out.sort();
        out
    };
    assert_eq!(names(&panel), names(&bridge().join("panel")));
    // An older one makes room.
    std::fs::write(panel.join("app.js"), "old").unwrap();
    std::fs::write(panel.join("gone.js"), "old").unwrap();
    assert_eq!(installed(&extensions), Some(false));
    install(&extensions).unwrap();
    assert_eq!(installed(&extensions), Some(true));
    assert!(!panel.join("gone.js").exists());
    assert_eq!(std::fs::read_dir(&extensions).unwrap().count(), 1);
}
