//! Guessing a file's alpha (Interpret Unlabeled Alpha As: Guess, and the
//! Guess button of the two Interpret Footage dialogs) reads its pixels. The
//! window has no media library among its resources: these used to give up,
//! so every file came in straight and the buttons did nothing.
use super::*;
use egui_kittest::kittest::{NodeT as _, Queryable as _};

/// An 8×1 RGBA TIFF without `ExtraSamples` (its alpha is unlabeled) whose
/// colour is never brighter than its alpha: premultiplied, by its pixels.
fn premultiplied_tiff(path: &std::path::Path) {
    let (w, pixels) = (8_u32, [[100_u8, 0, 0, 128]; 8].concat());
    let entries: [(u16, u16, u32); 9] = [
        (256, 4, w),
        (257, 4, 1),
        (258, 3, 8),
        (259, 3, 1),
        (262, 3, 2),
        (273, 4, 8 + 2 + 9 * 12 + 4),
        (277, 3, 4),
        (278, 4, 1),
        (279, 4, pixels.len() as u32),
    ];
    let mut out = b"II*\0".to_vec();
    out.extend(8_u32.to_le_bytes());
    out.extend(9_u16.to_le_bytes());
    for (tag, kind, value) in entries {
        out.extend(tag.to_le_bytes());
        out.extend(kind.to_le_bytes());
        out.extend(1_u32.to_le_bytes());
        out.extend(value.to_le_bytes());
    }
    out.extend(0_u32.to_le_bytes());
    out.extend(pixels);
    std::fs::write(path, out).unwrap();
}

/// A window with Interpret Unlabeled Alpha As set to `pref` that has just
/// imported the premultiplied TIFF.
fn imported(pref: &str, dir: &std::path::Path) -> Ui {
    let path = dir.join("matte.tif");
    premultiplied_tiff(&path);
    let mut h = gui();
    choose_file(&mut h, path, pref, true);
    h
}

fn choose_file(h: &mut Ui, path: PathBuf, pref: &str, sequences: bool) {
    let mut prefs = (*h.state().prefs.current()).clone();
    prefs.set("import.interpret_unlabeled_alpha_as", pref);
    h.state().prefs.set(prefs).unwrap();
    h.state_mut()
        .app
        .insert_resource(SharedFilePicker::new(ImportPicker {
            first: path,
            sequences,
            alphabetical: false,
            photoshop_kind: Default::default(),
        }));
    choose(h);
}

fn choose(h: &mut Ui) {
    h.state_mut().workspace.focus_panel("project");
    h.state_mut()
        .dispatch(Invocation::new("motion.file.import_file"));
    settle(h);
}

/// The imported item and its alpha interpretation.
fn item_alpha(h: &Ui) -> Option<(PrimPath, String)> {
    let stage = h.state().stage();
    let item = stage
        .children(&PrimPath::new(bae_motion::query::ASSETS_FOLDER).unwrap())
        .into_iter()
        .find(|p| {
            stage
                .prim(p)
                .is_some_and(|v| v.is_a(&bae_model::PrimType::ASSET))
        })?;
    let alpha = stage
        .prim(&item)?
        .value("alpha_mode")
        .and_then(|v| v.as_str().map(str::to_owned))?;
    Some((item, alpha))
}

// AE 26.2.1, measurement 58b: Ask User, Straight, Invert off and
// Escape before creating the first asset. The preference is not an answer.
fn cancel_alpha(h: &mut Ui) {
    let count = |h: &Ui| {
        h.state()
            .stage()
            .prims_of(&bae_model::PrimType::ASSET)
            .len()
    };
    assert_eq!(count(h), 0);
    for (name, on) in [
        ("Straight - Unmatted", true),
        ("Ignore", false),
        ("Premultiplied - Matted With Color:", false),
        ("Invert Alpha", false),
    ] {
        assert_eq!(
            h.get_by_label(bae_ui::tr(name)).accesskit_node().toggled(),
            Some(on.into()),
            "{name}"
        );
    }
    h.get_by_label(bae_ui::tr("Guess"));
    key(h, Modifiers::NONE, Key::Escape);
    assert!(
        h.query_by_label(bae_ui::tr("Straight - Unmatted"))
            .is_none()
    );
    assert_eq!(count(h), 0);
    assert_eq!(
        h.state()
            .prefs
            .current()
            .str("import.interpret_unlabeled_alpha_as"),
        "ask_user"
    );
}

#[test]
fn unlabeled_alpha_escape_keeps_the_ask_preference_and_no_assets() {
    let dir = tempfile::tempdir().unwrap();
    cancel_alpha(&mut imported("ask_user", dir.path()));
}

#[test]
#[ignore = "requires only the AlphaMain example in BAE_AEX_PLUGIN_PATH and BAE_AEX_RUNNER"]
fn aeio_untagged_argb_asks_in_the_window_but_not_for_the_script() {
    assert_eq!(std::env::var(bae_aex::ONLY_PLUGIN_PATH_ENV).unwrap(), "1");
    assert!(std::env::var_os(bae_aex::PLUGIN_PATH_ENV).is_some());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("unlabeled.b3n");
    let mut bytes = *b"BAE3............";
    bytes[4..].copy_from_slice(&[255, 0, 0, 128, 0, 255, 0, 64, 0, 0, 255, 192]);
    std::fs::write(&path, bytes).unwrap();

    let mut gui = Gui::new();
    gui.app
        .insert_resource(bae_platform::AppDirs::resolve().unwrap());
    bae_aex::load_installed(&mut gui.app, bae_aex::Reading::InBackground);
    // The scan waits for the shell to announce a window before starting general plug-ins.
    bae_aex::stay::tell(0, true, None, 1, || 0);
    let formats = bae_media::MediaFormats::builtin();
    let began = std::time::Instant::now();
    while !formats
        .iter()
        .any(|f| f.extensions().iter().any(|e| e.eq_ignore_ascii_case("b3n")))
    {
        assert!(
            began.elapsed() < std::time::Duration::from_secs(30),
            "AlphaMain not registered"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let mut h = gui_with(gui);
    let scripted = bae_ui_motion::import::read_footage(&path, false).unwrap();
    assert_eq!(scripted["attrs"]["alpha_mode"]["value"], "straight");
    choose_file(&mut h, path, "ask_user", false);
    cancel_alpha(&mut h);
    choose(&mut h);
    h.get_by_label(bae_ui::tr("OK")).click();
    settle(&mut h);
    let (item, alpha) = item_alpha(&h).expect("one asset after OK");
    assert_eq!(alpha, "straight");
    assert_ne!(
        h.state()
            .stage()
            .prim(&item)
            .unwrap()
            .value("invert_alpha")
            .and_then(bae_model::Value::as_bool),
        Some(true)
    );
    assert_eq!(
        h.state()
            .stage()
            .prims_of(&bae_model::PrimType::ASSET)
            .len(),
        1
    );
}

/// Guess, then frames until the worker thread answered, then OK.
fn guess_and_ok(h: &mut Ui) {
    h.get_by_label(bae_ui::tr("Guess")).click();
    for _ in 0..100 {
        frame(h);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    h.get_by_label(bae_ui::tr("OK")).click();
    settle(h);
}

#[test]
fn interpret_unlabeled_alpha_as_guess_reads_the_pixels() {
    let dir = tempfile::tempdir().unwrap();
    let h = imported("guess", dir.path());
    assert_eq!(
        item_alpha(&h).map(|a| a.1).as_deref(),
        Some("premultiplied")
    );
}

/// Ask User: the dialog's Guess picks what the pixels say (it starts at
/// Straight).
#[test]
fn the_unlabeled_alpha_dialogs_guess_reads_the_pixels() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = imported("ask_user", dir.path());
    assert!(item_alpha(&h).is_none(), "the dialog asks first");
    guess_and_ok(&mut h);
    assert_eq!(
        item_alpha(&h).map(|a| a.1).as_deref(),
        Some("premultiplied")
    );
}

/// File ▸ Interpret Footage ▸ Main: Guess picks what the pixels say for an
/// item interpreted as straight.
#[test]
fn interpret_footages_guess_reads_the_pixels() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = imported("straight_unmatted", dir.path());
    let (item, alpha) = item_alpha(&h).expect("imported");
    assert_eq!(alpha, "straight");
    h.state().session().lock().selected_items = vec![item];
    h.state_mut()
        .dispatch(Invocation::new("motion.file.interpret_footage_main"));
    settle(&mut h);
    guess_and_ok(&mut h);
    assert_eq!(
        item_alpha(&h).map(|a| a.1).as_deref(),
        Some("premultiplied")
    );
}
