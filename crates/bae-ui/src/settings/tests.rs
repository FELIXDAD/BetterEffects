use super::*;
use bae_prefs::keys;
use egui::accesskit::Toggled;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};

#[test]
fn shift_session_never_saves_classic_for_an_unrelated_preference() {
    let mut prefs = Preferences::default();
    prefs.set(keys::SKIN, "bae");
    let store = bae_prefs::PrefsStore::new(prefs);
    let mut dialog = SettingsDialog::default();
    dialog.recover_skin(&store.current());
    dialog.open(Some("appearance"), &store.current());
    assert_eq!(store.generation(), 0);
    assert_eq!(dialog.draft().str(keys::SKIN), crate::skin::ADOBE);
    dialog.set(keys::COLOR_THEME, "light");
    let mut saved = dialog.draft().clone();
    dialog.confirm_skin(&mut saved);
    store.set(saved).unwrap();
    assert_eq!(store.current().str(keys::SKIN), "bae");
    assert_eq!(store.current().str(keys::COLOR_THEME), "light");
    dialog.open(Some("appearance"), &store.current());
    dialog.set(keys::SKIN, "bae-slate");
    // Cancel and reopen, then explicitly choose Classic.
    dialog.open(Some("appearance"), &store.current());
    assert_eq!(dialog.draft().str(keys::SKIN), crate::skin::ADOBE);
    dialog.set(keys::SKIN, crate::skin::ADOBE);
    let mut chosen = dialog.draft().clone();
    dialog.confirm_skin(&mut chosen);
    assert_eq!(chosen.str(keys::SKIN), crate::skin::ADOBE);
    assert!(dialog.recovered_skin.is_none());
}

struct State {
    dialog: SettingsDialog,
    outcomes: Vec<Outcome>,
}

fn harness(page: &str, prefs: &Preferences) -> Harness<'static, State> {
    harness_in(700.0, page, prefs)
}

/// In a window `high` points high.
fn harness_in(high: f32, page: &str, prefs: &Preferences) -> Harness<'static, State> {
    let mut dialog = SettingsDialog::default();
    dialog.open(Some(page), prefs);
    let mut h = Harness::builder()
        .with_size(vec2(1000.0, high))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(
            |ui, s: &mut State| {
                if crate::testing::first_pass_installs_fonts(ui.ctx()) {
                    return;
                }
                let o = s.dialog.show(ui.ctx());
                if o != Outcome::None {
                    s.outcomes.push(o);
                }
            },
            State {
                dialog,
                outcomes: Vec::new(),
            },
        );
    h.run();
    h
}

fn toggled(h: &Harness<'_, State>, label: &str) -> bool {
    h.query_all_by_label(label)
        .filter(|n| n.accesskit_node().role() == egui::accesskit::Role::CheckBox)
        .find_map(|n| n.accesskit_node().toggled())
        .unwrap_or_else(|| panic!("no checkbox {label:?}"))
        == Toggled::True
}

/// The [`Item::Fold`]s of `items`.
fn folds(items: &'static [Item]) -> Vec<(&'static str, &'static [Item])> {
    let of = |item: &'static Item| match item {
        Item::Group(_, inside) => folds(inside),
        Item::Fold(title, inside) => vec![(*title, *inside)],
        _ => Vec::new(),
    };
    items.iter().flat_map(of).collect()
}

/// A performance level fills in the details; a detail changed by hand makes it Custom, with
/// the other details as they were; another level sets them all again.
#[test]
fn a_level_sets_the_details_and_a_detail_makes_it_custom() {
    let details = |level: &str| {
        let (frames, processes) = if level == "low" { (1, 2) } else { (3, 8) };
        vec![
            (keys::FRAMES_AT_ONCE, Value::from(frames)),
            (keys::PLUG_IN_PROCESSES, Value::from(processes)),
        ]
    };
    let mut dialog = SettingsDialog::default();
    dialog.set_levels(Levels {
        automatic: "high",
        details,
    });
    dialog.open(Some("memory_cpu"), &Preferences::default());
    let now = |dialog: &SettingsDialog| {
        let draft = dialog.draft();
        let number = |key| draft.int(key);
        let level = draft.str(keys::PERFORMANCE_LEVEL).to_owned();
        (
            level,
            number(keys::FRAMES_AT_ONCE),
            number(keys::PLUG_IN_PROCESSES),
        )
    };
    dialog.set(keys::PERFORMANCE_LEVEL, "low");
    assert_eq!(now(&dialog), ("low".into(), 1, 2));
    dialog.set(keys::FRAMES_AT_ONCE, 2);
    assert_eq!(now(&dialog), ("custom".into(), 2, 2));
    dialog.set(keys::PERFORMANCE_LEVEL, "auto");
    assert_eq!(now(&dialog), ("auto".into(), 3, 8));
}

/// Every control of every page is in the dialog (by its label) and checkboxes
/// show their AE default.
#[test]
fn every_page_has_its_controls_with_defaults() {
    let prefs = Preferences::default();
    for page in PAGES {
        let mut h = harness(page.id, &prefs);
        // What is shut away is not there until the user opens it.
        for (title, inside) in folds(page.items) {
            let mut first = "";
            schema::visit_here(inside, &mut |p| first = p.label);
            assert!(h.query_all_by_label(first).next().is_none(), "{first}");
            h.get_by_label(title).click();
            h.run();
        }
        assert!(
            h.query_all_by_label(page.title).next().is_some(),
            "page title {}",
            page.title
        );
        let mut check = |p: &'static Pref| {
            if p.label.is_empty() || p.quiet || p.kind == Kind::Path {
                return;
            }
            assert!(
                h.query_all_by_label(p.label).next().is_some(),
                "{}: no control labeled {:?}",
                page.id,
                p.label
            );
            if p.kind == Kind::Bool {
                assert_eq!(
                    toggled(&h, p.label),
                    prefs.bool(p.key),
                    "{}: default of {:?}",
                    page.id,
                    p.label
                );
            }
        };
        schema::visit_here(page.items, &mut check);
    }
    // Platform-only controls: "Use System Shortcut Keys" is macOS only.
    let h = harness("composition", &prefs);
    assert_eq!(
        h.query_all_by_label("Use System Shortcut Keys")
            .next()
            .is_some(),
        cfg!(target_os = "macos")
    );
}

#[test]
fn ok_returns_the_edits_cancel_drops_them() {
    let prefs = Preferences::default();
    let mut h = harness("composition", &prefs);
    h.get_by_label("Default Spatial Interpolation to Linear")
        .click();
    h.run();
    assert!(!toggled(&h, "Default Spatial Interpolation to Linear"));
    h.get_by_label("OK").click();
    h.run();
    let [Outcome::Ok(saved)] = h.state().outcomes.as_slice() else {
        panic!("{:?}", h.state().outcomes);
    };
    assert!(
        !saved.bool(keys::DEFAULT_SPATIAL_LINEAR),
        "AE 26's default is on; one click turned it off"
    );
    assert!(!h.state().dialog.is_open());

    let mut h = harness("appearance", &prefs);
    h.get_by_label("Show Tool Tips").click();
    h.run();
    h.get_by_label("Cancel").click();
    h.run();
    assert_eq!(h.state().outcomes, [Outcome::Cancel]);
}

/// Where the list of pages has no room for all, the page shown is one of those in sight: when
/// the dialog opens on it, and as Previous and Next go on.
#[test]
fn the_list_shows_the_page_that_is_open() {
    const HIGH: f32 = 420.0;
    let (first, last) = (PAGES[0], PAGES[PAGES.len() - 1]);
    let mut h = harness_in(HIGH, last.id, &Preferences::default());
    let in_sight = |h: &Harness<'_, State>, title: &str| {
        let top = h.get_by_label("OK").rect().top();
        let rows = h.query_all_by_label(title).map(|n| n.rect());
        let mut rows = rows.filter(|r| r.right() < 300.0);
        rows.any(|r| r.top() > top - 8.0 && r.bottom() < HIGH)
    };
    assert!(in_sight(&h, last.title) && !in_sight(&h, first.title));
    h.get_by_label("Next").click();
    h.run();
    assert!(in_sight(&h, first.title) && !in_sight(&h, last.title));
}

#[test]
fn escape_cancels() {
    let mut h = harness("startup_repair", &Preferences::default());
    h.key_press(egui::Key::Escape);
    h.run();
    assert_eq!(h.state().outcomes, [Outcome::Cancel]);
}

/// AE 26: Previous / Next wrap around and are never disabled.
#[test]
fn previous_next_wrap_and_page_list() {
    let mut h = harness("startup_repair", &Preferences::default());
    assert!(!h.get_by_label("Previous").accesskit_node().is_disabled());
    h.get_by_label("Previous").click();
    h.run();
    assert_eq!(h.state().dialog.page(), PAGES[PAGES.len() - 1].id);
    h.get_by_label("Next").click();
    h.run();
    assert_eq!(h.state().dialog.page(), "startup_repair");
    h.get_by_label("Next").click();
    h.run();
    assert_eq!(h.state().dialog.page(), "project");
    h.get_by_label("Grids & Guides").click();
    h.run();
    assert_eq!(h.state().dialog.page(), "grids_guides");
}

#[test]
fn dependent_controls_gray_out() {
    let mut h = harness("project", &Preferences::default());
    let enabled = |h: &Harness<'_, State>| {
        h.query_all_by_label("Save Every Interval")
            .any(|n| !n.accesskit_node().is_disabled())
    };
    assert!(enabled(&h));
    h.get_by_label("Save Every:").click();
    h.run();
    assert!(!enabled(&h), "the interval follows Save Every");
    // Choose Folder... follows Auto-Save Location (a radio value).
    let choose = |h: &Harness<'_, State>| {
        h.query_all_by_label("Choose Folder...")
            .all(|n| n.accesskit_node().is_disabled())
    };
    assert!(choose(&h));
}

/// BAE's File Association group, last on Startup & Repair: the app opening
/// After Effects projects as the host reports it, Set to BAE / Restore to
/// After Effects greyed when the host says so (After Effects not installed,
/// or already the default).
#[test]
#[cfg(any(target_os = "macos", windows))]
fn file_association_shows_the_default_app_and_greys_buttons() {
    let mut dialog = SettingsDialog::default().with_host_buttons(&[
        "startup_repair.aep_set_bae",
        "startup_repair.aep_restore_ae",
    ]);
    dialog.open(Some("startup_repair"), &Preferences::default());
    dialog.set_info("<AepDefaultApp>", "Adobe After Effects 2026");
    dialog.set_button_enabled("startup_repair.aep_restore_ae", false);
    let mut h = Harness::builder()
        .with_size(vec2(1000.0, 900.0))
        .build_ui_state(
            |ui, s: &mut State| {
                if !crate::testing::first_pass_installs_fonts(ui.ctx()) {
                    s.dialog.show(ui.ctx());
                }
            },
            State {
                dialog,
                outcomes: Vec::new(),
            },
        );
    h.run();
    h.get_by_label("File Association");
    h.get_by_label("Opens After Effects Projects (.aep):");
    h.get_by_label("Adobe After Effects 2026");
    let disabled =
        |h: &Harness<'_, State>, label: &str| h.get_by_label(label).accesskit_node().is_disabled();
    assert!(!disabled(&h, "Set to BAE"));
    assert!(disabled(&h, "Restore to After Effects"));
    h.get_by_label("Set to BAE").click();
    h.run();
    assert_eq!(
        h.state_mut().dialog.take_requests(),
        ["startup_repair.aep_set_bae"]
    );
    // After Effects installed: both can be used.
    h.state_mut()
        .dialog
        .set_button_enabled("startup_repair.aep_restore_ae", true);
    h.run();
    assert!(!disabled(&h, "Restore to After Effects"));
}

#[test]
fn color_theme_cards() {
    let mut h = harness_in(900., "appearance", &Preferences::default());
    h.get_by_label("Light").click();
    h.run();
    assert_eq!(h.state().dialog.draft().str(keys::COLOR_THEME), "light");
}

#[test]
fn unknown_page_opens_the_first_page() {
    let h = harness("nope", &Preferences::default());
    assert_eq!(h.state().dialog.page(), "startup_repair");
}

#[test]
fn color_theme_changes_grays_only() {
    use crate::theme::{self, Appearance, color};
    assert_eq!(
        theme::adjust(color::PANEL, Appearance::Darkest),
        color::PANEL
    );
    let dark = theme::adjust(color::PANEL, Appearance::Dark);
    assert!(dark.r() > color::PANEL.r() && dark.r() == dark.g());
    let light = theme::adjust(color::PANEL, Appearance::Light);
    assert!(light.r() > 0xc0, "{light:?}");
    assert!(
        theme::adjust(color::TEXT, Appearance::Light).r() < 0x80,
        "dark text"
    );
    let red = theme::LABELS[1].1;
    assert_eq!(theme::adjust(red, Appearance::Light), red);
    assert_eq!(
        theme::adjust(color::ACCENT, Appearance::Light),
        color::ACCENT
    );
    assert_eq!(
        theme::adjust(Color32::TRANSPARENT, Appearance::Light),
        Color32::TRANSPARENT
    );
}

#[test]
fn grid_and_safe_margins_follow_preferences() {
    let mut prefs = Preferences::default();
    let g = GridGuides::from_prefs(&prefs);
    assert_eq!(g.spacing, 80.0);
    assert_eq!(g.subdivisions, 4);
    let comp = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(1920.0, 1080.0));
    let ([action, title], [cc_action, _]) = g.safe_rects(comp);
    assert_eq!(action.width(), 1920.0 * 0.9);
    assert_eq!(title.height(), 1080.0 * 0.8);
    // Center-cut action-safe: the 4:3 action-safe width (1440 x 0.9 = 1296).
    assert!((cc_action[1] - cc_action[0] - 1296.0).abs() < 0.5);
    // The lines (AE 26.2.1): a cross, four ticks, and in a wide picture four from the top of
    // the title-safe rectangle to its bottom.
    let upright = |size: egui::Vec2| {
        let comp = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), size);
        let lines = g.safe_lines(comp);
        assert!(lines.iter().flatten().all(|p| comp.contains(*p)));
        let long = lines[6..].iter().map(|[a, b]| (a.x == b.x, a.x, a.y, b.y));
        (lines[..6].len(), long.collect::<Vec<_>>())
    };
    let near = |(up, x, top, bottom): (bool, f32, f32, f32), at: f32| {
        up && (x - at).abs() < 0.5 && (top - 108.0).abs() < 0.5 && (bottom - 972.0).abs() < 0.5
    };
    let (_, long) = upright(vec2(1920.0, 1080.0));
    assert_eq!(long.len(), 4);
    for (line, at) in long.into_iter().zip([312.0, 1608.0, 384.0, 1536.0]) {
        assert!(near(line, at), "{line:?}, not {at}");
    }
    for narrow in [
        vec2(1440.0, 1080.0),
        vec2(787.6, 576.0),
        vec2(1080.0, 1080.0),
        vec2(1080.0, 1920.0),
    ] {
        assert_eq!(upright(narrow), (6, Vec::new()), "{narrow:?}");
    }
    let lines = g.safe_lines(comp);
    let long = |[a, b]: [egui::Pos2; 2]| (a - b).length().round();
    assert_eq!(
        [0, 1, 2, 4].map(|i| long(lines[i])),
        [52.0, 52.0, 52.0, 29.0]
    );
    assert_eq!(lines[2][0], egui::pos2(action.left(), 540.0));
    assert_eq!(lines[5][1], egui::pos2(960.0, action.bottom()));
    prefs.set(bae_prefs::keys::ACTION_SAFE, 20.0);
    prefs.set(bae_prefs::keys::GRID_COLOR, "#ff0000");
    prefs.set(bae_prefs::keys::GRID_STYLE, "dots");
    let g = GridGuides::from_prefs(&prefs);
    assert_eq!(g.safe_rects(comp).0[0].width(), 1920.0 * 0.8);
    assert_eq!(g.grid_color, Color32::from_rgb(255, 0, 0));
    assert_eq!(g.grid_style, "dots");
}

#[test]
fn skin_picker_stays_on_one_line_then_opens_four_columns() {
    let mut h = harness_in(900., "appearance", &Preferences::default());
    let change = h.query_all_by_label("Change...").next().unwrap().rect();
    assert!(h.query_by_label("Duplicate as Custom Skin").is_none());
    assert!(h.query_by_label("BAE").is_none());
    assert_eq!(
        h.get_by_label("Darkest").rect().top(),
        h.get_by_label("Light").rect().top()
    );
    assert!(h.get_by_label("Light").rect().top() > change.bottom());
    h.query_all_by_label("Change...").next().unwrap().click();
    h.run();
    assert_eq!(
        h.state_mut().dialog.take_requests(),
        [crate::skin::LOAD_PLUGGED]
    );
    let cards: Vec<_> = crate::skin::presets()
        .iter()
        .map(|s| h.get_by_label(s.display_name()).rect())
        .collect();
    for row in cards.chunks(4) {
        for (i, card) in row.iter().enumerate() {
            assert_eq!(card.top(), row[0].top());
            assert_eq!(card.left(), cards[i].left());
        }
    }
    assert!(cards[4].top() > cards[0].bottom());
    let actions = h.get_by_label("Duplicate as Custom Skin").rect();
    assert_eq!(actions.left(), cards[0].left());
    assert!(actions.top() > cards.last().unwrap().bottom());
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().dialog.is_open());
    assert!(h.query_by_label("Duplicate as Custom Skin").is_none());
}

#[test]
fn picker_keeps_selection_until_preferences_cancel() {
    let prefs = Preferences::default();
    let mut h = harness("appearance", &prefs);
    let next = &crate::skin::presets()[1];
    h.query_all_by_label("Change...").next().unwrap().click();
    h.run();
    h.get_by_label(next.display_name()).click();
    h.run();
    let dialog = &mut h.state_mut().dialog;
    assert_eq!(dialog.draft().str(keys::SKIN), next.id);
    assert_eq!(
        dialog.take_display_preview().unwrap().str(keys::SKIN),
        next.id
    );
    h.key_press(Key::Escape);
    h.run();
    h.get_by_label("Cancel").click();
    h.run();
    assert_eq!(h.state().outcomes.last(), Some(&Outcome::Cancel));
    assert_eq!(prefs.str(keys::SKIN), crate::skin::ADOBE);
}

#[test]
fn picker_keeps_custom_editor_and_file_actions_inside() {
    use crate::skin::{self, Skin};
    let mut prefs = Preferences::default();
    prefs.set(keys::SKIN, "nord");
    let mut h = harness_in(900., "appearance", &prefs);
    // Color Theme is the Classic skin's.
    assert!(h.get_by_label("Light").accesskit_node().is_disabled());

    h.query_all_by_label("Change...").next().unwrap().click();
    h.run();
    h.get_by_label("Duplicate as Custom Skin").click();
    h.run();
    let draft = h.state().dialog.draft();
    let id = draft.str(keys::SKIN).to_owned();
    assert!(id.starts_with(skin::CUSTOM_PREFIX), "{id}");
    let copy = Skin::from_json(&id, draft.custom_skin(&id).unwrap()).unwrap();
    let nord = skin::preset("nord").unwrap();
    assert_eq!((copy.base.as_str(), copy.colors), ("nord", nord.colors));
    assert_eq!(copy.name, "Nord Style Copy");
    // The custom skin's key colors are offered.
    assert!(h.query_all_by_label("Accent Color").next().is_some());

    let (name, file) = h.state().dialog.skin_to_export().unwrap();
    assert_eq!(name, "Nord Style Copy");
    assert_eq!(Skin::from_toml("x", &file).unwrap().colors, nord.colors);

    let imported = h.state_mut().dialog.import_skin(&file).unwrap();
    assert_eq!(imported, "Nord Style Copy");
    let second = h.state().dialog.draft().str(keys::SKIN).to_owned();
    assert_ne!(second, id);
    assert!(h.state_mut().dialog.import_skin("[colors\n").is_err());
    assert_eq!(h.state().dialog.draft().str(keys::SKIN), second);

    // The fourth row moves the centered dialog and all of its hit boxes.
    h.run_steps(5);
    h.get_by_label("⋯").click();
    h.run();
    h.get_by_label("Delete Skin").click();
    h.run();
    let draft = h.state().dialog.draft();
    assert_eq!(
        draft.str(keys::SKIN),
        "nord",
        "back to the preset it came from"
    );
    assert!(draft.custom_skin(&second).is_none());
    assert!(draft.custom_skin(&id).is_some());
}

fn isolated_language_test(test: &str) -> bool {
    // The language setting is process-wide. Other UI tests are in English.
    const CHILD: &str = "BAE_TEST_SETTINGS_COLUMNS";
    if std::env::var_os(CHILD).is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test, "--nocapture"])
            .env(CHILD, "1")
            .status()
            .unwrap();
        assert!(status.success());
        return false;
    }
    true
}

#[test]
fn opening_appearance_first_shows_the_full_language() {
    if !isolated_language_test("settings::tests::opening_appearance_first_shows_the_full_language")
    {
        return;
    }
    for (lang, expected) in [
        (crate::Lang::En, "Follow System"),
        (crate::Lang::Zh, "跟随系统"),
    ] {
        crate::i18n::set_lang(lang);
        let h = harness_in(900., "appearance", &Preferences::default());
        let field = h
            .root()
            .children_recursive()
            .find(|n| {
                n.accesskit_node().role() == egui::accesskit::Role::ComboBox
                    && n.value().as_deref() == Some(expected)
            })
            .expect("language dropdown")
            .rect();
        assert!(field.width() >= 120., "{expected}: {field:?}");
        assert!(
            h.output().shapes.iter().any(|s| matches!(&s.shape,
                egui::Shape::Text(t) if t.galley.text() == expected && !t.galley.elided
                    && field.contains(t.pos + t.galley.size() * 0.5)
            )),
            "{expected}"
        );
    }
}

#[test]
fn preference_columns_align_across_groups_and_languages() {
    if !isolated_language_test(
        "settings::tests::preference_columns_align_across_groups_and_languages",
    ) {
        return;
    }
    use egui::accesskit::Role;
    for lang in [crate::Lang::En, crate::Lang::Zh] {
        crate::i18n::set_lang(lang);
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let card =
                "Display Adapter with a very long model name for testing the automatic selection";
            let mut dialog = SettingsDialog::default().with_installed_ram(Some(32 << 30));
            dialog.set_graphics_cards(vec![card.into()], card);
            dialog.open(Some("memory_cpu"), &Preferences::default());
            let mut setup = true;
            let mut h = Harness::builder()
                .with_size(vec2(932.0, 680.0))
                .with_pixels_per_point(scale)
                .build_ui_state(
                    move |ui, dialog: &mut SettingsDialog| {
                        if std::mem::take(&mut setup) {
                            // Include the actual note font and row spacing.
                            crate::theme::apply(ui.ctx());
                            ui.ctx().request_discard("Install the UI theme");
                        } else {
                            dialog.show(ui.ctx());
                        }
                    },
                    dialog,
                );
            h.run_steps(8);
            let text = |label: &str| {
                let t = h
                    .output()
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text() == tr(label) => Some(t),
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("missing {label}"));
                assert_eq!(t.galley.rows.len(), 1, "{label}");
                assert!(!t.galley.elided, "{label}");
                egui::Rect::from_min_size(t.pos, t.galley.size())
            };
            let aligned = |a: f32, b: f32| {
                assert!(
                    (a - b).abs() * scale <= 1.0,
                    "{lang:?} at {scale}x: {a} and {b}"
                );
            };
            let fields: Vec<_> = h
                .root()
                .children_recursive()
                .filter(|n| n.accesskit_node().role() == Role::ComboBox)
                .map(|n| n.rect())
                .collect();
            assert_eq!(fields.len(), 2);
            let left = fields[0].left();
            let start = text("Performance Level:").left();
            let note = text("Previews and speed only");
            eprintln!(
                "{lang:?} {scale}x columns: {start}, {left}, {}",
                note.left()
            );
            for label in [
                "Graphics Card:",
                "GPU Memory:",
                "Installed RAM:",
                "RAM Reserved for Other Applications:",
                "RAM Available for BAE:",
                "% CPU Reserved for Other Applications:",
            ] {
                aligned(text(label).left(), start);
            }
            for (field, label, note) in [
                (fields[0], "Performance Level:", note),
                (fields[1], "Graphics Card:", text("After a restart")),
            ] {
                aligned(field.left(), left);
                aligned(field.right(), fields[0].right());
                aligned(field.center().y, text(label).center().y);
                aligned(field.center().y, note.center().y);
                assert!(field.right() < note.left());
                assert!(note.right() < h.get_by_label(tr("OK")).rect().left());
            }
            aligned(text("After a restart").left(), note.left());
            aligned(text("Details").left(), start);
            aligned(text("32.0 GB").left(), left);
            for label in [
                "Show Memory Usage Details...",
                "GPU Information...",
                "Enable Multi-Frame Rendering",
            ] {
                aligned(h.get_by_label(tr(label)).rect().left(), start);
            }
            for node in h
                .root()
                .children_recursive()
                .filter(|n| n.accesskit_node().role() == Role::SpinButton)
            {
                aligned(node.rect().left(), left);
            }
            let bar = h
                .output()
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Rect(r)
                        if r.fill == color::FIELD
                            && r.rect.height() == 12.0
                            && r.rect.width() > 200.0 =>
                    {
                        Some(r.rect)
                    }
                    _ => None,
                })
                .expect("graphics memory bar");
            aligned(bar.left(), left);
            aligned(bar.center().y, text("GPU Memory:").center().y);
            h.get_by_label(tr("Details")).click();
            h.run_steps(6);
            let max_note = tr("Up to 95% to leave room for the display");
            assert!(
                h.output().shapes.iter().any(|s| matches!(&s.shape,
                    egui::Shape::Text(t) if t.galley.text() == max_note && t.pos.x > left
                        && t.galley.rows.len() == 1 && !t.galley.elided
                )),
                "{lang:?}, {scale}x"
            );
            let expanded: Vec<_> = h
                .root()
                .children_recursive()
                .filter(|n| n.accesskit_node().role() == Role::ComboBox)
                .map(|n| n.rect())
                .collect();
            assert_eq!(expanded.len(), 3);
            for (i, field) in expanded.iter().enumerate() {
                aligned(field.left(), left);
                aligned(field.right(), fields[0].right());
                if i < 2 {
                    aligned(field.top(), fields[i].top());
                }
            }

            if scale == 1.0 || scale == 1.5 {
                // Check the minimum dialog width, including split tables, wrapped
                // labels and rows whose checkbox is the label for a number.
                for page in PAGES {
                    h.state_mut().open(Some(page.id), &Preferences::default());
                    h.run_steps(4);
                    if page.id == "export" {
                        let numbers: Vec<_> = h
                            .root()
                            .children_recursive()
                            .filter(|n| n.accesskit_node().role() == Role::SpinButton)
                            .map(|n| n.rect().left())
                            .collect();
                        assert_eq!(numbers.len(), 2);
                        aligned(numbers[0], numbers[1]);
                    }
                    // An empty editor can repeat the label as a placeholder.
                    // Check each actual field label at its own position.
                    let labels: Vec<_> = h
                        .root()
                        .children_recursive()
                        .filter(|n| n.accesskit_node().role() == Role::Label)
                        .filter_map(|n| {
                            let node = n.accesskit_node();
                            Some((node.value().or_else(|| node.label())?.to_owned(), n.rect()))
                        })
                        .collect();
                    for shape in &h.output().shapes {
                        if let egui::Shape::Text(t) = &shape.shape
                            && labels.iter().any(|(label, rect)| {
                                t.galley.text() == label.as_str()
                                    && rect.expand(1.0).contains(t.pos)
                            })
                        {
                            assert!(!t.galley.elided, "{}: {}", page.id, t.galley.text());
                        }
                    }
                }
            }
        }
    }

    crate::i18n::set_lang(crate::Lang::En);
    const LONG: &str =
        "A description longer than half of this page should use the whole row if necessary";
    const ITEMS: &[Item] = &[
        Item::Group("One", &[Item::Info("Short", "1.2")]),
        Item::Group(
            "Two",
            &[Item::Info(LONG, "2.3"), Item::Info("Medium", "3.4")],
        ),
    ];
    let ctx = crate::testing::ctx_with_fonts();
    let mut dialog = SettingsDialog::default();
    let mut out = ctx.run_ui(Default::default(), |ui| {
        ui.set_width(310.0);
        dialog.page_columns(ui, ITEMS);
        dialog.items(ui, ITEMS);
    });
    out.textures_delta.clear();
    let bounds = |name| {
        out.shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == name => {
                    assert!(!t.galley.elided);
                    Some(egui::Rect::from_min_size(t.pos, t.galley.size()))
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing {name}"))
    };
    let label = bounds(LONG);
    assert!(label.bottom() <= bounds("2.3").top());
    assert!(label.width() <= 291.0);
    for name in ["Short", "Medium"] {
        assert!((bounds(name).left() - label.left()).abs() <= 1.0);
    }
    for value in ["1.2", "2.3", "3.4"] {
        assert!((bounds(value).left() - bounds("1.2").left()).abs() <= 1.0);
        assert!(bounds(value).left() - label.left() < 155.0);
    }
}

#[test]
fn editable_preference_numbers_start_at_the_hit_target() {
    use egui::accesskit::Role;

    for page in ["memory_cpu", "export"] {
        let mut dialog = SettingsDialog::default().with_installed_ram(Some(32 << 30));
        dialog.open(Some(page), &Preferences::default());
        let mut h = Harness::builder()
            .with_size(vec2(932.0, 680.0))
            .build_ui_state(
                |ui, dialog: &mut SettingsDialog| {
                    if !crate::testing::first_pass_installs_fonts(ui.ctx()) {
                        dialog.show(ui.ctx());
                    }
                },
                dialog,
            );
        h.run_steps(6);
        let mut count = 0;
        for node in h
            .root()
            .children_recursive()
            .filter(|n| n.accesskit_node().role() == Role::SpinButton)
        {
            let rect = node.rect();
            let at = h
                .output()
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if rect.contains(t.pos + t.galley.size() * 0.5) => {
                        Some(t.pos.x)
                    }
                    _ => None,
                })
                .expect("visible number");
            assert!(
                (rect.left() - at).abs() <= 0.5,
                "{page}: hit target {rect:?}, label x {at}"
            );
            count += 1;
        }
        assert_eq!(count, 2, "{page}");
    }
}

#[test]
fn picker_suggested_layout_shares_the_file_action_row() {
    let mut prefs = Preferences::default();
    let id = crate::skin::new_custom_id(&prefs);
    let skin = crate::skin::Skin::from_toml(
        &id,
        "skin_version = 2\nname = 'Test Skin'\n[layout]\ncenter = ['composition']",
    )
    .unwrap();
    assert!(prefs.set_custom_skin(&id, skin.to_json()));
    prefs.set(keys::SKIN, id);
    let mut h = harness_in(900., "appearance", &prefs);
    h.query_all_by_label("Change...").next().unwrap().click();
    h.run();
    let actions = h.get_by_label("Duplicate as Custom Skin").rect();
    let suggest = h.get_by_label("Suggested Layout...").rect();
    assert_eq!(suggest.top(), actions.top());
    assert!(suggest.left() > h.get_by_label("Import Skin...").rect().right());
    assert!(suggest.right() < h.get_by_label("⋯").rect().left());
}

#[test]
fn skin_import_offers_a_layout_without_opting_in() {
    let mut dialog = SettingsDialog::default();
    dialog.open(Some("appearance"), &Preferences::default());
    dialog
        .import_skin("skin_version=2\n[layout]\ncenter=['composition']")
        .unwrap();
    assert!(dialog.confirm_layout);
    assert!(!dialog.use_skin_layout());
    dialog.set(keys::SKIN, crate::skin::ADOBE);
    assert!(!dialog.confirm_layout);
    assert!(!dialog.use_skin_layout());
}

#[test]
fn interface_size_menu_is_live_and_the_buttons_fit_a_small_window() {
    let prefs = Preferences::default();
    let mut h = harness("appearance", &prefs);
    h.get_by_value("Automatic (Follow System)").click();
    h.run();
    for label in ["90%", "100%", "110%", "125%", "150%", "175%", "200%"] {
        h.get_by_label(label);
    }
    h.get_by_label("150%").click();
    h.run();
    let preview = h.state_mut().dialog.take_display_preview().unwrap().clone();
    assert_eq!(preview.str(keys::INTERFACE_SIZE), "150");
    for size in [vec2(853., 480.), vec2(640., 400.)] {
        h.set_size(size);
        h.run();
        for name in ["OK", "Cancel"] {
            let rect = h.get_by_label(name).rect();
            assert!(
                egui::Rect::from_min_size(egui::Pos2::ZERO, size).contains_rect(rect),
                "{name} {rect:?}"
            );
        }
    }
    h.get_by_label("Cancel").click();
    h.run();
    assert_eq!(h.state().outcomes, [Outcome::Cancel]);
    assert_eq!(prefs.str(keys::INTERFACE_SIZE), "auto");
}

#[test]
fn interface_size_is_ready_before_loading_saved_floating_positions() {
    let mut prefs = Preferences::default();
    prefs.set(keys::INTERFACE_SIZE, "150");
    let mut physical = vec2(-7., 35.);
    for _ in 0..3 {
        let saved = physical / 1.5;
        let ctx = egui::Context::default();
        assert!(apply_interface_size(&ctx, &prefs, vec2(1024., 720.)).is_none());
        physical = saved * ctx.zoom_factor();
        assert_eq!(physical, vec2(-7., 35.));
    }
}

#[test]
fn interface_size_stacks_with_dpi_and_restores_the_choice_after_resize() {
    let ctx = crate::testing::ctx_with_fonts();
    let mut prefs = Preferences::default();
    let small = vec2(800., 500.);
    let large = vec2(1600., 1000.);
    let draw = || {
        let mut input = egui::RawInput::default();
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(1.25);
        let mut output = ctx.run_ui(input, |ui| {
            ui.painter().line_segment(
                [egui::pos2(1., 1.), egui::pos2(80., 1.)],
                egui::Stroke::new(1., Color32::WHITE),
            );
        });
        output.textures_delta.clear();
        output
    };
    assert!(apply_interface_size(&ctx, &prefs, small).is_none());
    assert_eq!(draw().pixels_per_point, 1.25);
    prefs.set(keys::INTERFACE_SIZE, "110");
    assert!(apply_interface_size(&ctx, &prefs, large).is_none());
    let out = draw();
    assert_eq!(out.pixels_per_point, 1.375);
    assert!(out.shapes.iter().any(|s| matches!(&s.shape,egui::Shape::LineSegment{stroke,..} if (stroke.width * 1.375 - 1.).abs()<1e-5)));
    prefs.set(keys::INTERFACE_SIZE, "200");
    assert!(
        apply_interface_size(&ctx, &prefs, small)
            .unwrap()
            .contains("125%")
    );
    assert_eq!(draw().pixels_per_point, 1.25 * 1.25);
    assert!(apply_interface_size(&ctx, &prefs, small).is_none());
    assert!(apply_interface_size(&ctx, &prefs, large).is_none());
    assert_eq!(draw().pixels_per_point, 2.5);
    prefs.set(keys::INTERFACE_SIZE, "auto");
    assert!(apply_interface_size(&ctx, &prefs, large).is_none());
    assert_eq!(draw().pixels_per_point, 1.25);
}

#[test]
fn interface_size_shortcuts_remember_the_request_even_when_limited() {
    use crate::action::ids::{
        INTERFACE_AUTO as RESET, INTERFACE_LARGER as UP, INTERFACE_SMALLER as DOWN,
    };
    let mut dialog = SettingsDialog::default();
    let store = bae_prefs::PrefsStore::default();
    let ctx = crate::testing::ctx_with_fonts();
    let key = keys::INTERFACE_SIZE;
    let size = vec2(800., 500.);
    for (command, expected) in [
        (UP, "110"),
        (UP, "125"),
        (UP, "150"),
        (UP, "175"),
        (UP, "200"),
    ] {
        assert_eq!(
            dialog.step_interface_size(&store, command, 1.).unwrap(),
            None
        );
        let prefs = store.current();
        assert_eq!(prefs.str(key), expected);
        let notice = apply_interface_size(&ctx, &prefs, size);
        assert_eq!(notice.is_some(), matches!(expected, "150" | "175" | "200"));
        let mut output = ctx.run_ui(Default::default(), |_| {});
        output.textures_delta.clear();
        assert!((ctx.zoom_factor() - if expected == "110" { 1.1 } else { 1.25 }).abs() < 0.001);
    }
    assert!(
        dialog
            .step_interface_size(&store, UP, 1.25)
            .unwrap()
            .is_some()
    );
    let saved = store.current().to_json();
    let (reopened, fixed) = Preferences::from_json(&saved);
    assert!(fixed.is_empty());
    assert_eq!(reopened.str(key), "200");
    for expected in ["175", "150", "125", "110", "100", "90", "90"] {
        dialog.step_interface_size(&store, DOWN, 1.25).unwrap();
        assert_eq!(store.current().str(key), expected);
    }
    for (command, expected) in [(UP, "125"), (DOWN, "110")] {
        dialog.step_interface_size(&store, RESET, 1.).unwrap();
        assert_eq!(store.current().str(key), "auto");
        dialog.step_interface_size(&store, command, 1.2).unwrap();
        assert_eq!(store.current().str(key), expected);
    }
    dialog.open(Some("appearance"), &store.current());
    dialog.set(keys::COLOR_THEME, "light");
    dialog.step_interface_size(&store, UP, 1.1).unwrap();
    assert_eq!(dialog.draft().str(key), "125");
    assert_eq!(store.current().str(key), "125");
    assert_eq!(store.current().str(keys::COLOR_THEME), "darkest");
}
