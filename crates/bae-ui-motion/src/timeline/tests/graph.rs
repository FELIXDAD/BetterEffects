//! Graph Editor: value and speed graphs, key and handle drags, the transform box, snapping, its bottom buttons and frame cost.

use super::*;
use crate::graph::BOX_GRIP_HALF;

#[test]
fn shift_f3_and_the_switch_toggle_the_graph_editor() {
    let mut h = H::new();
    let mut tl = TimelinePanel::default();
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    h.action(&mut tl, Invocation::new(crate::actions::ids::GRAPH_EDITOR));
    assert!(h.session().lock().graph_editor);
    h.action(&mut tl, Invocation::new(crate::actions::ids::GRAPH_EDITOR));
    assert!(!h.session().lock().graph_editor);
    // Shift+F3 is the AE shortcut.
    let b = crate::actions::bindings();
    assert!(b.bindings.iter().any(
        |x| x.action == crate::actions::ids::GRAPH_EDITOR && x.chord.to_string().contains("F3")
    ));
    // The comp switch in the timeline header (right end of the outline).
    let sw = pos2(tl.last_axis.unwrap().left - 2.0 - 14.0, 17.0);
    h.click(&mut tl, sw, Modifiers::NONE);
    assert!(h.session().lock().graph_editor);
    // The graph and its button bar are visible on the release frame.
    assert!(!tl.graph_editor().last.buttons.is_empty());
}

#[test]
fn value_graph_key_drag_changes_time_and_value_in_one_undo_step() {
    let mut h = H::new();
    h.keys(ROT, &[(0.0, float(0.0)), (1.0, float(90.0))]);
    let mut tl = h.graph();
    let k = h.key(ROT, 1.0);
    let from = key_pos(&mut tl, &k, 0);
    let va = vaxis(&mut tl, ROT);
    let to = pos2(x_of(&tl, 1.5), va.y(120.0));
    let r = h.drag(&mut tl, from, to, Modifiers::NONE);
    assert_eq!(r.invocations.len(), 1, "{:?}", r.invocations);
    assert_eq!(r.invocations[0].id, "key.edit");
    h.apply(&r);
    let spec = h.spec(ROT);
    let times: Vec<i64> = spec.keyframes.keys().map(|t| t.0).collect();
    assert_eq!(times, vec![0, SEC * 3 / 2], "dragged to 1.5 s, on a frame");
    let v = spec.keyframes[&Time(SEC * 3 / 2)].value.as_f64().unwrap();
    assert!((v - 120.0).abs() < va.per_point() * 2.0, "{v}");
    // The selection follows the key.
    assert_eq!(h.session().lock().selected_keys, vec![h.key(ROT, 1.5)]);
    h.undo();
    let spec = h.spec(ROT);
    assert_eq!(spec.keyframes[&Time(SEC)].value, Value::Float(90.0));
    assert_eq!(spec.keyframes.len(), 2);
}

mod paths;
mod remap;

/// AE has no keyframe above an Opacity of 100 %.
#[test]
fn a_dragged_key_stays_within_the_range_of_its_property() {
    const OPACITY: &str = "transform:opacity";
    let mut h = H::new();
    h.keys(OPACITY, &[(0.0, float(0.0)), (1.0, float(90.0))]);
    let mut tl = h.graph();
    let from = key_pos(&mut tl, &h.key(OPACITY, 1.0), 0);
    let to = pos2(from.x, vaxis(&mut tl, OPACITY).y(130.0));
    let r = h.drag(&mut tl, from, to, Modifiers::NONE);
    h.apply(&r);
    let spec = h.spec(OPACITY);
    assert_eq!(spec.keyframes[&Time(SEC)].value, Value::Float(100.0));
}

#[test]
fn shift_constrains_a_key_drag_to_one_axis() {
    let mut h = H::new();
    h.keys(ROT, &[(0.0, float(0.0)), (1.0, float(90.0))]);
    let mut tl = h.graph();
    let k = h.key(ROT, 1.0);
    let from = key_pos(&mut tl, &k, 0);
    let shift = Modifiers {
        shift: true,
        ..Modifiers::NONE
    };
    // Mostly vertical: time stays.
    let r = h.drag(&mut tl, from, from + vec2(4.0, -60.0), shift);
    h.apply(&r);
    let spec = h.spec(ROT);
    let k1 = &spec.keyframes[&Time(SEC)];
    assert!(k1.value.as_f64().unwrap() > 90.0);
}

#[test]
fn value_graph_handle_drag_sets_speed_and_influence() {
    let mut h = H::new();
    h.keys(ROT, &[(0.0, float(0.0)), (1.0, float(90.0))]);
    let (k0, k1) = (h.key(ROT, 0.0), h.key(ROT, 1.0));
    h.run("key.ease", json!({"keys": [k0, k1]}));
    h.session().lock().selected_keys = vec![k0.clone()];
    let mut tl = h.graph();
    let from = handle_pos(&mut tl, &k0, true);
    let va = vaxis(&mut tl, ROT);
    // Out handle of the first key to (0.5 s, 45°): influence 50 %, speed 90 °/s.
    let to = pos2(x_of(&tl, 0.5), va.y(45.0));
    let r = h.drag(&mut tl, from, to, Modifiers::NONE);
    assert_eq!(r.invocations[0].id, "key.edit");
    h.apply(&r);
    let k = h.spec(ROT).keyframes[&Time::ZERO].clone();
    let e = k.ease_out[0];
    assert!((e.influence - 50.0).abs() < 0.5, "{e:?}");
    assert!((e.speed - 90.0).abs() < 1.5, "{e:?}");
    assert_eq!(k.interp_out, Interpolation::Bezier);
    h.undo();
    let e = h.spec(ROT).keyframes[&Time::ZERO].ease_out[0];
    assert_eq!(e.speed, 0.0);
}

#[test]
fn alt_drag_splits_a_continuous_handle() {
    let mut h = H::new();
    h.keys(
        ROT,
        &[(0.0, float(0.0)), (1.0, float(90.0)), (2.0, float(0.0))],
    );
    let keys = vec![h.key(ROT, 0.0), h.key(ROT, 1.0), h.key(ROT, 2.0)];
    h.run("key.ease", json!({ "keys": keys }));
    let mid = h.key(ROT, 1.0);
    h.session().lock().selected_keys = vec![mid.clone()];
    let mut tl = h.graph();
    let va = vaxis(&mut tl, ROT);
    // Plain drag: a continuous key keeps both sides at the same speed.
    let from = handle_pos(&mut tl, &mid, true);
    let r = h.drag(
        &mut tl,
        from,
        pos2(from.x, va.y(90.0 + 30.0)),
        Modifiers::NONE,
    );
    h.apply(&r);
    let k = h.spec(ROT).keyframes[&Time(SEC)].clone();
    assert!(k.ease_out[0].speed > 1.0);
    assert!((k.ease_in[0].speed - k.ease_out[0].speed).abs() < 1e-9);
    assert!(k.flags.temporal_continuous);
    h.undo();
    // Alt drag: only the dragged side changes and the key is no longer continuous.
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let from = handle_pos(&mut tl, &mid, true);
    let r = h.drag(&mut tl, from, pos2(from.x, va.y(90.0 + 30.0)), alt());
    h.apply(&r);
    let k = h.spec(ROT).keyframes[&Time(SEC)].clone();
    assert!(k.ease_out[0].speed > 1.0);
    assert_eq!(k.ease_in[0].speed, 0.0);
    assert!(!k.flags.temporal_continuous);
}

#[test]
fn shift_keeps_a_value_graph_handle_level() {
    let mut h = H::new();
    h.keys(ROT, &[(0.0, float(0.0)), (1.0, float(90.0))]);
    let (k0, k1) = (h.key(ROT, 0.0), h.key(ROT, 1.0));
    h.run("key.ease", json!({"keys": [k0, k1]}));
    h.session().lock().selected_keys = vec![k0.clone()];
    let mut tl = h.graph();
    let va = vaxis(&mut tl, ROT);
    let to = pos2(x_of(&tl, 0.5), va.y(60.0));
    // Plain: the handle follows the pointer (60° over 0.5 s = 120 °/s).
    let from = handle_pos(&mut tl, &k0, true);
    let r = h.drag(&mut tl, from, to, Modifiers::NONE);
    h.apply(&r);
    let e = h.spec(ROT).keyframes[&Time::ZERO].ease_out[0];
    assert!((e.speed - 120.0).abs() < 2.0, "{e:?}");
    h.undo();
    // Shift: level (speed 0), only the influence follows.
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let from = handle_pos(&mut tl, &k0, true);
    let r = h.drag(&mut tl, from, to, Modifiers::SHIFT);
    h.apply(&r);
    let e = h.spec(ROT).keyframes[&Time::ZERO].ease_out[0];
    assert_eq!(e.speed, 0.0, "{e:?}");
    assert!((e.influence - 50.0).abs() < 0.5, "{e:?}");
    h.undo();
    assert!((h.spec(ROT).keyframes[&Time::ZERO].ease_out[0].influence - 33.33).abs() < 0.1);
}

#[test]
fn speed_graph_handle_snaps_to_zero_speed() {
    let mut h = H::new();
    h.keys(POS, &[(0.0, vec3(0.0, 0.0)), (1.0, vec3(600.0, 0.0))]);
    let (k0, k1) = (h.key(POS, 0.0), h.key(POS, 1.0));
    h.run("key.ease", json!({"keys": [k0, k1]}));
    h.session().lock().selected_keys = vec![k0.clone()];
    let mut tl = h.graph();
    // A non-zero speed first.
    let va = vaxis(&mut tl, POS);
    let from = handle_pos(&mut tl, &k0, true);
    let to = pos2(x_of(&tl, 0.5), va.y(400.0));
    let r = h.drag(&mut tl, from, to, Modifiers::NONE);
    h.apply(&r);
    // Snap on: 5 pt above the 0 line lands on 0.
    tl.graph_editor().settings.snap = true;
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let va = vaxis(&mut tl, POS);
    let from = handle_pos(&mut tl, &k0, true);
    let to = pos2(x_of(&tl, 0.5), va.y(0.0) - 5.0);
    let r = h.drag(&mut tl, from, to, Modifiers::NONE);
    h.apply(&r);
    assert_eq!(h.spec(POS).keyframes[&Time::ZERO].ease_out[0].speed, 0.0);
    h.undo();
    // Cmd/Ctrl turns snapping off for the drag.
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let from = handle_pos(&mut tl, &k0, true);
    let r = h.drag(&mut tl, from, to, cmd());
    h.apply(&r);
    assert!(h.spec(POS).keyframes[&Time::ZERO].ease_out[0].speed > 0.0);
}

/// AE 26.2.1: one continuous drag down through zero and back up. Both
/// endpoints are selected for the handle, the last one at zero speed.
/// Measure displayed pixels as well as the unrounded speed in the preview.
#[test]
fn rotation_speed_snap_with_the_other_selected_key_at_zero() {
    let offsets: [i32; 30] = [
        20, 14, 12, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1, 0, -1, -3, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 12,
        14, 20,
    ];
    let mut differences = Vec::new();
    for (snap, handle) in [(true, true), (true, false), (false, true), (false, false)] {
        let mut h = H::new();
        h.run("comp.set_settings", json!({"comp":h.comp, "fps":25}));
        h.keys(ROT, &[(1., float(0.)), (4., float(300.))]);
        let keys = [h.key(ROT, 1.), h.key(ROT, 4.)];
        h.run("key.ease", json!({"keys":keys}));
        h.run(
            "key.edit",
            json!({"edits":[{
                "key": keys[0], "ease_out":[{"speed":200., "influence":100./3.}]
            }]}),
        );
        let selection = if snap && !handle {
            &keys[..1]
        } else {
            &keys[..]
        };
        h.session().lock().selected_keys = selection.to_vec();
        let mut tl = h.graph();
        tl.graph_editor().settings.graph_type = crate::graph::GraphType::Speed;
        tl.graph_editor().settings.snap = snap;
        h.frame(&mut tl, vec![], Modifiers::NONE);
        let va = vaxis(&mut tl, ROT);
        let zero = va.y(0.);
        let from = if handle {
            handle_pos(&mut tl, &keys[0], true)
        } else {
            key_pos(&mut tl, &keys[0], 0)
        };
        assert!((from.y - va.y(200.)).abs() < 0.1);
        assert!((key_pos(&mut tl, &keys[1], 0).y - zero).abs() < 0.1);
        h.frame(&mut tl, vec![Event::PointerMoved(from)], Modifiers::NONE);
        h.frame(
            &mut tl,
            vec![button(from, true, Modifiers::NONE)],
            Modifiers::NONE,
        );
        let move_to = |h: &mut H, tl: &mut TimelinePanel, y| {
            h.frame(
                tl,
                vec![Event::PointerMoved(pos2(from.x, y))],
                Modifiers::NONE,
            )
        };
        move_to(&mut h, &mut tl, from.y + 15.);
        for offset in offsets {
            let at = zero.round() - offset as f32;
            assert!(move_to(&mut h, &mut tl, at).invocations.is_empty());
            let session = h.session();
            let s = session.lock();
            assert_eq!(s.selected_keys, selection);
            let preview = s
                .key_preview
                .as_ref()
                .expect("held drag")
                .specs
                .first()
                .unwrap();
            let frames = &preview.spec.keyframes;
            assert_eq!(frames[&keys[1].time].ease_in[0].speed, 0.);
            let speed = frames[&keys[0].time].ease_out[0].speed;
            let shown = zero.round() - handle_pos(&mut tl, &keys[0], true).y.round();
            let snapped = snap && handle && offset.abs() < 8;
            let want = if snapped { 0. } else { offset as f32 };
            if shown != want || (snapped && speed != 0.) {
                differences.push((snap, handle, zero, offset, shown, speed, want));
            }
        }
        let release = pos2(from.x, zero.round() - 20.);
        let r = h.frame(
            &mut tl,
            vec![button(release, false, Modifiers::NONE)],
            Modifiers::NONE,
        );
        assert_eq!(r.invocations.len(), 1);
    }
    assert!(
        differences.is_empty(),
        "snap, handle, zero, offset, shown, speed, AE: {differences:?}"
    );
}

#[test]
fn dragging_one_handle_moves_the_handles_of_all_selected_keys() {
    let mut h = H::new();
    const OPACITY: &str = "transform:opacity";
    h.keys(ROT, &[(0.0, float(0.0)), (1.0, float(90.0))]);
    h.keys(OPACITY, &[(0.0, float(100.0)), (2.0, float(0.0))]);
    let rot = [h.key(ROT, 0.0), h.key(ROT, 1.0)];
    let op = [h.key(OPACITY, 0.0), h.key(OPACITY, 2.0)];
    h.run("key.ease", json!({"keys": [rot[0], rot[1], op[0], op[1]]}));
    h.session().lock().selected_keys = vec![rot[0].clone(), op[0].clone()];
    let mut tl = h.graph();
    let va = vaxis(&mut tl, ROT);
    let from = handle_pos(&mut tl, &rot[0], true);
    // Rotation's out handle to (0.5 s, 45°): influence 50 %, speed 90 °/s, which is
    // the segment's average speed. Opacity follows: 50 %, its own average speed.
    let to = pos2(x_of(&tl, 0.5), va.y(45.0));
    let r = h.drag(&mut tl, from, to, Modifiers::NONE);
    assert_eq!(r.invocations.len(), 1, "one command, one undo step");
    h.apply(&r);
    let e = h.spec(ROT).keyframes[&Time::ZERO].ease_out[0];
    assert!((e.influence - 50.0).abs() < 0.5, "{e:?}");
    assert!((e.speed - 90.0).abs() < 1.5, "{e:?}");
    let e = h.spec(OPACITY).keyframes[&Time::ZERO].ease_out[0];
    assert!((e.influence - 50.0).abs() < 0.5, "{e:?}");
    assert!((e.speed + 50.0).abs() < 1.0, "{e:?}");
    // The unselected keys keep their eases.
    let e = h.spec(OPACITY).keyframes[&Time(2 * SEC)].ease_in[0];
    assert!((e.influence - 33.33).abs() < 0.1, "{e:?}");
    h.undo();
    for attr in [ROT, OPACITY] {
        let e = h.spec(attr).keyframes[&Time::ZERO].ease_out[0];
        assert!(
            (e.influence - 33.33).abs() < 0.1 && e.speed == 0.0,
            "{attr}: {e:?}"
        );
    }
}

#[test]
fn speed_graph_handle_drag_on_position() {
    let mut h = H::new();
    h.keys(POS, &[(0.0, vec3(0.0, 0.0)), (1.0, vec3(600.0, 0.0))]);
    let (k0, k1) = (h.key(POS, 0.0), h.key(POS, 1.0));
    h.run("key.ease", json!({"keys": [k0, k1]}));
    h.session().lock().selected_keys = vec![k0.clone()];
    let mut tl = h.graph();
    // Auto-Select Graph Type: Position is a speed graph.
    let from = handle_pos(&mut tl, &k0, true);
    let va = vaxis(&mut tl, POS);
    let to = pos2(x_of(&tl, 0.5), va.y(400.0));
    let r = h.drag(&mut tl, from, to, Modifiers::NONE);
    h.apply(&r);
    let e = h.spec(POS).keyframes[&Time::ZERO].ease_out[0];
    assert!((e.influence - 50.0).abs() < 0.5, "{e:?}");
    assert!((e.speed - 400.0).abs() < va.per_point() * 2.0, "{e:?}");
    // Edit Value Graph: Position shows X / Y curves, no handles.
    tl.graph_editor().settings.graph_type = crate::graph::GraphType::Value;
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    assert!(tl.graph_editor().last.handles.is_empty());
    let ys: Vec<usize> = tl
        .graph_editor()
        .last
        .keys
        .iter()
        .filter(|(k, _, _)| *k == k0)
        .map(|(_, d, _)| *d)
        .collect();
    assert_eq!(ys, vec![0, 1], "X and Y of a 2D layer");
}

#[test]
fn transform_box_scales_times_about_the_opposite_edge() {
    let mut h = H::new();
    h.keys(
        ROT,
        &[(0.0, float(0.0)), (1.0, float(90.0)), (2.0, float(45.0))],
    );
    let keys = vec![h.key(ROT, 0.0), h.key(ROT, 1.0), h.key(ROT, 2.0)];
    h.session().lock().selected_keys = keys.clone();
    let mut tl = h.graph();
    let b = tl
        .graph_editor()
        .last
        .selection_box
        .expect("box around 3 keys");
    // Right edge of the grip: double the width.
    let handle = pos2(b.right() + BOX_GRIP_HALF, b.center().y);
    let r = h.drag(
        &mut tl,
        handle,
        handle + vec2(b.width(), 0.0),
        Modifiers::NONE,
    );
    h.apply(&r);
    let times: Vec<i64> = h.spec(ROT).keyframes.keys().map(|t| t.0).collect();
    assert_eq!(times, vec![0, 2 * SEC, 4 * SEC]);
    h.undo();
    let times: Vec<i64> = h.spec(ROT).keyframes.keys().map(|t| t.0).collect();
    assert_eq!(times, vec![0, SEC, 2 * SEC]);
}

#[test]
fn snap_puts_a_dragged_key_on_the_cti() {
    let mut h = H::new();
    h.keys(ROT, &[(0.0, float(0.0)), (2.0, float(90.0))]);
    let info = query::comp_info(&h.stage, &h.comp).unwrap();
    h.session().lock().set_time(&info, Time::from_seconds(1.0));
    let mut tl = h.graph();
    {
        let s = &mut tl.graph_editor().settings;
        s.allow_between_frames = true;
        s.snap = true;
    }
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let k = h.key(ROT, 2.0);
    let from = key_pos(&mut tl, &k, 0);
    let to = pos2(x_of(&tl, 1.0) + 3.0, from.y);
    let r = h.drag(&mut tl, from, to, Modifiers::NONE);
    h.apply(&r);
    let times: Vec<i64> = h.spec(ROT).keyframes.keys().map(|t| t.0).collect();
    assert_eq!(times, vec![0, SEC], "snapped to the CTI");
    h.undo();
    // Without Snap (and between frames allowed) it lands 3 pt off.
    tl.graph_editor().settings.snap = false;
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let from = key_pos(&mut tl, &k, 0);
    let r = h.drag(&mut tl, from, to, Modifiers::NONE);
    h.apply(&r);
    let times: Vec<i64> = h.spec(ROT).keyframes.keys().map(|t| t.0).collect();
    assert!(times[1] > SEC, "{times:?}");
}

#[test]
fn cmd_click_toggles_linear_and_auto_bezier() {
    let mut h = H::new();
    h.keys(
        ROT,
        &[(0.0, float(0.0)), (1.0, float(90.0)), (2.0, float(0.0))],
    );
    let mut tl = h.graph();
    let k = h.key(ROT, 1.0);
    let p = key_pos(&mut tl, &k, 0);
    let r = h.click(&mut tl, p, cmd());
    assert_eq!(r.invocations[0].id, "key.edit");
    h.apply(&r);
    let kf = h.spec(ROT).keyframes[&Time(SEC)].clone();
    assert!(kf.flags.temporal_auto_bezier);
    assert_eq!(kf.interp_out, Interpolation::Bezier);
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let p = key_pos(&mut tl, &k, 0);
    let r = h.click(&mut tl, p, cmd());
    h.apply(&r);
    let kf = h.spec(ROT).keyframes[&Time(SEC)].clone();
    assert!(!kf.flags.temporal_auto_bezier);
    assert_eq!(
        (kf.interp_in, kf.interp_out),
        (Interpolation::Linear, Interpolation::Linear)
    );
}

#[test]
fn clicks_marquee_and_alt_click_select_keys() {
    let mut h = H::new();
    h.keys(
        ROT,
        &[(0.0, float(0.0)), (1.0, float(90.0)), (2.0, float(45.0))],
    );
    let mut tl = h.graph();
    let k1 = h.key(ROT, 1.0);
    let p1 = key_pos(&mut tl, &k1, 0);
    h.click(&mut tl, p1, Modifiers::NONE);
    assert_eq!(h.session().lock().selected_keys, vec![k1.clone()]);
    // With Shift or Cmd/Ctrl a click on empty graph space changes nothing (AE 26).
    for mods in [Modifiers::SHIFT, cmd()] {
        h.click(&mut tl, pos2(p1.x + 150.0, 120.0), mods);
        assert_eq!(h.session().lock().selected_keys, vec![k1.clone()]);
    }
    // Clicking empty graph space deselects.
    h.click(&mut tl, pos2(p1.x + 150.0, 120.0), Modifiers::NONE);
    assert!(h.session().lock().selected_keys.is_empty());
    // Marquee around the first two keys.
    let p0 = key_pos(&mut tl, &h.key(ROT, 0.0), 0);
    let a = pos2(p0.x - 4.0, p0.y.min(p1.y) - 10.0);
    let b = pos2(p1.x + 10.0, p0.y.max(p1.y) + 10.0);
    let r = h.drag(&mut tl, a, b, Modifiers::NONE);
    assert!(r.invocations.is_empty());
    assert_eq!(h.session().lock().selected_keys.len(), 2);
    // Alt-click on the curve between keys selects all keys of the property.
    let p2 = key_pos(&mut tl, &h.key(ROT, 2.0), 0);
    let mid = pos2((p1.x + p2.x) / 2.0, (p1.y + p2.y) / 2.0);
    h.click(&mut tl, mid, alt());
    assert_eq!(h.session().lock().selected_keys.len(), 3);
}

#[test]
fn bottom_buttons_convert_and_ease() {
    let mut h = H::new();
    h.keys(ROT, &[(0.0, float(0.0)), (1.0, float(90.0))]);
    let keys = vec![h.key(ROT, 0.0), h.key(ROT, 1.0)];
    h.session().lock().selected_keys = keys.clone();
    let mut tl = h.graph();
    let interp = |h: &H| -> Vec<(Interpolation, Interpolation, bool)> {
        h.spec(ROT)
            .keyframes
            .values()
            .map(|k| (k.interp_in, k.interp_out, k.flags.temporal_auto_bezier))
            .collect()
    };
    for (label, want) in [
        (
            "Convert selected keyframes to Hold",
            (Interpolation::Hold, Interpolation::Hold, false),
        ),
        (
            "Convert selected keyframes to Auto Bezier",
            (Interpolation::Bezier, Interpolation::Bezier, true),
        ),
        (
            "Convert selected keyframes to Linear",
            (Interpolation::Linear, Interpolation::Linear, false),
        ),
    ] {
        let r = button_rect(&mut tl, label);
        let req = h.click(&mut tl, r.center(), Modifiers::NONE);
        assert_eq!(req.invocations.len(), 1, "{label}");
        h.apply(&req);
        assert!(
            interp(&h).iter().all(|x| *x == want),
            "{label}: {:?}",
            interp(&h)
        );
    }
    // Easy Ease In: the keys' incoming side.
    let r = button_rect(&mut tl, "Easy Ease In");
    let req = h.click(&mut tl, r.center(), Modifiers::NONE);
    assert_eq!(req.invocations[0].id, "key.ease");
    assert_eq!(req.invocations[0].params["mode"], "ease_in");
    h.apply(&req);
    assert!(
        h.spec(ROT)
            .keyframes
            .values()
            .all(|k| k.interp_in == Interpolation::Bezier)
    );
    // Each button is one undo step.
    h.undo();
    assert!(
        h.spec(ROT)
            .keyframes
            .values()
            .all(|k| k.interp_in == Interpolation::Linear)
    );
    // Without selected keys the key buttons are disabled.
    h.session().lock().selected_keys.clear();
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let r = button_rect(&mut tl, "Easy Ease");
    let req = h.click(&mut tl, r.center(), Modifiers::NONE);
    assert!(req.invocations.is_empty());
}

#[test]
fn separate_dimensions_button() {
    let mut h = H::new();
    h.keys(POS, &[(0.0, vec3(0.0, 0.0)), (1.0, vec3(600.0, 300.0))]);
    h.session().lock().selected_props = vec![(h.layer.clone(), POS.to_owned())];
    let mut tl = h.graph();
    let r = button_rect(&mut tl, "Separate Dimensions");
    let req = h.click(&mut tl, r.center(), Modifiers::NONE);
    assert_eq!(req.invocations[0].id, "transform.separate_dimensions");
    h.apply(&req);
    assert!(bae_motion::dimensions::is_separated(&h.stage, &h.layer));
    // The graph now shows X and Y Position.
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let shown: Vec<String> = tl
        .graph_editor()
        .last
        .vaxes
        .iter()
        .map(|((_, a), _)| a.clone())
        .collect();
    assert!(
        shown.contains(&"transform:position_x".to_owned()),
        "{shown:?}"
    );
    assert!(
        shown.contains(&"transform:position_y".to_owned()),
        "{shown:?}"
    );
    h.undo();
    assert!(!bae_motion::dimensions::is_separated(&h.stage, &h.layer));
}

#[test]
fn clicking_a_property_name_selects_it_and_its_keys() {
    let mut h = H::new();
    h.keys(ROT, &[(0.0, float(0.0)), (1.0, float(90.0))]);
    let mut tl = TimelinePanel::default();
    h.session()
        .lock()
        .reveal
        .insert(h.layer.clone(), crate::session::Reveal::Animated);
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    // Row 2 (the revealed Rotation); the name starts after the stopwatch and
    // the Graph Editor Set switch.
    let row_y = 34.0 + 20.0 + 19.0 + 9.5;
    h.click(&mut tl, pos2(124.0 + 14.0 + 50.0, row_y), Modifiers::NONE);
    let s = h.session();
    let s = s.lock();
    assert_eq!(s.selected_props, vec![(h.layer.clone(), ROT.to_owned())]);
    assert_eq!(s.selected_keys.len(), 2);
    assert_eq!(s.selected_layers, vec![h.layer.clone()]);
}

#[test]
fn graph_editor_set_and_show_properties() {
    let mut h = H::new();
    h.keys(ROT, &[(0.0, float(0.0)), (1.0, float(90.0))]);
    let mut tl = h.graph();
    assert_eq!(tl.graph_editor().last.vaxes.len(), 1);
    // Show only the Graph Editor Set: nothing until the property's switch is on.
    {
        let s = &mut tl.graph_editor().settings;
        s.show_selected = false;
        s.show_animated = false;
        s.show_set = true;
    }
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    assert!(tl.graph_editor().last.vaxes.is_empty());
    h.session()
        .lock()
        .reveal
        .insert(h.layer.clone(), crate::session::Reveal::Animated);
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let row_y = 34.0 + 20.0 + 19.0 + 9.5;
    h.click(&mut tl, pos2(133.0 + 14.0 + 22.0, row_y), Modifiers::NONE);
    assert_eq!(
        h.session().lock().graph_set,
        vec![(h.layer.clone(), ROT.to_owned())]
    );
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    assert_eq!(tl.graph_editor().last.vaxes.len(), 1);
}

/// Frame cost with the B1-sized project (61 layers × Position, Scale, Rotation with
/// three eased keys each), every layer selected so the Graph Editor shows 183
/// properties. Run with
/// `cargo test --release -p bae-ui-motion graph_editor_frame_cost -- --ignored --nocapture`.
#[test]
#[ignore = "benchmark"]
fn graph_editor_frame_cost() {
    let mut h = H::new();
    h.tessellate = true;
    let comp = h.comp.clone();
    let mut layers = vec![h.layer.clone()];
    for _ in 0..60 {
        layers.push(path(
            &h.run("layer.create", json!({"comp": comp, "kind": "solid"}))["path"],
        ));
    }
    for l in &layers {
        for (attr, vals) in [
            (
                POS,
                vec![vec3(0.0, 0.0), vec3(300.0, 100.0), vec3(500.0, 300.0)],
            ),
            (
                "transform:scale",
                vec![vec3(100.0, 100.0), vec3(150.0, 150.0), vec3(80.0, 80.0)],
            ),
            (ROT, vec![float(0.0), float(90.0), float(180.0)]),
        ] {
            h.run(
                "attr.set_animated",
                json!({"path": l, "attr": attr, "animated": true, "time": 0}),
            );
            for (i, v) in vals.into_iter().enumerate() {
                h.run(
                    "attr.set_at",
                    json!({"path": l, "attr": attr, "time": Time::from_seconds(i as f64 * 2.0), "value": v}),
                );
            }
            let keys: Vec<KeyRef> = (0..3)
                .map(|i| KeyRef::new(l.clone(), attr, Time::from_seconds(i as f64 * 2.0)))
                .collect();
            h.run("key.ease", json!({"keys": keys}));
        }
    }
    h.session().lock().selected_layers = layers.clone();
    let mut tl = TimelinePanel::default();
    tl.graph_editor().settings.show_animated = true;
    let n = 30;
    let measure = |h: &mut H, tl: &mut TimelinePanel, label: &str, graph: bool, drag: bool| {
        h.session().lock().graph_editor = graph;
        h.frame(tl, Vec::new(), Modifiers::NONE);
        let k = h.key(ROT, 2.0);
        h.session().lock().selected_keys = vec![k.clone()];
        h.frame(tl, Vec::new(), Modifiers::NONE);
        let from = if graph {
            key_pos(tl, &k, 0)
        } else {
            pos2(900.0, 400.0)
        };
        h.frame(tl, vec![Event::PointerMoved(from)], Modifiers::NONE);
        if drag {
            h.frame(
                tl,
                vec![button(from, true, Modifiers::NONE)],
                Modifiers::NONE,
            );
        }
        let t0 = std::time::Instant::now();
        for i in 1..=n {
            let to = from + vec2(i as f32 * 3.0, -(i as f32));
            h.frame(tl, vec![Event::PointerMoved(to)], Modifiers::NONE);
        }
        let ms = t0.elapsed().as_secs_f64() * 1000.0 / f64::from(n);
        if drag {
            let to = from + vec2(n as f32 * 3.0, -(n as f32));
            // The commit request is dropped: every pass starts from the same keys.
            h.frame(
                tl,
                vec![button(to, false, Modifiers::NONE)],
                Modifiers::NONE,
            );
        }
        eprintln!("PERF {label}: {ms:.2} ms/frame (UI + tessellation)");
    };
    measure(
        &mut h,
        &mut tl,
        "layer bar mode, pointer move",
        false,
        false,
    );
    measure(&mut h, &mut tl, "graph editor, pointer move", true, false);
    measure(&mut h, &mut tl, "graph editor, key drag", true, true);
    assert_eq!(tl.graph_editor().last.vaxes.len(), 183);
}

/// #603: Show Layer Markers draws the shown layers' markers in the Graph
/// Editor; turning it off hides them (both menu items work, as in AE).
#[test]
fn graph_editor_shows_layer_markers() {
    let mut h = H::new();
    h.keys(ROT, &[(0.0, float(0.0)), (2.0, float(90.0))]);
    let layer = h.layer.clone();
    h.run("marker.add", json!({"owner": layer, "comp_time": SEC}));
    let mut tl = h.graph();
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let xs = tl.graph_editor().last.markers.clone();
    assert_eq!(xs.len(), 1, "{xs:?}");
    assert!((xs[0] - x_of(&tl, 1.0)).abs() < 1.0, "{xs:?}");
    tl.graph_editor().settings.show_markers = false;
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    assert!(tl.graph_editor().last.markers.is_empty());
    assert!(crate::graph::GraphSettings::default().show_waveforms);
}

/// #593: a keyframe drag in the Graph Editor, or of layer-bar keyframes, is
/// evaluated live everywhere (the viewer's evaluator sees the value at the
/// CTI change during the drag), and the preview stays until the edit lands.
#[test]
fn keyframe_drags_are_evaluated_live() {
    use crate::common::EvalCache;
    let mut h = H::new();
    let comp = h.comp.clone();
    let layer = h.layer.clone();
    h.keys(ROT, &[(0.0, float(0.0)), (1.0, float(90.0))]);
    let mut eval = EvalCache::default();
    // Rotation as the viewer evaluates it at `secs`.
    let rot_at = |h: &H, eval: &mut EvalCache, secs: f64| {
        let mut requests = PanelRequests::default();
        let id = PanelId::new("composition");
        let cx = PanelContext::new(
            &id,
            "composition",
            &h.stage,
            &h.author,
            &h.resources,
            &mut requests,
        );
        crate::viewer::live_evaluator(eval, &cx, &h.session())
            .evaluate_attribute(&h.stage, &layer, ROT, Time::from_seconds(secs))
            .ok()
            .and_then(|v| v.as_f64())
            .unwrap()
    };
    assert_eq!(rot_at(&h, &mut eval, 1.0), 90.0);
    // Graph Editor: drag the 1 s key up to about 150°, check mid-drag.
    let mut tl = h.graph();
    let k = h.key(ROT, 1.0);
    let from = key_pos(&mut tl, &k, 0);
    let va = vaxis(&mut tl, ROT);
    let to = pos2(from.x, va.y(150.0));
    h.frame(&mut tl, vec![Event::PointerMoved(from)], Modifiers::NONE);
    h.frame(
        &mut tl,
        vec![button(from, true, Modifiers::NONE)],
        Modifiers::NONE,
    );
    for i in 1..=4 {
        let p = from + (to - from) * (i as f32 / 4.0);
        h.frame(&mut tl, vec![Event::PointerMoved(p)], Modifiers::NONE);
    }
    let live = rot_at(&h, &mut eval, 1.0);
    assert!((live - 150.0).abs() < 5.0, "live {live}");
    let r = h.frame(
        &mut tl,
        vec![button(to, false, Modifiers::NONE)],
        Modifiers::NONE,
    );
    assert_eq!(r.invocations.len(), 1);
    // Sent, not run yet: still shown.
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    assert!((rot_at(&h, &mut eval, 1.0) - live).abs() < 1e-6);
    h.apply(&r);
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    assert!(h.session().lock().key_preview.is_none());
    assert!((rot_at(&h, &mut eval, 1.0) - live).abs() < 1e-6);

    // Layer bars: drag the 1 s key to 2 s; at 1 s the value is then halfway.
    h.session().lock().graph_editor = false;
    let mut tl = h.bars();
    let k = h.key(ROT, 1.0);
    h.session().lock().selected_keys = vec![k.clone()];
    let from = bar_key(&tl, &k);
    let to = pos2(x_of(&tl, 2.0), from.y);
    h.frame(&mut tl, vec![Event::PointerMoved(from)], Modifiers::NONE);
    h.frame(
        &mut tl,
        vec![button(from, true, Modifiers::NONE)],
        Modifiers::NONE,
    );
    for i in 1..=4 {
        let p = from + (to - from) * (i as f32 / 4.0);
        h.frame(&mut tl, vec![Event::PointerMoved(p)], Modifiers::NONE);
    }
    let mid = rot_at(&h, &mut eval, 1.0);
    assert!(
        (mid - live / 2.0).abs() < live * 0.1,
        "{mid} vs {}",
        live / 2.0
    );
    let _ = comp;
}

/// #466: the Timeline's empty-space menu runs Reveal Composition in Project
/// and Composition Flowchart (AE enables both).
#[test]
fn reveal_comp_in_project_and_flowchart() {
    use crate::actions::ids;
    let mut h = H::new();
    let comp = h.comp.clone();
    let mut tl = TimelinePanel::default();
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let r = h.action(&mut tl, Invocation::new(ids::REVEAL_COMP_IN_PROJECT));
    assert!(r.open.iter().any(|p| p.kind() == "project"), "{:?}", r.open);
    assert_eq!(h.session().lock().selected_items, vec![comp]);
    let r = h.action(&mut tl, Invocation::new(ids::COMP_FLOWCHART));
    assert!(
        r.open.iter().any(|p| p.kind() == "flowchart"),
        "{:?}",
        r.open
    );
}

/// AE's transform box modifiers on a corner: Alt moves that corner alone,
/// Ctrl+Alt tapers the values, Ctrl+Alt+Shift moves that side up or down; the
/// anchor point can be dragged and Ctrl scales about it.
#[test]
fn transform_box_corner_modifiers_and_anchor() {
    let mut h = H::new();
    // Top-left key (1 s, 90°) and bottom-right key (2 s, 0°).
    h.keys(
        ROT,
        &[(0.0, float(45.0)), (1.0, float(90.0)), (2.0, float(0.0))],
    );
    let (k1, k2) = (h.key(ROT, 1.0), h.key(ROT, 2.0));
    h.session().lock().selected_keys = vec![k1.clone(), k2.clone()];
    let mut tl = h.graph();
    let b = tl.graph_editor().last.selection_box.expect("box");
    let corner = pos2(b.right() + BOX_GRIP_HALF, b.bottom() + BOX_GRIP_HALF);
    let val = |h: &H, secs: f64| {
        h.spec(ROT).keyframes[&Time::from_seconds(secs)]
            .value
            .as_f64()
            .unwrap()
    };
    let with = |a: Modifiers, b: Modifiers| Modifiers {
        alt: a.alt || b.alt,
        shift: a.shift || b.shift,
        command: a.command || b.command,
        mac_cmd: a.mac_cmd || b.mac_cmd,
        ctrl: a.ctrl || b.ctrl,
    };
    let shift = Modifiers {
        shift: true,
        ..Modifiers::NONE
    };
    let run = |h: &mut H, tl: &mut TimelinePanel, from: Pos2, to: Pos2, m: Modifiers| {
        let r = h.drag(tl, from, to, m);
        h.apply(&r);
        let out = (val(h, 1.0), val(h, 2.0));
        h.undo();
        h.frame(tl, Vec::new(), Modifiers::NONE);
        out
    };
    // Alt: only the dragged (bottom-right) key moves.
    let (v1, v2) = run(&mut h, &mut tl, corner, corner - vec2(0.0, 30.0), alt());
    assert!((v1 - 90.0).abs() < 1e-3, "{v1}");
    assert!(v2 > 1.0, "{v2}");
    // Ctrl+Alt: taper — the right side's distance from the middle grows.
    let (v1, v2) = run(
        &mut h,
        &mut tl,
        corner,
        corner + vec2(0.0, 30.0),
        with(cmd(), alt()),
    );
    assert!((v1 - 90.0).abs() < 1e-3, "{v1}");
    assert!(v2 < -1.0, "{v2}");
    // Ctrl+Alt+Shift: the right side moves up.
    let (v1, v2) = run(
        &mut h,
        &mut tl,
        corner,
        corner - vec2(0.0, 30.0),
        with(with(cmd(), alt()), shift),
    );
    assert!((v1 - 90.0).abs() < 1e-3, "{v1}");
    assert!(v2 > 1.0, "{v2}");
    // The anchor point to the top-left key, then Ctrl-scale: that key stays.
    let anchor = tl.graph_editor().last.box_anchor.expect("anchor");
    let r = h.drag(&mut tl, anchor, b.left_top(), Modifiers::NONE);
    assert!(r.invocations.is_empty(), "moving the anchor edits nothing");
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let moved = tl.graph_editor().last.box_anchor.unwrap();
    assert!(moved.distance(b.left_top()) < 1.0, "{moved:?}");
    let (v1, v2) = run(&mut h, &mut tl, corner, corner + vec2(0.0, 30.0), cmd());
    assert!((v1 - 90.0).abs() < 1e-3, "{v1}");
    assert!(v2 < -1.0, "{v2}");
}

/// In the speed graph Shift keeps the speed the handle had, whatever it was.
#[test]
fn shift_keeps_a_speed_graph_handle_level() {
    let mut h = H::new();
    h.keys(POS, &[(0.0, vec3(0.0, 0.0)), (1.0, vec3(600.0, 0.0))]);
    let (k0, k1) = (h.key(POS, 0.0), h.key(POS, 1.0));
    h.run("key.ease", json!({"keys": [k0, k1]}));
    h.session().lock().selected_keys = vec![k0.clone()];
    let mut tl = h.graph();
    let drag = |h: &mut H, tl: &mut TimelinePanel, at: f64, speed: f64, mods| {
        h.frame(tl, Vec::new(), Modifiers::NONE);
        let va = vaxis(tl, POS);
        let from = handle_pos(tl, &k0, true);
        let to = pos2(x_of(tl, at), va.y(speed));
        let r = h.drag(tl, from, to, mods);
        h.apply(&r);
        h.spec(POS).keyframes[&Time::ZERO].ease_out[0]
    };
    let was = drag(&mut h, &mut tl, 0.3, 400.0, Modifiers::NONE);
    assert!(was.speed > 100.0, "{was:?}");
    let e = drag(&mut h, &mut tl, 0.6, 900.0, Modifiers::SHIFT);
    assert!((e.speed - was.speed).abs() < 1e-6, "{was:?} -> {e:?}");
    assert!((e.influence - 60.0).abs() < 1.0, "{e:?}");
}

/// AE 26.2.1's speed graph: a key's point dragged up or down changes the speed. Where the key
/// is reached at another speed than it is left with there are two points, each for its side;
/// a continuous key changes on both. The influence stays, a linear side becomes Bezier.
#[test]
fn a_point_of_the_speed_graph_dragged_up_changes_the_speed_of_its_side() {
    use bae_model::Interpolation::{Bezier, Linear};
    let mut h = H::new();
    h.keys(
        ROT,
        &[
            (0.0, float(0.0)),
            (1.0, float(90.0)),
            (3.0, float(90.0 + 60.0)),
        ],
    );
    let k = h.key(ROT, 1.0);
    let mut tl = h.graph();
    tl.graph_editor().settings.graph_type = crate::graph::GraphType::Speed;
    let points = |h: &mut H, tl: &mut TimelinePanel| -> Vec<Pos2> {
        h.session().lock().selected_keys = vec![k.clone()];
        h.frame(tl, Vec::new(), Modifiers::NONE);
        h.frame(tl, Vec::new(), Modifiers::NONE);
        let keys = &tl.graph_editor().last.keys;
        keys.iter().filter(|p| p.0 == k).map(|p| p.2).collect()
    };
    let drag = |h: &mut H, tl: &mut TimelinePanel, point: usize, up: f64| {
        let from = points(h, tl)[point];
        let to = from - vec2(0.0, (up / vaxis(tl, ROT).per_point()) as f32);
        let r = h.drag(tl, from, to, Modifiers::NONE);
        assert_eq!(r.invocations.len(), 1, "one step");
        h.apply(&r);
        h.spec(ROT).keyframes[&Time(SEC)].clone()
    };
    // Linear: left with 30 °/s, reached at 90.
    assert_eq!(points(&mut h, &mut tl).len(), 2);
    let e = drag(&mut h, &mut tl, 0, 12.0);
    assert!((e.ease_out[0].speed - 42.0).abs() < 1.5, "{e:?}");
    assert!((e.ease_out[0].influence - 16.67).abs() < 0.1, "{e:?}");
    assert_eq!((e.interp_in, e.interp_out), (Linear, Bezier));
    h.undo();
    let e = drag(&mut h, &mut tl, 1, -10.0);
    assert!((e.ease_in[0].speed - 80.0).abs() < 1.5, "{e:?}");
    assert_eq!((e.interp_in, e.interp_out), (Bezier, Linear));
    h.undo();
    // Continuous: one point, both sides, each with its own influence.
    let ease = |influence: f64| json!([{"speed": 40.0, "influence": influence}]);
    h.run(
        "key.edit",
        json!({"edits": [{"key": k, "interp_in": "bezier", "interp_out": "bezier",
            "ease_in": ease(20.0), "ease_out": ease(40.0), "continuous": true}]}),
    );
    assert_eq!(points(&mut h, &mut tl).len(), 1);
    let e = drag(&mut h, &mut tl, 0, -60.0);
    assert!((e.ease_out[0].speed + 20.0).abs() < 1.5, "below 0: {e:?}");
    assert_eq!(e.ease_in[0].speed, e.ease_out[0].speed);
    assert_eq!(
        (e.ease_in[0].influence, e.ease_out[0].influence),
        (20.0, 40.0)
    );
    assert!(e.flags.temporal_continuous);
}

#[test]
fn live_update_off_defers_graph_and_timeline_keys_until_release() {
    for graph in [true, false] {
        let mut h = H::new();
        h.keys(ROT, &[(0.0, float(0.0)), (1.0, float(90.0))]);
        let k = h.key(ROT, 1.);
        h.session().lock().selected_keys = vec![k.clone()];
        let mut tl = if graph { h.graph() } else { h.bars() };
        tl.display.live = false;
        let from = if graph {
            key_pos(&mut tl, &k, 0)
        } else {
            bar_key(&tl, &k)
        };
        let to = pos2(x_of(&tl, 2.), from.y);
        let mods = Modifiers::NONE;
        h.frame(&mut tl, vec![Event::PointerMoved(from)], mods);
        h.frame(&mut tl, vec![button(from, true, mods)], mods);
        for i in 1..=4 {
            h.frame(
                &mut tl,
                vec![Event::PointerMoved(from.lerp(to, i as f32 / 4.0))],
                mods,
            );
            assert!(
                h.session().lock().key_preview.is_none(),
                "live disabled, graph={graph}"
            );
        }
        let r = h.frame(&mut tl, vec![button(to, false, mods)], mods);
        assert_eq!(r.invocations.len(), 1);
    }
}

mod linked;

#[test]
fn speed_box_yields_to_one_sided_rotation_endpoints() {
    for incoming in [true, false] {
        let mut h = H::new();
        h.keys(ROT, &[(1., float(0.)), (3., float(45.))]);
        let keys = [h.key(ROT, 1.), h.key(ROT, 3.)];
        let key = &keys[usize::from(incoming)];
        let mode = if incoming { "ease_in" } else { "ease_out" };
        h.run("key.ease", json!({"keys":[key],"mode":mode}));
        h.session().lock().selected_keys = keys.to_vec();
        let mut tl = h.graph();
        tl.graph_editor().settings.graph_type = crate::graph::GraphType::Speed;
        h.frame(&mut tl, vec![], Modifiers::NONE);
        assert!(tl.graph_editor().last.selection_box.is_some());
        let point = key_pos(&mut tl, key, 0);
        let handle = handle_pos(&mut tl, key, !incoming);
        assert!((handle.y - vaxis(&mut tl, ROT).y(0.)).abs() < 0.1);
        h.click(&mut tl, point, Modifiers::NONE);
        assert_eq!(h.session().lock().selected_keys, std::slice::from_ref(key));
        h.frame(&mut tl, vec![], Modifiers::NONE);
        assert!(tl.graph_editor().last.selection_box.is_none());
        let before = h.spec(ROT);
        let from = handle_pos(&mut tl, key, !incoming);
        let by = vec2(if incoming { -16. } else { 16. }, -32.);
        let r = h.drag(&mut tl, from, from + by, Modifiers::NONE);
        assert_eq!(r.invocations.len(), 1);
        h.apply(&r);
        let after = h.spec(ROT);
        let k = &after.keyframes[&key.time];
        let ease = if incoming {
            k.ease_in[0]
        } else {
            k.ease_out[0]
        };
        assert!(ease.speed > 0. && ease.influence > 34.);
        assert_eq!(k.value, before.keyframes[&key.time].value);
        h.undo();
        assert_eq!(h.spec(ROT), before);
    }
}

#[test]
fn speed_box_short_arms_are_six_points_and_leave_both_keys_selectable() {
    let mut h = H::new();
    h.keys(ROT, &[(1., float(0.)), (3., float(45.))]);
    let keys = [h.key(ROT, 1.), h.key(ROT, 3.)];
    h.run("key.ease", json!({"keys":keys,"influence":0.1}));
    h.session().lock().selected_keys = keys.to_vec();
    let mut tl = h.graph();
    tl.graph_editor().settings.graph_type = crate::graph::GraphType::Speed;
    h.frame(&mut tl, vec![], Modifiers::NONE);
    for (i, key) in keys.iter().enumerate() {
        let handle = handle_pos(&mut tl, key, i == 0);
        let point = key_pos(&mut tl, key, 0);
        assert!((handle.distance(point) - 6.).abs() < 0.1);
        h.click(&mut tl, point, Modifiers::NONE);
        assert_eq!(h.session().lock().selected_keys, std::slice::from_ref(key));
        h.frame(&mut tl, vec![], Modifiers::NONE);
        // A real pointer can grab the arm slightly off center. A vertical
        // drag still edits speed only.
        let grab = handle + vec2(if i == 0 { 1. } else { -1. }, 0.);
        let r = h.drag(&mut tl, grab, grab - vec2(0., 25.), Modifiers::NONE);
        h.apply(&r);
        let spec = h.spec(ROT);
        let k = &spec.keyframes[&key.time];
        let e = if i == 0 { k.ease_out[0] } else { k.ease_in[0] };
        assert!(e.speed > 0.);
        assert!((e.influence - 0.1).abs() < 0.01);
        h.undo();
        h.session().lock().selected_keys = keys.to_vec();
        h.frame(&mut tl, vec![], Modifiers::NONE);
    }
}

#[test]
fn speed_box_sides_cross_key_centers_with_eight_point_grips() {
    let mut h = H::new();
    h.keys(ROT, &[(1., float(0.)), (4., float(180.))]);
    let keys = [h.key(ROT, 1.), h.key(ROT, 4.)];
    h.run(
        "key.ease",
        json!({"keys":[keys[1]],"mode":"ease_in","influence":0.1}),
    );
    h.session().lock().selected_keys = keys.to_vec();
    let mut tl = h.graph();
    tl.graph_editor().settings.graph_type = crate::graph::GraphType::Speed;
    h.painted_text = Some(Vec::new());
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let bounds = tl.graph_editor().last.selection_box.unwrap();
    for (i, center) in [bounds.left_center(), bounds.right_center()]
        .into_iter()
        .enumerate()
    {
        let k = key_pos(&mut tl, &keys[i], 0);
        assert!((k.x - center.x).abs() < 0.1);
        assert!(
            h.painted_fills.iter().any(|(r, color)| {
                *color == bae_ui::theme::color::TEXT_STRONG
                    && r.center().distance(center) < 0.1
                    && (r.width() - 8.).abs() < 0.1
            }),
            "missing grip at {center:?}"
        );
    }
    let end = key_pos(&mut tl, &keys[1], 0);
    h.click(&mut tl, end, Modifiers::NONE);
    assert_eq!(h.session().lock().selected_keys, [keys[1].clone()]);
}

#[test]
fn speed_box_linear_handle_drag_converts_only_that_side() {
    let mut h = H::new();
    h.keys(ROT, &[(1., float(20.)), (3., float(20.))]);
    let keys = [h.key(ROT, 1.), h.key(ROT, 3.)];
    h.session().lock().selected_keys = keys.to_vec();
    let mut tl = h.graph();
    tl.graph_editor().settings.graph_type = crate::graph::GraphType::Speed;
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let before = h.spec(ROT);
    let from = handle_pos(&mut tl, &keys[1], false);
    let r = h.drag(&mut tl, from, from - vec2(15., 25.), Modifiers::NONE);
    h.apply(&r);
    let spec = h.spec(ROT);
    assert_eq!(
        spec.keyframes[&keys[0].time],
        before.keyframes[&keys[0].time]
    );
    let k = &spec.keyframes[&keys[1].time];
    assert_eq!(k.interp_in, Interpolation::Bezier);
    assert_eq!(k.interp_out, Interpolation::Linear);
    assert!(k.ease_in[0].speed > 0. && k.ease_in[0].influence > 17.);
    h.undo();
    assert_eq!(h.spec(ROT), before);
}

/// Dense scalar speed graph including sampling, picking, the live preview and tessellation.
#[test]
#[ignore = "benchmark"]
fn graph_speed_frame_cost_600() {
    let mut h = H::new();
    h.tessellate = true;
    let keys: Vec<_> = (0..600)
        .map(|i| (f64::from(i) / 60., float(f64::from(i % 90))))
        .collect();
    h.keys(ROT, &keys);
    let mut tl = h.graph();
    tl.graph_editor().settings.graph_type = crate::graph::GraphType::Speed;
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert_eq!(h.spec(ROT).keyframes.len(), 600);
    let from = key_pos(&mut tl, &h.key(ROT, 4.), 0);
    h.frame(&mut tl, vec![Event::PointerMoved(from)], Modifiers::NONE);
    for drag in [false, true] {
        if drag {
            h.frame(
                &mut tl,
                vec![button(from, true, Modifiers::NONE)],
                Modifiers::NONE,
            );
        }
        let mut frames = Vec::new();
        for i in 0..210 {
            let at = from + vec2(0., -10. - (i % 30) as f32);
            let start = std::time::Instant::now();
            h.frame(&mut tl, vec![Event::PointerMoved(at)], Modifiers::NONE);
            if i >= 30 {
                frames.push(start.elapsed());
            }
        }
        if drag {
            assert!(h.session().lock().key_preview.is_some());
            let r = h.frame(
                &mut tl,
                vec![button(from - vec2(0., 39.), false, Modifiers::NONE)],
                Modifiers::NONE,
            );
            assert_eq!(r.invocations.len(), 1);
        }
        frames.sort_unstable();
        let ms = |i: usize| frames[i].as_secs_f64() * 1000.;
        eprintln!(
            "PERF 600 drag={drag} p50={:.3} p95={:.3} ms/frame",
            ms(90),
            ms(171)
        );
    }
}

#[test]
fn direction_handles_edit_both_linear_time_endpoints_without_a_conversion_click() {
    use crate::graph::GraphType;
    const ATTR: &str = "time_remap";
    let mut h = H::new();
    let inner = h.run(
        "comp.create",
        json!({"width":64,"height":36,"fps":30,"duration":4*SEC}),
    );
    h.layer = path(
        &h.run(
            "layer.create",
            json!({"comp":h.comp,"kind":"pre_comp","source":inner["path"]}),
        )["path"],
    );
    h.run(
        "layer.time_remap",
        json!({"layers":[h.layer],"enabled":true}),
    );
    let before = h.spec(ATTR);
    let ends = [h.key(ATTR, 0.), h.key(ATTR, 4.)];
    h.session().lock().selected_keys = ends.to_vec();
    let mut tl = h.graph();
    for mode in [GraphType::Value, GraphType::Speed] {
        tl.graph_editor().settings.graph_type = mode;
        for (i, key) in ends.iter().enumerate() {
            h.frame(&mut tl, vec![], Modifiers::NONE);
            let arm = handle_pos(&mut tl, key, i == 0);
            let to = arm + vec2(if i == 0 { 14. } else { -14. }, -40.);
            let r = h.drag(&mut tl, arm, to, Modifiers::NONE);
            assert_eq!(r.invocations.len(), 1);
            h.apply(&r);
            let spec = h.spec(ATTR);
            let k = &spec.keyframes[&key.time];
            let (kind, e) = if i == 0 {
                (k.interp_out, k.ease_out[0])
            } else {
                (k.interp_in, k.ease_in[0])
            };
            assert_eq!(kind, Interpolation::Bezier);
            assert!(e.influence > 17. && (e.speed - 1.).abs() > 0.001);
            assert_eq!(k.value, Value::Time(key.time));
            h.undo();
            assert_eq!(h.spec(ATTR), before);
        }
    }
}

/// With no pinned graph, selecting a layer alone leaves an empty editor.
/// A manual choice to include animated properties survives reopening the graph.
#[test]
fn graph_filter_defaults_to_selected_and_pinned_properties() {
    let mut h = H::new();
    h.keys(ROT, &[(0., float(0.)), (1., float(90.))]);
    h.keys(POS, &[(0., vec3(0., 0.)), (1., vec3(30., 80.))]);
    let mut tl = TimelinePanel::default();
    let session = h.session();
    let position = (h.layer.clone(), POS.to_owned());
    let rotation = (h.layer.clone(), ROT.to_owned());
    {
        let mut s = session.lock();
        s.graph_editor = true;
        s.selected_layers = vec![h.layer.clone()];
    }
    let mut shown = |tl: &mut TimelinePanel| {
        h.frame(tl, Vec::new(), Modifiers::NONE);
        tl.graph_editor()
            .last
            .vaxes
            .iter()
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>()
    };
    assert!(shown(&mut tl).is_empty());
    session.lock().selected_props = vec![position.clone()];
    assert_eq!(shown(&mut tl), vec![position.clone()]);
    session.lock().graph_set = vec![rotation.clone()];
    assert_eq!(shown(&mut tl), vec![position, rotation.clone()]);
    session.lock().selected_props.clear();
    assert_eq!(shown(&mut tl), vec![rotation]);
    {
        let settings = &mut tl.graph_editor().settings;
        settings.show_animated = true;
        settings.show_set = false;
    }
    session.lock().graph_editor = false;
    shown(&mut tl);
    session.lock().graph_editor = true;
    assert_eq!(shown(&mut tl).len(), 2);
    assert!(!tl.graph_editor().settings.show_set);
}

/// #4020: going from a comp into a nested comp and back keeps the outer comp's
/// time-graph zoom/scroll position and its Graph Editor switch state.
#[test]
fn comp_view_position_and_graph_mode_survive_nesting_and_return() {
    let mut h = H::new();
    let other = path(
        &h.run(
            "comp.create",
            json!({"width": 640, "height": 360, "name": "Nested"}),
        )["path"],
    );
    let mut tl = h.bars();
    h.keys(ROT, &[(0.0, float(0.0)), (2.0, float(90.0))]);
    let outer_key = h.key(ROT, 0.0);
    let outer_group = format!("{}#effects", h.layer);
    tl.expanded.insert(outer_group.clone());
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    h.action(&mut tl, Invocation::new(crate::actions::ids::ZOOM_IN_TIME));
    h.action(&mut tl, Invocation::new(crate::actions::ids::ZOOM_IN_TIME));
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let z1 = tl.zoom;
    assert!(z1 > 0.0, "outer zoomed in");
    for _ in 0..60 {
        h.run("layer.create", json!({"comp": h.comp, "kind": "solid"}));
    }
    {
        let session = h.session();
        let mut s = session.lock();
        s.selected_layers = vec![h.layer.clone()];
        s.selected_props = vec![(h.layer.clone(), ROT.to_string())];
        s.selected_keys = vec![outer_key.clone()];
        s.graph_editor = true;
    }
    tl.rows_offset = 123.0;
    tl.pan_rows = Some(123.0);
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let offset1 = tl.rows_offset;
    assert!(
        (offset1 - 123.0).abs() < 1.0,
        "outer rows offset set: {offset1}"
    );
    assert!(tl.expanded.contains(&outer_group));
    let outer_scroll = tl.scroll;

    // Open the nested comp: its own first view starts fresh with Graph Editor off.
    h.session().lock().open_from(&h.comp, &other);
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    assert_eq!(
        tl.zoom, 0.0,
        "first time in nested comp uses full-length view"
    );
    assert_eq!(tl.scroll, Time::ZERO);
    assert!(!h.session().lock().graph_editor);

    // Turn Graph Editor on inside the nested comp and change the selection.
    h.session().lock().graph_editor = true;
    h.session().lock().selected_keys = vec![h.key(ROT, 2.0)];
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    assert!(
        h.session().lock().graph_editor,
        "nested graph editor differs from outer"
    );

    // Return to the outer comp: view and selection restore, nested keeps its own.
    h.session().lock().open_comp(&h.comp);
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    assert!((tl.zoom - z1).abs() < 1e-6, "outer zoom restored");
    assert!(
        h.session().lock().graph_editor,
        "outer graph editor restored"
    );
    assert!(tl.graph_mode, "timeline panel draws the graph editor again");
    assert_eq!(tl.scroll, outer_scroll, "outer scroll restored");
    assert!((tl.rows_offset - offset1).abs() < 1.0);
    assert!(
        tl.expanded.contains(&outer_group),
        "outer expanded rows restored"
    );
    assert_eq!(h.session().lock().selected_layers, vec![h.layer.clone()]);
    assert_eq!(h.session().lock().selected_keys, vec![outer_key]);
    assert_eq!(
        h.session().lock().selected_props,
        vec![(h.layer.clone(), ROT.to_string())]
    );
    assert!(
        !tl.comp_views.contains_key(&h.comp),
        "active comp entry consumed from map"
    );
}

#[test]
fn comp_view_closing_last_tab_and_switching_comp_views_survive() {
    let mut h = H::new();
    let other = path(&h.run("comp.create", json!({"width": 640, "height": 360}))["path"]);
    let mut tl = h.bars();
    h.action(&mut tl, Invocation::new(crate::actions::ids::ZOOM_IN_TIME));
    h.session().lock().graph_editor = true;
    h.session().lock().selected_layers = vec![h.layer.clone()];
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let z1 = tl.zoom;
    let s1 = tl.scroll;

    // Closing the last tab hides the comp; reopening it restores the view.
    h.session().lock().close_comp(&h.comp);
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    assert!(h.session().lock().active_comp.is_none());
    assert_eq!(tl.view_comp, None);
    h.session().lock().open_comp(&h.comp);
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    assert!((tl.zoom - z1).abs() < 1e-6);
    assert_eq!(tl.scroll, s1);
    assert!(h.session().lock().graph_editor);
    assert_eq!(h.session().lock().selected_layers, vec![h.layer.clone()]);
    assert!(!tl.comp_views.contains_key(&h.comp));

    // Closing the active tab restores the selection of the tab taking its place.
    h.session().lock().open_comp(&other);
    h.session().lock().graph_editor = false;
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    h.session().lock().open_comp(&h.comp);
    assert_eq!(h.session().lock().selected_layers, vec![h.layer.clone()]);
    h.session().lock().close_comp(&h.comp);
    assert_eq!(h.session().lock().active_comp.as_ref(), Some(&other));
    h.session().lock().close_comp(&other);
    assert!(h.session().lock().active_comp.is_none());
    assert!(h.session().lock().selected_layers.is_empty());
}

#[test]
fn comp_view_recreated_deleted_comp_has_clean_state() {
    let mut h = H::new();
    let mut tl = h.bars();
    h.keys(ROT, &[(0.0, float(0.0)), (1.0, float(45.0))]);
    h.session().lock().selected_layers = vec![h.layer.clone()];
    h.session().lock().selected_keys = vec![h.key(ROT, 0.0)];
    h.session().lock().selected_props = vec![(h.layer.clone(), ROT.to_string())];
    h.session().lock().graph_editor = true;
    h.action(&mut tl, Invocation::new(crate::actions::ids::ZOOM_IN_TIME));
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);

    let comp = h.comp.clone();
    h.run("item.delete", json!({"paths": [comp]}));
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    {
        let session = h.session();
        let s = session.lock();
        assert!(!s.comp_selections.contains_key(&comp));
        assert!(!s.open_comps.contains(&comp));
    }
    assert!(!tl.comp_views.contains_key(&comp));

    let same_name = "RebuildMe";
    let named = path(
        &h.run(
            "comp.create",
            json!({"width": 640, "height": 360, "name": same_name}),
        )["path"],
    );
    h.session().lock().open_comp(&named);
    h.session().lock().graph_editor = true;
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    tl.zoom = 0.45;
    tl.scroll = Time::from_seconds(2.0);
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let named_zoom = tl.zoom;
    assert!(named_zoom > 0.0);
    h.session().lock().close_comp(&named);
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    assert!(tl.comp_views.contains_key(&named));

    // Delete the cached comp while its view and selection are in the maps.
    h.session().lock().open_comp(&named);
    h.run("item.delete", json!({"paths": [named]}));
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    {
        let session = h.session();
        let s = session.lock();
        assert!(!s.comp_selections.contains_key(&named));
    }
    assert!(!tl.comp_views.contains_key(&named));

    let recreated = path(
        &h.run(
            "comp.create",
            json!({"width": 640, "height": 360, "name": same_name}),
        )["path"],
    );
    assert_eq!(
        named, recreated,
        "freed name reuses the exact comp PrimPath"
    );

    h.session().lock().open_comp(&recreated);
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    assert_eq!(h.session().lock().selected_layers, Vec::<PrimPath>::new());
    assert!(h.session().lock().selected_keys.is_empty());
    assert!(h.session().lock().selected_props.is_empty());
    assert_eq!(tl.zoom, 0.0);
    assert!(!h.session().lock().graph_editor);
}

#[test]
fn comp_view_restored_selection_filters_deleted_layers_and_keys() {
    let mut h = H::new();
    let layer2 = path(&h.run("layer.create", json!({"comp": h.comp, "kind": "solid"}))["path"]);
    h.keys(ROT, &[(0.0, float(0.0)), (1.0, float(45.0))]);
    h.session().lock().selected_layers = vec![h.layer.clone(), layer2.clone()];
    h.session().lock().selected_props = vec![(layer2.clone(), ROT.to_string())];
    h.session().lock().selected_keys = vec![
        h.key(ROT, 0.0),
        KeyRef::new(layer2.clone(), ROT, Time::from_seconds(1.0)),
    ];
    h.session().lock().open_comp(&h.comp);
    let other = path(&h.run("comp.create", json!({"width": 320, "height": 180}))["path"]);
    h.session().lock().open_comp(&other);

    h.run("layer.delete", json!({"layers": [layer2]}));
    h.run("item.delete", json!({"paths": [other]}));
    assert!(!h.session().lock().comp_selections.contains_key(&other));
    // Make the original comp active again: sync filters current selection.
    h.session().lock().open_comp(&h.comp);
    h.session().lock().sync(&h.stage);
    assert_eq!(h.session().lock().selected_layers, vec![h.layer.clone()]);
    assert_eq!(h.session().lock().selected_keys, vec![h.key(ROT, 0.0)]);
    assert!(h.session().lock().selected_props.is_empty());
}

#[test]
fn comp_view_project_switch_clears_panel_view_cache() {
    let mut h = H::new();
    let mut tl = h.bars();
    h.session().lock().graph_editor = true;
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    assert_eq!(tl.view_comp.as_ref(), Some(&h.comp));

    h.session().replace_project();
    assert!(h.session().lock().comp_selections.is_empty());
    h.session().lock().open_comp(&h.comp);
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    assert!(h.session().lock().selected_layers.is_empty());
    assert!(!h.session().lock().graph_editor);
    assert_eq!(tl.zoom, 0.0);
}
