//! A persistent script engine and process-wide font scans, isolated from other tests.
use std::path::Path;

use bae_model::{AuthorId, Stage, Time};
use bae_script::ScriptEnv;

#[test]
fn the_same_font_name_follows_updates_and_removal() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../plugins/market/signal-dots/fonts/SignalDots-Bold.ttf");
    let root = tempfile::tempdir().unwrap();
    let env = ScriptEnv {
        commands: &|_| None,
        effects: &|_| None,
        active_comp: None,
        selected_layers: Vec::new(),
        time: Time::ZERO,
        time_limit: None,
        view: None,
    };
    let mut stage = Stage::new();
    let author = AuthorId::new("user:test").unwrap();
    let mut location = || {
        let js = "var f = app.fonts.getFontsByPostScriptName('SignalDots-Bold'); f.length ? f[0].location : ''";
        let (report, _) = bae_script::run(&mut stage, &author, &env, "font.jsx", js).unwrap();
        assert_eq!(report.error, None);
        report.result.as_str().unwrap().to_owned()
    };
    bae_text::read_font_names();
    assert_eq!(location(), "");
    for version in ["1.0.0", "1.1.0", "1.0.0", ""] {
        let mut files = Vec::new();
        if !version.is_empty() {
            let file = root.path().join(version).join("SignalDots-Bold.ttf");
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            if !file.exists() {
                std::fs::copy(&source, &file).unwrap();
            }
            files.push(file);
        }
        let (send, wait) = std::sync::mpsc::channel();
        assert!(bae_text::set_plugged_fonts(files));
        bae_text::reload_system_fonts(move || send.send(()).unwrap());
        wait.recv().unwrap();
        let path = location();
        if version.is_empty() {
            assert_eq!(path, "");
        } else {
            assert!(
                Path::new(&path).ends_with(Path::new(version).join("SignalDots-Bold.ttf")),
                "{path}"
            );
        }
    }
}
