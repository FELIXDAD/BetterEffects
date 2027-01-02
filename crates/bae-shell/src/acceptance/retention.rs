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

/// Use the actual folder link, so a solo open cannot be mistaken for an invitation.
fn join(h: &mut Ui, file: &std::path::Path) -> Document {
    let gui = h.state_mut();
    gui.doc.save_as(file).unwrap();
    gui.doc
        .share(ClientId::new("desk").unwrap(), Arc::new(|| {}))
        .unwrap();
    assert!(!gui.doc.retention_status().ask);
    let mut other = Document::new(None);
    other.open(file).unwrap();
    other
        .share(ClientId::new("laptop").unwrap(), Arc::new(|| {}))
        .unwrap();
    other
        .sharing_mut()
        .unwrap()
        .connection_mut()
        .unwrap()
        .set_presence(bae_sync::PresenceState {
            name: "Sam".to_owned(),
            ..Default::default()
        });
    sync_until(h, &mut other, dialog_open);
    other
}

fn sync_until(h: &mut Ui, other: &mut Document, done: impl Fn(&Ui) -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !done(h) {
        assert!(std::time::Instant::now() < deadline, "sync timed out");
        other.pump_sync();
        let gui = h.state_mut();
        if gui.doc.pump_sync().is_some_and(|sync| sync.team_changed) {
            crate::collab::publish_retention(&gui.doc, gui.app.resources(), false);
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    settle(h);
}

#[test]
fn history_retention_first_connection_offers_one_day_and_escape_keeps_all() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = gui();
    let mut peer = join(&mut h, &dir.path().join("Together.bae"));
    assert!(find_text(&h, "1 Day").is_some());
    key(&mut h, Modifiers::NONE, Key::Escape);
    let gui = h.state();
    assert_eq!(
        gui.doc.versions().lock().history.retention(),
        Some(HistoryRetention::All)
    );
    assert!(!gui.doc.retention_status().ask);
    crate::collab::publish_retention(&gui.doc, gui.app.resources(), false);
    assert!(!dialog_open(&h));
    assert!(gui.dialogs.errors.is_empty());
    peer.stop_sharing();
    h.state_mut().doc.stop_sharing();
}

#[test]
fn history_retention_peer_choice_closes_only_the_invitation() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = gui();
    let mut peer = join(&mut h, &dir.path().join("Together.bae"));
    peer.set_retention(HistoryRetention::Hour).unwrap();
    sync_until(&mut h, &mut peer, |h| {
        h.state().doc.retention_status().current == Some(HistoryRetention::Hour)
    });
    assert!(!dialog_open(&h));
    assert_eq!(
        h.state().status.notice,
        "The other editor chose: Keep for 1 hour"
    );

    open_menu(&mut h);
    choose(&mut h, "7 Days");
    peer.set_retention(HistoryRetention::All).unwrap();
    sync_until(&mut h, &mut peer, |h| {
        h.state().doc.retention_status().current == Some(HistoryRetention::All)
    });
    assert!(dialog_open(&h));
    assert!(find_text(&h, "All").is_some());
    choose(&mut h, "1 Day");
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(
        h.state().doc.retention_status().current,
        Some(HistoryRetention::Day)
    );
    assert!(h.state().dialogs.errors.is_empty());
    peer.stop_sharing();
    h.state_mut().doc.stop_sharing();
}

#[test]
fn history_retention_choice_arrives_between_the_last_frame_and_ok() {
    for selected in [HistoryRetention::Day, HistoryRetention::All] {
        let dir = tempfile::tempdir().unwrap();
        let mut h = gui();
        let mut peer = join(&mut h, &dir.path().join("Together.bae"));
        // The document has the peer's choice but the picker still shows its initial day.
        h.state_mut().doc.set_retention(selected).unwrap();
        let before = h.state().doc.versions().lock().history.version();
        key(&mut h, Modifiers::NONE, Key::Enter);
        assert_eq!(h.state().doc.versions().lock().history.version(), before);
        if selected == HistoryRetention::Day {
            assert!(!dialog_open(&h));
            assert!(h.state().dialogs.errors.is_empty());
        } else {
            assert_eq!(
                h.state().dialogs.errors,
                ["History setting changed: Keep All"]
            );
            assert!(dialog_open(&h));
            assert!(find_text(&h, "All").is_some());
        }
        peer.stop_sharing();
        h.state_mut().doc.stop_sharing();
    }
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
        Some(HistoryRetention::Hour)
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
        Some(HistoryRetention::Day)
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

fn waiting_for_sam() -> Ui {
    let mut h = gui();
    // An empty document has no unacknowledged edits, even without a receipt.
    new_comp(&mut h);
    h.state_mut()
        .doc
        .set_retention(HistoryRetention::Day)
        .unwrap();
    blocker(&h.state().doc, "workstation", "Sam");
    assert_eq!(h.state().doc.retention_status().blockers.len(), 1);
    open_menu(&mut h);
    assert!(find_text(&h, "Waiting for Sam to sync").is_some());
    h
}

#[test]
fn history_retention_waiting_names_start_at_the_label_and_fit_before_the_button() {
    let mut h = waiting_for_sam();
    key(&mut h, Modifiers::NONE, Key::Escape);
    let long = "Alexandra".repeat(12);
    blocker(&h.state().doc, "laptop", &long);
    open_menu(&mut h);
    let short = find_text(&h, "Waiting for Sam to sync").unwrap();
    let long = find_text(&h, &format!("Waiting for {long} to sync")).unwrap();
    let labels = find_texts(&h, |t| t == LABEL);
    assert!(
        labels
            .iter()
            .any(|label| (label.left() - short.left()).abs() < 1.0)
    );
    assert!((short.left() - long.left()).abs() < 1.0);
    let buttons = find_texts(&h, |t| t == "Stop Waiting");
    assert_eq!(buttons.len(), 2);
    assert!(buttons.iter().all(|button| long.right() < button.left()));
}

#[test]
fn history_retention_needs_confirmation_and_checks_for_a_late_sync() {
    let mut h = waiting_for_sam();
    let stop = "Stop Waiting";
    h.get_by_role_and_label(Role::Button, stop).click();
    settle(&mut h);
    assert!(!find_texts(&h, |t| t.contains("upgrade before rejoining")).is_empty());
    key(&mut h, Modifiers::NONE, Key::Escape);
    assert!(dialog_open(&h));
    assert_eq!(h.state().doc.retention_status().blockers.len(), 1);
    approve(&mut h);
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
    assert_eq!(
        h.state().dialogs.errors,
        [crate::collab::RETENTION_UNAVAILABLE]
    );
}

fn approve(h: &mut Ui) {
    let stop = "Stop Waiting";
    h.get_by_role_and_label(Role::Button, stop).click();
    settle(h);
    // The alert paints above the identically named row button. Its button
    // order varies by platform, so the leftmost label can belong to the row.
    let button = find_texts(h, |t| t == stop).pop().unwrap();
    click_at(h, button.center());
    assert!(find_text(h, "Undo").is_some());
}

#[test]
fn history_retention_waits_for_the_outer_ok() {
    let mut h = waiting_for_sam();
    approve(&mut h);
    let undo = find_text(&h, "Undo").unwrap();
    click_at(&mut h, undo.center());
    assert!(find_text(&h, "Waiting for Sam to sync").is_some());
    assert!(find_text(&h, "Undo").is_none());
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(h.state().doc.retention_status().blockers.len(), 1);
    open_menu(&mut h);
    approve(&mut h);
    assert_eq!(h.state().doc.retention_status().blockers.len(), 1);
    key(&mut h, Modifiers::NONE, Key::Escape);
    assert_eq!(h.state().doc.retention_status().blockers.len(), 1);
    open_menu(&mut h);
    approve(&mut h);
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert!(
        h.state()
            .doc
            .versions()
            .lock()
            .history
            .released("workstation")
    );
    assert!(h.state().dialogs.errors.is_empty());
}
