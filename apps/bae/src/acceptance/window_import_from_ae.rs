//! File ▸ Import from After Effects…: its workspaces and script panels come over, and go
//! again with Put Back.

use egui_kittest::kittest::Queryable as _;

use super::*;
use crate::ae_import::workspaces::tests::file;

const OPEN: &str = "app.import_from_ae";
const TITLE: &str = "Import from After Effects";

fn open(h: &mut Ui) {
    h.state_mut().dispatch(Invocation::new(OPEN));
    settle(h);
}

fn button(h: &mut Ui, text: &str) {
    let at = h.get_by_label(bae_ui::tr(text)).rect().center();
    click_at(h, at);
    settle(h);
}

fn shows(h: &Ui, text: &str) -> bool {
    !find_texts(h, |t| t.contains(text)).is_empty()
}

/// The settings of an AE as it writes them, with the workspace `used` in use.
fn settings(root: &Path, used: &str, workspaces: &[&str]) -> PathBuf {
    let folder = root.join("AE settings/26.2");
    let made = folder.join("修改后的工作区");
    std::fs::create_dir_all(&made).unwrap();
    let main = format!(
        "# Text File Version 1.1\r[\"Workspace Preference Section 4\"]\r\t\"Current Workspace3\" = {}\r",
        used.bytes().map(|b| format!("{b:02X}")).collect::<String>()
    );
    std::fs::write(folder.join("Adobe After Effects 26.2 设置.txt"), main).unwrap();
    for (n, name) in workspaces.iter().enumerate() {
        std::fs::write(made.join(format!("UserWorkspace_{n}.xml")), file(name)).unwrap();
    }
    folder
}

#[test]
fn workspaces_of_ae_are_imported_and_put_back() {
    let root = tempfile::tempdir().unwrap();
    let mut gui = Gui::new();
    let dirs = bae_platform::AppDirs::under_root(root.path().join("bae"));
    gui.app.insert_resource(dirs);
    let mut h = gui_with(gui);
    let before = h.state().workspace.active_workspace_title().to_owned();
    let count = |h: &Ui| h.state().workspace.workspace_titles().len();
    let workspaces = count(&h);

    // Nothing of AE's is on this computer: it says what to copy, and there is nothing to import.
    open(&mut h);
    assert!(find_text(&h, bae_ui::tr(TITLE)).is_some());
    assert!(shows(&h, "Adobe"));
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert!(h.state_mut().workspace.ae_import().is_some());
    button(&mut h, "Choose Folder...");
    let asked = h.state_mut().workspace.take_settings_requests();
    assert_eq!(asked, [crate::ae_import::CHOOSE_FOLDER]);
    // A folder with something else in it.
    h.state_mut().workspace.add_ae_folder(root.path());
    settle(&mut h);
    assert!(h.state().workspace.current_alert().is_some());
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert!(h.state().workspace.current_alert().is_none());

    let folder = settings(root.path(), "剪辑台", &["调色", "剪辑台"]);
    h.state_mut().workspace.add_ae_folder(&folder);
    h.state_mut().workspace.ae_import().unwrap().wait();
    settle(&mut h);
    for text in [
        "After Effects 2026 (26.2)",
        "剪辑台",
        "调色",
        "com.example.none",
    ] {
        assert!(shows(&h, text), "{text}");
    }
    // Only the one in use.
    button(&mut h, "调色");
    button(&mut h, "Import");
    assert_eq!(h.state().workspace.active_workspace_title(), "剪辑台");
    assert_eq!(count(&h), workspaces + 1);
    let panels = h.state().workspace.open_panels();
    let panels: Vec<_> = panels.iter().map(|p| p.kind()).collect();
    for panel in ["project", "composition", "timeline", "character", "preview"] {
        assert!(panels.contains(&panel), "{panel}: {panels:?}");
    }
    // It says what was left out.
    assert!(find_text(&h, bae_ui::tr("Not Imported")).is_some());
    assert!(shows(&h, "com.example.none"));
    assert!(h.query_by_label(bae_ui::tr("Put Back")).is_some());
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert!(h.state_mut().workspace.ae_import().is_none());

    // Later: the window still can put it back.
    open(&mut h);
    button(&mut h, "Put Back");
    assert_eq!(h.state().workspace.active_workspace_title(), before);
    assert_eq!(count(&h), workspaces);
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert!(h.query_by_label(bae_ui::tr("Put Back")).is_none());
    // Nothing of AE's was touched.
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 2);
}

/// Two imports are put back one after the other, the last first.
#[test]
fn imports_are_put_back_one_by_one() {
    let root = tempfile::tempdir().unwrap();
    let mut gui = Gui::new();
    let dirs = bae_platform::AppDirs::under_root(root.path().join("bae"));
    gui.app.insert_resource(dirs);
    let mut h = gui_with(gui);
    let folder = settings(root.path(), "One", &["One"]);
    let titles = |h: &Ui| h.state().workspace.workspace_titles();
    let first = titles(&h);
    for _ in 0..2 {
        open(&mut h);
        h.state_mut().workspace.add_ae_folder(&folder);
        h.state_mut().workspace.ae_import().unwrap().wait();
        settle(&mut h);
        button(&mut h, "Import");
        key(&mut h, Modifiers::NONE, Key::Escape);
    }
    let both = titles(&h);
    assert_eq!(both.len(), first.len() + 2);
    assert!(both.contains(&"One".to_owned()));
    assert!(
        both.contains(&"One (After Effects 2026 (26.2))".to_owned()),
        "{both:?}"
    );
    open(&mut h);
    button(&mut h, "Put Back");
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(h.state().workspace.active_workspace_title(), "One");
    button(&mut h, "Put Back");
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(titles(&h), first);
}

/// Workspaces that were changed since they were imported do not go without a word.
#[test]
fn put_back_asks_before_changed_workspaces_go() {
    let root = tempfile::tempdir().unwrap();
    let mut gui = Gui::new();
    let dirs = bae_platform::AppDirs::under_root(root.path().join("bae"));
    gui.app.insert_resource(dirs);
    let mut h = gui_with(gui);
    let folder = settings(root.path(), "One", &["One"]);
    let titles = |h: &Ui| h.state().workspace.workspace_titles();
    let first = titles(&h);
    open(&mut h);
    h.state_mut().workspace.add_ae_folder(&folder);
    h.state_mut().workspace.ae_import().unwrap().wait();
    settle(&mut h);
    button(&mut h, "Import");
    let workbench = h.state_mut().workspace.workbench();
    let id = workbench.active_workspace().to_owned();
    assert!(!workbench.is_workspace_changed(&id));
    workbench.take_out_panel(&bae_ui::PanelId::new("info"));
    assert!(workbench.is_workspace_changed(&id));

    button(&mut h, "Put Back");
    let asked = h.state().workspace.current_alert().unwrap();
    assert!(asked.message.contains("One"), "{}", asked.message);
    key(&mut h, Modifiers::NONE, Key::Escape);
    settle(&mut h);
    assert!(h.state().workspace.current_alert().is_none());
    assert_eq!(titles(&h).len(), first.len() + 1);

    button(&mut h, "Put Back");
    key(&mut h, Modifiers::NONE, Key::Enter);
    settle(&mut h);
    assert_eq!(titles(&h), first);
    let said = &h.state().workspace.current_alert().unwrap().message;
    assert_eq!(said, bae_ui::tr("BAE is as it was before the import."));
}

#[test]
fn home_offers_the_import_until_it_is_told_not_to() {
    let mut gui = Gui::new();
    gui.workspace.start_without_project();
    gui.workspace.offer_ae("After Effects 2026 (26.2)");
    let mut h = gui_with(gui);
    settle(&mut h);
    assert!(shows(&h, "After Effects 2026 (26.2)"));
    button(&mut h, "Do Not Offer This Again");
    assert!(!shows(&h, "After Effects 2026 (26.2)"));
    // Home is still there.
    assert!(find_text(&h, bae_ui::tr("Welcome to BAE")).is_some());

    let mut gui = Gui::new();
    gui.workspace.start_without_project();
    gui.workspace.offer_ae("After Effects 2026 (26.2)");
    let mut h = gui_with(gui);
    settle(&mut h);
    button(&mut h, "Import from After Effects...");
    assert!(find_text(&h, bae_ui::tr(TITLE)).is_some());
    assert!(find_text(&h, bae_ui::tr("Welcome to BAE")).is_none());
}
