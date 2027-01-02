//! Markers: add, numbered comp markers, drag and snap, the marker dialog, timecode fields.

use super::*;

#[test]
fn add_marker_puts_a_layer_or_comp_marker_at_the_cti() {
    use crate::actions::ids;
    let mut h = H::new();
    let info = query::comp_info(&h.stage, &h.comp).unwrap();
    // The layer starts at 1 s: its markers are in layer time.
    let layer = h.layer.clone();
    h.run("layer.shift_time", json!({"layers": [layer], "delta": SEC}));
    h.session().lock().set_time(&info, Time::from_seconds(2.0));
    let mut tl = h.bars();
    // No layer selected: a comp marker.
    h.session().lock().selected_layers.clear();
    let r = h.action(&mut tl, Invocation::new(ids::ADD_MARKER));
    assert_eq!(r.invocations.len(), 1);
    h.apply(&r);
    let comp = h.comp.clone();
    assert_eq!(markers(&h, &comp).len(), 1);
    assert_eq!(markers(&h, &comp)[0].1, 2 * SEC);
    // The layer selected: a layer marker at layer time 1 s.
    h.session().lock().selected_layers = vec![layer.clone()];
    let r = h.action(&mut tl, Invocation::new(ids::ADD_MARKER));
    h.apply(&r);
    assert_eq!(markers(&h, &layer).len(), 1);
    assert_eq!(markers(&h, &layer)[0].1, SEC);
    h.undo();
    assert!(markers(&h, &layer).is_empty());
    // Delete All Markers (of the selected layers).
    h.apply(&h.action(&mut tl, Invocation::new(ids::ADD_MARKER)));
    let r = h.action(&mut tl, Invocation::new(ids::DELETE_ALL_MARKERS));
    h.apply(&r);
    assert!(markers(&h, &layer).is_empty());
    assert_eq!(markers(&h, &comp).len(), 1, "comp markers stay");
}

#[test]
fn numbered_comp_markers_set_move_and_go_to() {
    use crate::actions::ids;
    let mut h = H::new();
    let info = query::comp_info(&h.stage, &h.comp).unwrap();
    let comp = h.comp.clone();
    let mut tl = h.bars();
    let num = |n: i64| json!({ "number": n });
    // Shift+1 at 1 s: comp marker "1" (even with a layer selected).
    h.session().lock().set_time(&info, Time::from_seconds(1.0));
    let r = h.action(
        &mut tl,
        Invocation::with_params(ids::SET_COMP_MARKER, num(1)),
    );
    h.apply(&r);
    let m = markers(&h, &comp);
    assert_eq!(m.len(), 1);
    assert_eq!(m[0].1, SEC);
    let comment = |h: &H, p: &PrimPath| query::static_value(&h.stage.prim(p).unwrap(), "comment");
    assert_eq!(comment(&h, &m[0].0), Some(Value::String("1".into())));
    // Shift+1 again at 3 s moves it (one marker "1"); Shift+2 adds "2".
    h.session().lock().set_time(&info, Time::from_seconds(3.0));
    h.apply(&h.action(
        &mut tl,
        Invocation::with_params(ids::SET_COMP_MARKER, num(1)),
    ));
    h.session().lock().set_time(&info, Time::from_seconds(5.0));
    h.apply(&h.action(
        &mut tl,
        Invocation::with_params(ids::SET_COMP_MARKER, num(2)),
    ));
    let m = markers(&h, &comp);
    assert_eq!(
        m.iter().map(|(_, t)| *t).collect::<Vec<_>>(),
        vec![3 * SEC, 5 * SEC]
    );
    // 1 goes to marker "1"; a missing number does nothing.
    h.action(
        &mut tl,
        Invocation::with_params(ids::GO_TO_COMP_MARKER, num(1)),
    );
    assert_eq!(h.session().lock().time(&comp), Time(3 * SEC));
    h.action(
        &mut tl,
        Invocation::with_params(ids::GO_TO_COMP_MARKER, num(7)),
    );
    assert_eq!(h.session().lock().time(&comp), Time(3 * SEC));
    // Each set is one undo step.
    h.undo();
    assert_eq!(markers(&h, &comp).len(), 1);
    // The keys are bound: Shift+0–9 and 0–9 from the catalog.
    let works = |action: &str| {
        crate::catalog::keys()
            .iter()
            .filter(|k| k.action == action)
            .all(|k| k.status.works())
    };
    assert!(works(ids::SET_COMP_MARKER) && works(ids::GO_TO_COMP_MARKER));
}

#[test]
fn dragging_a_marker_moves_it_and_shift_snaps_to_the_cti() {
    let mut h = H::new();
    let info = query::comp_info(&h.stage, &h.comp).unwrap();
    let comp = h.comp.clone();
    let layer = h.layer.clone();
    h.run("layer.shift_time", json!({"layers": [layer], "delta": SEC}));
    let cm = path(&h.run("marker.add", json!({"owner": comp, "time": SEC}))["path"]);
    let lm = path(&h.run("marker.add", json!({"owner": layer, "comp_time": 2 * SEC}))["path"]);
    h.session().lock().set_time(&info, Time::from_seconds(4.0));
    let mut tl = h.bars();
    // Comp marker: Shift-drag to 3 pt right of the CTI lands on it.
    let from = marker_pos(&tl, &cm);
    let to = pos2(x_of(&tl, 4.0) + 3.0, from.y);
    let r = h.drag(&mut tl, from, to, Modifiers::SHIFT);
    assert_eq!(r.invocations.len(), 1);
    assert_eq!(r.invocations[0].id, "marker.move");
    h.apply(&r);
    assert_eq!(markers(&h, &comp)[0].1, 4 * SEC);
    h.undo();
    // Layer marker (layer time 1 s = comp 2 s): Shift-drag onto the CTI at 4 s,
    // layer time 3 s.
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let from = marker_pos(&tl, &lm);
    let to = pos2(x_of(&tl, 4.0) + 2.0, from.y);
    let r = h.drag(&mut tl, from, to, Modifiers::SHIFT);
    h.apply(&r);
    assert_eq!(markers(&h, &layer)[0].1, 3 * SEC);
}

/// The end of a marker with a duration is dragged by itself, a protected region's as well: the
/// marker stays where it is, and the end stops there (AE 26.2.1).
#[test]
fn the_end_of_a_marker_is_dragged_by_itself() {
    let mut h = H::new();
    let comp = h.comp.clone();
    let layer = h.layer.clone();
    h.run("layer.shift_time", json!({"layers": [layer], "delta": SEC}));
    let region =
        json!({"owner": comp, "time": 2 * SEC, "duration": 2 * SEC, "protected_region": true});
    let region = path(&h.run("marker.add", region)["path"]);
    let own = json!({"owner": layer, "comp_time": 6 * SEC, "duration": SEC});
    let own = path(&h.run("marker.add", own)["path"]);
    let long = |h: &H, m: &PrimPath| {
        let view = h.stage.prim(m).unwrap();
        let get = |a: &str| query::static_value(&view, a).and_then(|v| v.as_time());
        [get("time").unwrap().0, get("duration").unwrap().0]
    };
    let mut tl = h.bars();
    let tail = |tl: &TimelinePanel, m: &PrimPath| {
        let mut tails = tl.last_marker_tails.iter();
        tails.find(|(p, _)| p == m).expect("drawn").1
    };
    for (m, was, name) in [
        (&region, [2 * SEC, 2 * SEC], "the protected region"),
        (&own, [5 * SEC, SEC], "a layer's, in its own time"),
    ] {
        assert_eq!(long(&h, m), was, "{name}");
        let from = tail(&tl, m);
        let to = from + vec2(x_of(&tl, 1.0) - x_of(&tl, 0.0), 0.0);
        let r = h.drag(&mut tl, from, to, Modifiers::NONE);
        assert_eq!(r.invocations[0].id, "marker.edit", "{name}");
        h.apply(&r);
        assert_eq!(long(&h, m), [was[0], was[1] + SEC], "{name}");
        h.undo();
        assert_eq!(long(&h, m), was, "{name}");
        h.frame(&mut tl, Vec::new(), Modifiers::NONE);
        let to = from - vec2(x_of(&tl, 4.0) - x_of(&tl, 0.0), 0.0);
        let r = h.drag(&mut tl, from, to, Modifiers::NONE);
        h.apply(&r);
        assert_eq!(long(&h, m), [was[0], 0], "{name}");
        h.undo();
        h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    }
}

#[test]
fn shift_snaps_a_dragged_keyframe_to_a_marker() {
    let mut h = H::new();
    h.keys(ROT, &[(0.0, float(0.0)), (3.0, float(90.0))]);
    let comp = h.comp.clone();
    h.run("marker.add", json!({"owner": comp, "time": 2 * SEC}));
    let mut tl = h.bars();
    let k = h.key(ROT, 3.0);
    let from = bar_key(&tl, &k);
    let to = pos2(x_of(&tl, 2.0) + 3.0, from.y);
    let r = h.drag(&mut tl, from, to, Modifiers::SHIFT);
    h.apply(&r);
    assert_eq!(h.times(ROT), vec![0, 2 * SEC], "snapped to the comp marker");
}

#[test]
fn a_comp_marker_dragged_out_of_the_bin_lands_where_dropped() {
    let mut h = H::new();
    let mut tl = h.bars();
    let bin = tl.last_marker_bin.expect("marker bin drawn");
    let to = pos2(x_of(&tl, 2.0), bin.center().y);
    let r = h.drag(&mut tl, bin.center(), to, Modifiers::NONE);
    assert_eq!(r.invocations.len(), 1);
    assert_eq!(r.invocations[0].id, "marker.add");
    h.apply(&r);
    let comp = h.comp.clone();
    assert_eq!(markers(&h, &comp).len(), 1);
    let t = markers(&h, &comp)[0].1;
    assert!((t - 2 * SEC).abs() <= SEC / 30, "{t}");
}

#[test]
fn the_marker_dialog_edits_and_creates_markers() {
    use crate::actions::ids;
    let mut h = H::new();
    let comp = h.comp.clone();
    let m = path(&h.run("marker.add", json!({"owner": comp, "time": SEC}))["path"]);
    let mut tl = h.bars();
    // Double-click: the Composition Marker dialog.
    let p = marker_pos(&tl, &m);
    h.frame(&mut tl, vec![Event::PointerMoved(p)], Modifiers::NONE);
    for _ in 0..2 {
        h.frame(
            &mut tl,
            vec![button(p, true, Modifiers::NONE)],
            Modifiers::NONE,
        );
        h.frame(
            &mut tl,
            vec![button(p, false, Modifiers::NONE)],
            Modifiers::NONE,
        );
    }
    {
        let s = h.session();
        let mut s = s.lock();
        let Some(crate::timeline::KeyDialog::Marker(d)) = &mut s.key_dialog else {
            panic!("the marker dialog is open");
        };
        assert_eq!(d.time, Time(SEC));
        d.comment = "intro".into();
        d.duration = Time(SEC);
        d.label = 2;
    }
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let r = h.frame(&mut tl, vec![press(egui::Key::Enter)], Modifiers::NONE);
    assert_eq!(r.invocations.len(), 1);
    assert_eq!(r.invocations[0].id, "marker.edit");
    h.apply(&r);
    let v = |a: &str| query::static_value(&h.stage.prim(&m).unwrap(), a);
    assert_eq!(v("comment"), Some(Value::String("intro".into())));
    assert_eq!(v("duration"), Some(Value::Time(Time(SEC))));
    assert_eq!(v("label"), Some(Value::Int(2)));
    // Add Marker with Dialog on the selected layer: OK adds it with the fields.
    let layer = h.layer.clone();
    h.session().lock().selected_layers = vec![layer.clone()];
    h.action(&mut tl, Invocation::new(ids::ADD_MARKER_DIALOG));
    if let Some(crate::timeline::KeyDialog::Marker(d)) = &mut h.session().lock().key_dialog {
        d.comment = "hit".into();
    }
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let r = h.frame(&mut tl, vec![press(egui::Key::Enter)], Modifiers::NONE);
    assert_eq!(r.invocations[0].id, "marker.add");
    h.apply(&r);
    let lm = &markers(&h, &layer)[0].0;
    assert_eq!(
        query::static_value(&h.stage.prim(lm).unwrap(), "comment"),
        Some(Value::String("hit".into()))
    );
}

#[test]
fn timecode_fields_parse_timecode_and_frames() {
    let h = H::new();
    let info = query::comp_info(&h.stage, &h.comp).unwrap();
    let p = |s: &str| bae_ui::widgets::TimeFormat::timecode(info.frame_rate.as_f64()).parse(s);
    assert_eq!(p("0:00:01:00"), Some(30));
    assert_eq!(p("0;00;02;15"), Some(75));
    assert_eq!(p("1:10"), Some(40));
    assert_eq!(p("45"), Some(45));
    assert_eq!(p("x"), None);
}

/// Layer ▸ Markers ▸ Lock Markers toggles the selected layers' lock; the
/// Responsive Design — Time items add protected-region comp markers.
#[test]
fn lock_markers_and_responsive_design_markers() {
    use crate::actions::ids;
    let mut h = H::new();
    let comp = h.comp.clone();
    let layer = h.layer.clone();
    let info = query::comp_info(&h.stage, &comp).unwrap();
    let mut tl = h.bars();
    let run = |h: &mut H, tl: &mut TimelinePanel, id: &str| {
        let r = h.action(tl, Invocation::new(id));
        h.apply(&r);
    };
    h.session().lock().selected_layers = vec![layer.clone()];
    run(&mut h, &mut tl, ids::LOCK_MARKERS);
    assert!(bae_motion::markers::markers_locked(&h.stage, &layer));
    run(&mut h, &mut tl, ids::LOCK_MARKERS);
    assert!(!bae_motion::markers::markers_locked(&h.stage, &layer));
    // Intro: comp start to the CTI (2 s), protected.
    h.session().lock().set_time(&info, Time::from_seconds(2.0));
    run(&mut h, &mut tl, ids::CREATE_INTRO);
    run(&mut h, &mut tl, ids::CREATE_OUTRO);
    let markers = bae_motion::markers::markers_of(&h.stage, &comp);
    assert_eq!(markers.len(), 2);
    let get = |m: &PrimPath, a: &str| h.stage.prim(m).and_then(|v| query::static_value(&v, a));
    let (intro, outro) = (&markers[0].0, &markers[1].0);
    assert_eq!(markers[0].1, Time::ZERO);
    assert_eq!(
        get(intro, "duration"),
        Some(Value::Time(Time::from_seconds(2.0)))
    );
    assert_eq!(get(intro, "protected_region"), Some(Value::Bool(true)));
    assert_eq!(markers[1].1, Time::from_seconds(2.0));
    assert_eq!(
        get(outro, "duration"),
        Some(Value::Time(info.duration - Time::from_seconds(2.0)))
    );
}

/// Check the actual shapes, including the last fill behind each comment.
#[test]
fn layer_marker_text_clears_the_duration_band_and_contrasts_with_the_bar() {
    use crate::timeline::markers::contrasting_ink;
    use bae_ui::theme::{self, Appearance};
    let mut h = H::new();
    h.run(
        "marker.add",
        json!({
            "owner": h.layer, "time": SEC, "duration": 3 * SEC, "comment": "Review"
        }),
    );
    let mut tl = h.bars();
    // Exercise both the muted and the selected version of every label.
    for label in 0..=16 {
        h.run(
            "attr.set",
            json!({"path": h.layer, "attr": "label", "value": {"type": "int", "value": label}}),
        );
        for selected in [true, false] {
            h.session().lock().selected_layers = if selected {
                vec![h.layer.clone()]
            } else {
                vec![]
            };
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(h.width, 800.))),
                ..Default::default()
            };
            let id = PanelId::new("timeline");
            let mut out = h.ctx.run_ui(raw, |ui| {
                let mut requests = PanelRequests::default();
                let mut cx = PanelContext::new(
                    &id,
                    "timeline",
                    &h.stage,
                    &h.author,
                    &h.resources,
                    &mut requests,
                );
                tl.ui(ui, &mut cx);
            });
            out.textures_delta.clear();
            let text = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == "Review" => Some(t),
                    _ => None,
                })
                .expect("visible layer marker");
            let ink = text.override_text_color.unwrap_or(text.fallback_color);
            let back = theme::lerp(
                theme::layer_bar_color(label, selected),
                egui::Color32::WHITE,
                0.5,
            );
            assert_eq!(
                ink,
                contrasting_ink(theme::adjust(back, theme::appearance()))
            );
            for appearance in [Appearance::Darkest, Appearance::Dark, Appearance::Light] {
                // A lightened label may enter the gray ramp. Re-evaluate the
                // ink on the displayed plate, as when a user changes theme.
                let shown = theme::adjust(back, appearance);
                let ratio = bae_ui::skin::contrast(
                    theme::adjust_text(contrasting_ink(shown), appearance, false),
                    shown,
                );
                assert!(
                    ratio >= 4.5,
                    "label {label}, selected {selected}, {appearance:?}: {ratio}"
                );
            }
            let at = text.pos + 0.5 * text.galley.size();
            let behind = out.shapes.iter().rev().find_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.rect.contains(at) && r.fill.a() > 0 => Some(r.fill),
                _ => None,
            });
            assert_eq!(behind, Some(back), "duration line runs through the letters");
        }
    }
}

#[test]
fn marker_head_caption_and_tail_follow_the_drag_before_release() {
    for mode in ["head", "tail", "move", "slip", "in", "out"] {
        let mut h = H::new();
        let comp = h.comp.clone();
        let inner = path(&h.run("comp.create", json!({"width":64,"height":64,"fps":30}))["path"]);
        h.session().lock().open_comp(&comp);
        h.layer = path(
            &h.run(
                "layer.create",
                json!({"comp":comp,"kind":"pre_comp","source":inner}),
            )["path"],
        );
        h.run(
            "layer.trim",
            json!({"layers":[h.layer],"in_point":2*SEC,"out_point":7*SEC}),
        );
        let marker = path(
            &h.run(
                "marker.add",
                json!({
                    "owner":h.layer,"time":3*SEC,"duration":2*SEC,"comment":"Cue"
                }),
            )["path"],
        );
        h.painted_text = Some(Vec::new());
        let mut tl = h.bars();
        let tail = |tl: &TimelinePanel| {
            tl.last_marker_tails
                .iter()
                .find(|r| r.0 == marker)
                .unwrap()
                .1
        };
        let caption = |h: &H| {
            h.painted_text
                .as_ref()
                .unwrap()
                .iter()
                .find(|r| r.0 == "Cue")
                .unwrap()
                .1
                .left()
        };
        let positions =
            |h: &H, tl: &TimelinePanel| [marker_pos(tl, &marker).x, caption(h), tail(tl).x];
        let initial = positions(&h, &tl);
        let b = bar_rect(&tl, &h.layer);
        let from = match mode {
            "head" => marker_pos(&tl, &marker),
            "tail" => tail(&tl),
            "move" => b.center(),
            "slip" => pos2(x_of(&tl, 8.), b.center().y),
            "in" => b.left_center() + vec2(1., 0.),
            _ => b.right_center() - vec2(1., 0.),
        };
        let dx = x_of(&tl, 2.) - x_of(&tl, 1.);
        let to = from + vec2(dx, 0.);
        let m = Modifiers::NONE;
        h.frame(&mut tl, vec![Event::PointerMoved(from)], m);
        h.frame(&mut tl, vec![button(from, true, m)], m);
        if matches!(mode, "move" | "slip") {
            // The bar's own drag begins after crossing the click threshold.
            h.frame(&mut tl, vec![Event::PointerMoved(from.lerp(to, 0.2))], m);
        }
        for p in [from.lerp(to, 0.5), to] {
            let r = h.frame(&mut tl, vec![Event::PointerMoved(p)], m);
            assert!(r.invocations.is_empty());
            let actual = positions(&h, &tl);
            let d = p.x - from.x;
            let expected = match mode {
                "in" | "out" => [0.; 3],
                "tail" => [0., 0., d],
                _ => [d; 3],
            };
            for j in 0..3 {
                assert!(
                    (actual[j] - initial[j] - expected[j]).abs() <= 1.,
                    "{mode} {actual:?}"
                );
            }
        }
        let preview = positions(&h, &tl);
        let r = h.frame(&mut tl, vec![button(to, false, m)], m);
        assert_eq!(r.invocations.len(), 1, "{mode}");
        h.apply(&r);
        h.frame(&mut tl, vec![], m);
        let final_pos = positions(&h, &tl);
        assert_eq!(final_pos, preview, "{mode}");
        h.undo();
        h.frame(&mut tl, vec![], m);
        assert_eq!(positions(&h, &tl), initial);
    }
}

#[test]
fn live_bar_moves_stretched_markers_once_in_comp_time() {
    for stretch in [100, 200] {
        let mut h = H::new();
        let layer = h.layer.clone();
        if stretch != 100 {
            h.run(
                "layer.time_stretch",
                json!({"layers":[layer],"stretch":stretch}),
            );
        }
        let marker = path(
            &h.run(
                "marker.add",
                json!({
                    "owner":layer,"time":2*SEC,"duration":SEC,
                }),
            )["path"],
        );
        let mut tl = h.bars();
        tl.display.live = true;
        let x = |tl: &TimelinePanel| marker_pos(tl, &marker).x;
        let before = x(&tl);
        let source = Time(2 * SEC);
        let first = query::layer_timing(&h.stage, &layer).comp_time(source);
        assert_eq!(first, Time(2 * SEC * stretch / 100));
        let m = Modifiers::NONE;
        let a = pos2(x_of(&tl, 7.), bar_rect(&tl, &layer).center().y);
        let b = pos2(x_of(&tl, 8.), a.y);
        h.frame(&mut tl, vec![Event::PointerMoved(a)], m);
        h.frame(&mut tl, vec![button(a, true, m)], m);
        for at in [a.lerp(b, 0.5), b, b] {
            let r = h.frame(&mut tl, vec![Event::PointerMoved(at)], m);
            assert!(r.invocations.is_empty());
        }
        let mut eval = bae_anim::Evaluator::new();
        eval.set_overrides(h.session().lock().live_overrides(&h.stage));
        let comp = eval.evaluate_comp(&h.stage, &h.comp, first).unwrap();
        let shown = comp.layer(&layer).unwrap().timing.comp_time(source);
        assert_eq!(shown, first + Time(SEC));
        assert_eq!(x(&tl), tl.last_axis.unwrap().x(shown));
        let held = x(&tl);
        let r = h.frame(&mut tl, vec![button(b, false, m)], m);
        h.apply(&r);
        h.frame(&mut tl, vec![], m);
        assert_eq!(x(&tl), held);
        h.undo();
        h.frame(&mut tl, vec![], m);
        assert_eq!(x(&tl), before);
    }
}

#[test]
fn point_marker_shortcuts_delete() {
    point_marker_gesture(false);
}

#[test]
fn point_marker_shortcuts_extend() {
    point_marker_gesture(true);
}

fn point_marker_gesture(extend: bool) {
    let mut h = H::new();
    let comp = h.comp.clone();
    let layer = h.layer.clone();
    h.run("layer.shift_time", json!({"layers":[layer],"delta":SEC}));
    let cm = path(&h.run("marker.add", json!({"owner":comp,"time":SEC}))["path"]);
    let lm = path(&h.run("marker.add", json!({"owner":layer,"comp_time":2*SEC}))["path"]);
    let mut tl = h.bars();
    let selected = h.session().lock().selected_layers.clone();
    for m in [&cm, &lm] {
        let from = marker_pos(&tl, m);
        if extend {
            let to = from + vec2(x_of(&tl, 1.) - x_of(&tl, 0.), 0.);
            let r = h.drag(&mut tl, from, to, Modifiers::ALT);
            h.apply(&r);
            let view = h.stage.prim(m).unwrap();
            assert_eq!(
                query::static_value(&view, "time"),
                Some(Value::Time(Time(SEC)))
            );
            assert_eq!(
                query::static_value(&view, "duration"),
                Some(Value::Time(Time(SEC)))
            );
        } else {
            let r = h.click(&mut tl, from, Modifiers::COMMAND);
            h.apply(&r);
            assert!(h.stage.prim(m).is_none());
        }
        assert_eq!(h.session().lock().selected_layers, selected);
        h.undo();
        assert!(h.stage.prim(m).is_some());
        h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    }
}

#[test]
fn point_marker_shortcuts_respect_locked_markers() {
    let mut h = H::new();
    let comp = h.comp.clone();
    let marker = path(&h.run("marker.add", json!({"owner":comp,"time":SEC}))["path"]);
    h.run("marker.lock", json!({"owners":[comp],"locked":true}));
    let mut tl = h.bars();
    let from = marker_pos(&tl, &marker);
    assert!(
        h.click(&mut tl, from, Modifiers::COMMAND)
            .invocations
            .is_empty()
    );
    assert!(
        h.drag(&mut tl, from, from + vec2(60., 0.), Modifiers::ALT)
            .invocations
            .is_empty()
    );
}

#[test]
fn classic_layer_marker_fits_the_bar_at_the_current_zoom_and_keeps_its_hit() {
    use bae_ui::theme;
    let mut h = H::new();
    let comp = h.comp.clone();
    let inner = path(&h.run("comp.create", json!({"width":64,"height":64,"fps":30}))["path"]);
    h.session().lock().open_comp(&comp);
    h.layer = path(
        &h.run(
            "layer.create",
            json!({"comp":comp,"kind":"pre_comp","source":inner}),
        )["path"],
    );
    h.run("layer.trim", json!({"layers":[h.layer],"out_point":SEC/10}));
    let marker = path(
        &h.run(
            "marker.add",
            json!({"owner":h.layer,"time":SEC/30,"comment":"Cut"}),
        )["path"],
    );
    h.painted_text = Some(Vec::new());
    let mut tl = h.bars();
    let caption = |h: &H| {
        h.painted_text
            .as_ref()
            .unwrap()
            .iter()
            .find(|t| t.0 == "Cut")
            .map(|t| t.1)
    };
    let grain = |h: &H, tl: &TimelinePanel| {
        let bar = bar_rect(tl, &h.layer);
        h.painted_shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Mesh(mesh) if mesh.calc_bounds() == bar && mesh.texture_id != egui::TextureId::default()))
    };
    assert!(caption(&h).is_none());
    assert!(grain(&h, &tl));
    let before = marker_pos(&tl, &marker);
    let mut style = theme::skin_style();
    style.custom = true;
    theme::with_skin_style(style, || {
        h.frame(&mut tl, vec![], Modifiers::NONE);
        assert!(caption(&h).is_some());
        assert!(!grain(&h, &tl));
        assert_eq!(marker_pos(&tl, &marker), before);
    });
    let info = query::comp_info(&h.stage, &comp).unwrap();
    for (frames, visible) in [(150, false), (15, true), (300, false)] {
        tl.zoom = super::super::zoom_showing(&info, Time(frames * SEC / 30));
        h.frame(&mut tl, vec![], Modifiers::NONE);
        let bar = bar_rect(&tl, &h.layer);
        let head = marker_pos(&tl, &marker);
        assert!(bar.contains(head));
        assert_eq!(caption(&h).is_some(), visible, "{frames} {bar:?}");
        if let Some(text) = caption(&h) {
            assert!(text.left() > head.x && text.right() <= bar.right());
        }
    }
}

#[test]
fn classic_layer_marker_stops_before_a_neighbour_or_duration_tail() {
    let mut h = H::new();
    let layer = h.layer.clone();
    for (time, duration, comment) in [
        (SEC, 0, "Before"),
        (SEC + SEC / 30, 0, "After"),
        (4 * SEC, SEC / 30, "Brief"),
    ] {
        h.run(
            "marker.add",
            json!({"owner":layer,"time":time,"duration":duration,"comment":comment}),
        );
    }
    h.run(
        "marker.add",
        json!({"owner":h.comp,"time":4*SEC,"duration":SEC/30,"comment":"Ruler"}),
    );
    h.painted_text = Some(Vec::new());
    let tl = h.bars();
    let has = |name: &str| h.painted_text.as_ref().unwrap().iter().any(|t| t.0 == name);
    assert!(!has("Before") && !has("Brief"));
    assert!(has("After") && has("Ruler"));
    assert_eq!(tl.last_markers.len(), 4);
}
