//! Fonts that plug-ins bring: used as if they were installed, from one moment to the next. (A file
//! of its own: which fonts there are is of the whole process.)

use std::fs;
use std::path::{Path, PathBuf};

use bae_model::TextDocument;
use bae_text::{FontMatch, FontSystem, layout_text};

fn found(fonts: &mut FontSystem, name: &str) -> bool {
    matches!(fonts.resolve(name), FontMatch::Found(_))
}

/// What the program does when a plug-in came or went.
fn use_these(files: Vec<PathBuf>) {
    let (done, wait) = std::sync::mpsc::channel();
    assert!(bae_text::set_plugged_fonts(files));
    bae_text::reload_system_fonts(move || done.send(()).unwrap());
    wait.recv().unwrap();
}

#[test]
fn fonts_of_a_plug_in_come_and_go_while_they_are_used() {
    let ours = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/market/signal-dots");
    let root = std::env::temp_dir().join(format!("bae-plugged-{}", std::process::id()));
    let there = root.join("signal-dots/1.0.0");
    fs::create_dir_all(&there).unwrap();
    let file = |style: &str| there.join(format!("SignalDots-{style}.ttf"));
    for style in ["Regular", "Bold"] {
        let name = format!("fonts/SignalDots-{style}.ttf");
        fs::copy(ours.join(name), file(style)).unwrap();
    }

    // There when BAE starts: nothing is looked at twice.
    assert!(!bae_text::set_plugged_fonts(vec![file("Regular")]));
    bae_text::read_font_names();
    let mut fonts = FontSystem::new();
    assert!(found(&mut fonts, "SignalDots-Regular") && found(&mut fonts, "Signal Dots"));
    assert!(!found(&mut fonts, "SignalDots-Bold"));

    // More of them, for a font system that is there already.
    let both = vec![file("Regular"), file("Bold")];
    use_these(both.clone());
    assert!(found(&mut fonts, "SignalDots-Bold"));
    assert!(!bae_text::set_plugged_fonts(both), "they are the same");
    let layout = layout_text(
        &mut fonts,
        &TextDocument::new("08:45", "SignalDots-Bold", 50.0),
    );
    assert!(!layout.lines.is_empty());

    // The files go while they are in use. (Windows does not move their folder, but them:
    // `bae_market` does it so.)
    let gone = root.join(".going");
    fs::create_dir(&gone).unwrap();
    for style in ["Regular", "Bold"] {
        fs::rename(file(style), gone.join(style)).unwrap();
    }
    use_these(Vec::new());
    assert!(!found(&mut fonts, "SignalDots-Regular") && !found(&mut fonts, "SignalDots-Bold"));
    fs::remove_dir_all(&root).unwrap();
}
