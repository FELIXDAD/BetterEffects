//! Drive the workbench's history controls. Network eligibility is decided by Document.
use super::*;
use bae_sync::{ClientId, HistoryRetention};
use egui::accesskit::Role;
use egui_kittest::kittest::Queryable as _;

const MENU: &str = "shell.file.collaborate.retention";
const LABEL: &str = "Keep Edit History";

fn show_settings(h: &mut Ui) {
    h.state_mut().dispatch(Invocation::new(
        bae_ui_motion::actions::ids::PROJECT_SETTINGS,
    ));
    settle(h);
}

fn choose(h: &mut Ui, choice: &str) {
    h.get_by_role_and_label(Role::ComboBox, LABEL).click();
    settle(h);
    for text in ["All", "7 Days", "1 Day", "1 Hour"] {
        assert!(find_text(h, text).is_some(), "{text}");
    }
    h.get_by_role_and_label(Role::Button, choice).click();
    settle(h);
}

fn open_menu(h: &mut Ui) {
    assert!(h.state_mut().menu(MENU));
    pump(h);
    settle(h);
    assert!(dialog_open(h));
}

fn blocker(doc: &Document, id: &str, name: &str) {
    doc.versions()
        .lock()
        .history
        .note_reader(doc.author(), &ClientId::new(id).unwrap(), name)
        .unwrap();
}

#[test]
fn history_retention_menu() {
    let mut h = gui();
    assert!(!dialog_open(&h));
    assert_eq!(h.state().doc.versions().lock().history.retention(), None);
    open_menu(&mut h);
    choose(&mut h, "7 Days");
    key(&mut h, Modifiers::NONE, Key::Escape);
    assert_eq!(h.state().doc.versions().lock().history.retention(), None);
    open_menu(&mut h);
    choose(&mut h, "1 Hour");
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(
        h.state().doc.retention_status().current,
        HistoryRetention::Hour
    );
    show_settings(&mut h);
    assert!(find_text(&h, "1 Hour").is_some());
}

#[test]
fn history_retention_in_settings() {
    let mut h = gui();
    let before = h.state().stage().revision();
    show_settings(&mut h);
    assert!(find_text(&h, LABEL).is_some());
    choose(&mut h, "1 Day");
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(
        h.state().doc.retention_status().current,
        HistoryRetention::Day
    );
    assert_eq!(h.state().stage().revision(), before);
    open_menu(&mut h);
    assert!(find_text(&h, "1 Day").is_some());
    choose(&mut h, "All");
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(
        h.state().doc.versions().lock().history.retention(),
        Some(HistoryRetention::All)
    );
}

#[test]
fn history_retention_needs_confirmation_and_checks_for_a_late_sync() {
    let mut h = gui();
    h.state_mut()
        .doc
        .set_retention(HistoryRetention::Day)
        .unwrap();
    blocker(&h.state().doc, "workstation", "Sam");
    open_menu(&mut h);
    assert!(find_text(&h, "Waiting for Sam to sync").is_some());
    let stop = "Stop Waiting";
    h.get_by_role_and_label(Role::Button, stop).click();
    settle(&mut h);
    key(&mut h, Modifiers::NONE, Key::Escape);
    assert!(dialog_open(&h));
    assert_eq!(h.state().doc.retention_status().blockers.len(), 1);
    h.get_by_role_and_label(Role::Button, stop).click();
    settle(&mut h);
    let button = find_texts(&h, |t| t == stop)
        .into_iter()
        .min_by(|a, b| a.center().x.total_cmp(&b.center().x))
        .unwrap();
    click_at(&mut h, button.center());
    assert!(find_text(&h, "Undo").is_some());
    // A reply arrived between the click and OK. The project still knows this reader.
    let doc = &h.state().doc;
    let here = bae_sync::ProjectVersion::current(doc.stage());
    doc.versions()
        .lock()
        .history
        .confirm_read(
            doc.author(),
            &ClientId::new("workstation").unwrap(),
            "Sam",
            &here,
        )
        .unwrap();
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(h.state().dialogs.errors, [crate::collab::RETENTION_CHANGED]);
}

#[test]
fn history_pictures() {
    crate::i18n::init_from_env();
    let mut h = gui_sized(Gui::new(), egui::vec2(1110.0, 715.0));
    let language = std::env::var("BAE_LANG").unwrap();
    let capture = |h: &mut Ui, what: &str| {
        settle(h);
        h.run_steps(12);
        let img = h.render().expect("offscreen renderer");
        let out = std::env::var("RUNNER_TEMP").unwrap();
        let file = std::fs::File::create(format!("{out}/shots/{language}-{what}.png")).unwrap();
        let mut png = png::Encoder::new(file, img.width(), img.height());
        png.set_color(png::ColorType::Rgba);
        png.set_depth(png::BitDepth::Eight);
        png.write_header()
            .unwrap()
            .write_image_data(img.as_raw())
            .unwrap();
    };

    let label = bae_ui::tr(LABEL);
    let stop = bae_ui::tr("Stop Waiting");
    h.state_mut()
        .doc
        .set_retention(HistoryRetention::Day)
        .unwrap();
    show_settings(&mut h);
    capture(&mut h, "settings");
    key(&mut h, Modifiers::NONE, Key::Escape);
    blocker(&h.state().doc, "desk-1", "Sam");
    blocker(&h.state().doc, "desk-2", "Alex");
    open_menu(&mut h);
    capture(&mut h, "collaboration");
    h.get_by_role_and_label(Role::ComboBox, label).click();
    capture(&mut h, "choices");
    key(&mut h, Modifiers::NONE, Key::Escape);
    if dialog_open(&h) {
        h.query_all_by_role_and_label(Role::Button, stop)
            .next()
            .unwrap()
            .click();
        capture(&mut h, "confirm");
    }
    let mut h = gui_sized(Gui::new(), egui::vec2(1110.0, 715.0));
    let state = bae_ui_motion::dialogs::retention::Status {
        generation: h.state().doc.generation(),
        ask: true,
        writable: true,
        ..Default::default()
    };
    h.state()
        .app
        .resource::<bae_ui_motion::SharedDialogs>()
        .unwrap()
        .publish_retention(state, false);
    capture(&mut h, "first");
}
