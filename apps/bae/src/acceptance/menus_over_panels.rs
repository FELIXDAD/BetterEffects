//! A menu that lies over another panel than the one it was opened in: the menu of a layer reaches
//! up from the Timeline over the Project panel. What is chosen there is for the layers all the
//! same; the press does not bring the panel under the menu to the front, where the commands of
//! layers do nothing.

use super::*;
use bae_ui::i18n::tr;
use egui_kittest::kittest::Queryable as _;

const GUIDE: &str = "menu.layer.guide_layer";

/// Runs the test `name` in a process of each language; true in those.
fn in_both_languages(name: &str) -> bool {
    let name = format!("acceptance::menus_over_panels::{name}");
    if in_child(&name, &[("BAE_LANG", "en")]) {
        crate::i18n::init_from_env();
        return true;
    }
    in_child(&name, &[("BAE_LANG", "zh")]);
    false
}

/// Three layers, the first two selected by clicks; where the rows are.
fn two_of_three_layers() -> (Ui, Vec<Pos2>) {
    let mut h = gui();
    comp_with(&mut h, &["motion.layer.new.null"; 3]);
    let names = h.state().layer_names();
    let row = |name: &String| {
        // (The Project panel, above, lists them too.)
        let all = find_texts(&h, |t| t == name.as_str()).into_iter();
        all.filter(|r| r.left() < 500.0)
            .max_by(|a, b| a.top().total_cmp(&b.top()))
            .unwrap_or_else(|| panic!("no row of {name}"))
            .center()
    };
    let rows: Vec<Pos2> = names.iter().map(row).collect();
    click_at(&mut h, rows[0]);
    click_at_mods(&mut h, rows[1], Modifiers::COMMAND);
    assert_eq!(h.state().selected_layers(), h.state().layers()[..2]);
    (h, rows)
}

fn right_click(h: &mut Ui, at: Pos2) {
    pause(h);
    send(h, Event::PointerMoved(at));
    for pressed in [true, false] {
        let button = PointerButton::Secondary;
        let modifiers = Modifiers::NONE;
        send(
            h,
            Event::PointerButton {
                pos: at,
                button,
                pressed,
                modifiers,
            },
        );
    }
    settle(h);
}

/// Where the open menu has the line `title`.
fn line(h: &Ui, title: &str) -> Pos2 {
    find_text(h, tr(title))
        .unwrap_or_else(|| panic!("no {title} in {:?}", painted_texts(h)))
        .center()
}

/// Which layers have the switch `attr` on.
fn on(h: &Ui, attr: &str) -> Vec<bool> {
    let stage = h.state().stage();
    let is_on = |l: &PrimPath| {
        let v = stage.prim(l)?;
        bae_motion::query::static_value(&v, attr)?.as_bool()
    };
    let layers = h.state().layers();
    layers.iter().map(|l| is_on(l) == Some(true)).collect()
}

fn front(h: &Ui) -> String {
    h.state().workspace.focused_kind().unwrap_or_default()
}

fn bring(h: &mut Ui, panel: &str) {
    h.state_mut().workspace.focus_panel(panel);
    settle(h);
    assert_eq!(front(h), panel);
}

fn said(h: &Ui) -> &str {
    &h.state().status.notice
}

#[test]
fn the_menu_of_a_layer_is_the_timelines_over_the_project_panel_too() {
    if !in_both_languages("the_menu_of_a_layer_is_the_timelines_over_the_project_panel_too") {
        return;
    }
    let (mut h, rows) = two_of_three_layers();
    // Where the menu has the line is the Project panel without it.
    right_click(&mut h, rows[0]);
    let at = line(&h, "Guide Layer");
    key(&mut h, Modifiers::NONE, Key::Escape);
    click_at(&mut h, at);
    assert_eq!(front(&h), "project", "{at:?}");

    for (n, attr, title) in [
        (0, "guide", "Guide Layer"),
        (1, "guide", "Guide Layer"),
        (0, "three_d", "3D Layer"),
    ] {
        right_click(&mut h, rows[0]);
        assert_eq!(front(&h), "timeline");
        let at = line(&h, title);
        click_at(&mut h, at);
        assert_eq!(said(&h), "", "{title}");
        assert_eq!(on(&h, attr), [n == 0, n == 0, false], "{title}");
        assert_eq!(front(&h), "timeline", "{title}");
    }
    // A submenu, and one step for both layers each time.
    right_click(&mut h, rows[1]);
    let switches = line(&h, "Switches");
    click_at(&mut h, switches);
    let shy = line(&h, "Shy");
    click_at(&mut h, shy);
    assert_eq!((said(&h), on(&h, "shy")), ("", vec![true, true, false]));
    for (attr, was) in [
        ("shy", false),
        ("three_d", false),
        ("guide", true),
        ("guide", false),
    ] {
        key(&mut h, Modifiers::COMMAND, Key::Z);
        assert_eq!(on(&h, attr), [was, was, false], "{attr}");
    }

    // Pressed by a screen reader.
    bring(&mut h, "timeline");
    right_click(&mut h, rows[0]);
    let guide = h.root().query_all_by_label(tr("Guide Layer")).next();
    guide.expect("the menu's line").click_accesskit();
    settle(&mut h);
    assert_eq!((said(&h), on(&h, "guide")), ("", vec![true, true, false]));
    assert_eq!(front(&h), "timeline");

    // A dialog over the Composition panel.
    assert!(h.state_mut().menu("menu.layer.time.time_stretch"));
    settle(&mut h);
    assert!(dialog_open(&h));
    let ok = line(&h, "OK");
    click_at(&mut h, ok);
    assert!(!dialog_open(&h));
    assert_eq!(front(&h), "timeline");
}

/// #3517: the New menu of a right click has AE's letters, and they choose its lines. As long as
/// it is open they are no shortcuts (N: the end of the work area, C: the camera tools).
#[cfg(windows)]
#[test]
fn letters_choose_the_lines_of_new_in_a_right_click_menu() {
    if !in_both_languages("letters_choose_the_lines_of_new_in_a_right_click_menu") {
        return;
    }
    let (mut h, rows) = two_of_three_layers();
    let open = |h: &mut Ui| {
        right_click(h, rows[2] + egui::vec2(0.0, 90.0));
        let new = line(h, "New");
        click_at(h, new);
    };
    let is_open = |h: &Ui| egui::Popup::is_any_open(&h.ctx);
    let behind = |h: &Ui| {
        let comp = h.state().active_comp().unwrap();
        let info = bae_motion::query::comp_info(h.state().stage(), &comp).unwrap();
        let tools = h.state().app.resource::<bae_ui_motion::SharedTools>();
        (info.work_area, tools.unwrap().lock().current())
    };
    let before = behind(&h);

    open(&mut h);
    let zh = bae_ui::i18n::lang() == bae_ui::Lang::Zh;
    for (title, zh_title) in [
        ("Text", "文本(T)"),
        ("Solid...", "纯色(S)..."),
        ("Light...", "灯光(L)…"),
        ("Camera...", "摄像机(C)..."),
        ("Null Object", "空对象(N)"),
        ("Shape Layer", "形状图层"),
        ("Adjustment Layer", "调整图层(A)"),
    ] {
        let title = if zh { zh_title } else { title };
        let texts = painted_texts(&h);
        assert!(texts.iter().any(|t| t == title), "{title}: {texts:?}");
    }

    // One line has the letter: it is done at once.
    key(&mut h, Modifiers::NONE, Key::N);
    assert!(!is_open(&h));
    assert_eq!(h.state().layers().len(), 4);
    open(&mut h);
    key(&mut h, Modifiers::SHIFT, Key::A);
    assert!(!is_open(&h));
    assert_eq!(h.state().layers().len(), 5);
    let adjusts = on(&h, "adjustment_layer");
    assert_eq!(adjusts, [true, false, false, false, false]);
    open(&mut h);
    key(&mut h, Modifiers::NONE, Key::S);
    assert!(!is_open(&h) && dialog_open(&h));
    assert!(find_text(&h, tr("Solid Settings")).is_some());
    key(&mut h, Modifiers::NONE, Key::Escape);
    assert!(!dialog_open(&h));

    // Two have it, Camera and Cinema 4D File: Enter does the one it went to.
    open(&mut h);
    for _ in 0..2 {
        key(&mut h, Modifiers::NONE, Key::C);
        assert!(is_open(&h) && !dialog_open(&h));
    }
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert!(!is_open(&h) && dialog_open(&h));
    assert!(find_text(&h, tr("Camera Settings")).is_some());
    key(&mut h, Modifiers::NONE, Key::Escape);
    assert_eq!(h.state().layers().len(), 5);
    assert_eq!(behind(&h), before);

    // The menu is gone, and N is a shortcut again.
    bring(&mut h, "timeline");
    key(&mut h, Modifiers::NONE, Key::N);
    assert_ne!(behind(&h).0, before.0);
    assert_eq!(h.state().layers().len(), 5);
}

/// AE 26.2.1: Layer ▸ Guide Layer works with the comp's panels in front, and is greyed with the
/// Project panel in front, although the layers are still selected.
#[test]
fn the_layer_menu_with_each_panel_in_front() {
    if !in_both_languages("the_layer_menu_with_each_panel_in_front") {
        return;
    }
    let (mut h, rows) = two_of_three_layers();
    let mut guides = false;
    for panel in ["timeline", "composition", "effect_controls", "effects"] {
        bring(&mut h, panel);
        assert!(native_menu(&mut h, GUIDE, ""), "greyed over {panel}");
        settle(&mut h);
        guides = !guides;
        assert_eq!(on(&h, "guide"), [guides, guides, false], "{panel}");
        assert_eq!(said(&h), "", "{panel}");
    }
    bring(&mut h, "project");
    assert!(!native_menu(&mut h, GUIDE, ""));
    // A key given to it says where it works; a click there, and it does.
    let inv = h.state().menu_item(GUIDE).invocation;
    h.state_mut().invoke(inv.clone());
    settle(&mut h);
    assert_eq!(on(&h, "guide"), [guides, guides, false]);
    let why = "This works on layers. Click the Timeline first.";
    assert_eq!(said(&h), tr(why));
    click_at(&mut h, rows[2]);
    h.state_mut().invoke(inv);
    settle(&mut h);
    assert_eq!(on(&h, "guide"), [guides, guides, true]);
}
