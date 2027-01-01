use super::*;
use egui_kittest::kittest::Queryable as _;

fn set_pref(h: &mut Ui, key: &str, on: bool) {
    let mut prefs = (*h.state().prefs.current()).clone();
    prefs.set(key, on);
    h.state().prefs.set(prefs).unwrap();
    settle(h);
}

#[test]
fn time_display_respects_project_units_and_alternate_line() {
    let mut h = gui();
    new_comp(&mut h);
    let comp = h.state().active_comp().unwrap();
    let info = bae_motion::query::comp_info(h.state().stage(), &comp).unwrap();
    let start = info.frame_rate.frame_to_time(123);
    h.state_mut().dispatch(Invocation::with_params(
        "comp.set_settings",
        serde_json::json!({"comp":comp, "start_timecode":start}),
    ));
    let fps = format!(" ({:.2} fps)", info.frame_rate.as_f64());
    let tc = bae_ui::widgets::timecode(123, info.frame_rate.as_f64());
    for (mode, primary, alternate) in [
        ("timecode", tc.as_str(), "00123"),
        ("frames", "00123", tc.as_str()),
    ] {
        h.state_mut().dispatch(Invocation::with_params(
            "project.set_settings",
            serde_json::json!({"time_display": mode}),
        ));
        for show in [true, false] {
            set_pref(
                &mut h,
                "appearance.show_both_timecode_and_frames_in_timeline",
                show,
            );
            let header = h.get_by_label("Current Time").rect();
            assert!(
                find_texts(&h, |t| t == primary)
                    .iter()
                    .any(|r| header.contains(r.center()))
            );
            assert_eq!(find_text(&h, &format!("{alternate}{fps}")).is_some(), show);
        }
    }
}

#[test]
fn viewer_tab_swatches_and_hover_tips_follow_appearance() {
    let mut h = gui();
    new_comp(&mut h);
    let comp = h.state().active_comp().unwrap();
    let name = bae_motion::query::display_name_of(h.state().stage(), &comp);
    h.state_mut().dispatch(Invocation::with_params(
        "attr.set",
        serde_json::json!({"path":comp,"attr":"label","value":{"type":"int","value":12}}),
    ));
    for on in [true, false] {
        set_pref(&mut h, "appearance.use_label_color_for_related_tabs", on);
        for title in ["Composition", "Timeline"] {
            let tab = h
                .get_by_role_and_label(egui::accesskit::Role::Button, &format!("{title} {name}"))
                .rect();
            assert_eq!(h.output().shapes.iter().any(|s| {
                matches!(&s.shape, egui::Shape::Rect(r) if tab.contains(r.rect.center()) && r.fill == bae_ui::theme::label_color(12))
            }), on, "{title} swatch");
        }
    }
    let tip = "Enables Motion Blur for all layers with the Motion Blur switch set";
    for on in [false, true] {
        set_pref(&mut h, "appearance.show_tool_tips", on);
        let button = h.get_by_label("Enable Motion Blur").rect();
        send(&mut h, Event::PointerMoved(button.center()));
        // The tip shows after egui's hover delay: wait for it (a slow runner
        // takes more frames), or 60 frames for one that must not show.
        let mut shown = false;
        for n in 0..600 {
            frame(&mut h);
            shown = find_text(&h, tip).is_some();
            if shown || (!on && n >= 60) {
                break;
            }
        }
        assert_eq!(shown, on, "hover tip");
    }
}

#[test]
fn interface_size_shortcuts_yield_to_other_bindings_and_can_be_reassigned() {
    let mut h = gui();
    new_comp(&mut h);
    let commands = [
        "app.interface_larger",
        "app.interface_smaller",
        "app.interface_auto",
    ];
    let rows = h.state().workspace.shortcut_rows();
    for id in commands {
        assert!(rows.iter().any(|r| r.id == id), "missing {id}");
        assert!(
            !h.state()
                .workspace
                .keymap()
                .bindings
                .iter()
                .any(|b| b.action == id)
        );
        assert!(!h.state().menu_items().iter().any(|m| m.invocation.id == id));
    }
    let wb = h.state_mut().workspace.workbench();
    let mut keys = wb.keymap_overrides("ae");
    keys.bind(bae_ui::Binding::new("F7", commands[0]));
    keys.bind(bae_ui::Binding::new("Cmd+-", "timeline.zoom_out").when("timeline"));
    wb.set_keymap_overrides("ae", keys);
    h.state_mut().workspace.focus_panel("timeline");
    for (mods, k, expected) in [
        (Modifiers::COMMAND, Key::Minus, "timeline.zoom_out"),
        (Modifiers::COMMAND, Key::Num0, ids::OPEN_PANEL),
        (Modifiers::NONE, Key::F7, commands[0]),
    ] {
        h.state_mut().dispatched.clear();
        key(&mut h, mods, k);
        let sent = &h.state().dispatched;
        assert!(sent.iter().any(|i| i.id == expected), "{k:?}: {sent:?}");
        assert_eq!(
            sent.iter()
                .filter(|i| commands.contains(&i.id.as_str()))
                .count(),
            usize::from(expected == commands[0])
        );
    }
    // A modal page owns no panel zoom chords. This is the old egui fallback.
    h.state_mut().workspace.show_settings(Some("appearance"));
    settle(&mut h);
    for (k, expected) in [
        (Key::Plus, commands[0]),
        (Key::Equals, commands[0]),
        (Key::Minus, commands[1]),
        (Key::Num0, commands[2]),
    ] {
        h.state_mut().dispatched.clear();
        key(&mut h, Modifiers::COMMAND, k);
        assert_eq!(
            h.state()
                .dispatched
                .iter()
                .filter(|i| i.id == expected)
                .count(),
            1,
            "{k:?}"
        );
        assert_eq!(h.ctx.zoom_factor(), 1., "egui must not zoom a second time");
    }
}

#[test]
fn interface_size_keeps_skin_and_workspace_window_placements_separate() {
    use bae_prefs::keys::{INTERFACE_SIZE, SKIN};
    let size = egui::vec2(2560., 1440.);
    let mut h = gui_sized(Gui::new(), size);
    let id = "ae_undocked_panels";
    let store = h.state().prefs.clone();
    let wb = h.state_mut().workspace.workbench();
    assert!(wb.switch_workspace(id));
    let panel = &mut wb.dock_mut().layout.floating[0];
    panel.pos = Some([240., 180.]);
    panel.size = [300., 208.];
    let place = (panel.pos, panel.size);
    for (skin, level) in [("bae", "150"), ("adobe", "125"), ("bae", "auto")] {
        assert!(
            h.state_mut()
                .workspace
                .workbench()
                .switch_workspace("motion")
        );
        let mut prefs = (*store.current()).clone();
        prefs.set(SKIN, skin);
        prefs.set(INTERFACE_SIZE, level);
        store.set(prefs).unwrap();
        assert!(bae_ui::settings::apply_interface_size(&h.ctx, &store.current(), size).is_none());
        settle(&mut h);
        let work = &mut h.state_mut().workspace;
        assert!(work.workbench().switch_workspace(id));
        let state = work.state();
        let layout = &state.current[id];
        let back = bae_ui::dock::Layout::from_json(&layout.to_json()).unwrap();
        let window = &back.floating[0];
        assert_eq!((window.pos, window.size), place);
        let (saved, fixed) = bae_prefs::Preferences::from_json(&store.current().to_json());
        assert!(fixed.is_empty());
        assert_eq!(saved.str(SKIN), skin);
        assert_eq!(saved.str(INTERFACE_SIZE), level);
    }
}
