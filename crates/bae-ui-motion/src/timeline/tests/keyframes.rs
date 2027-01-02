//! Layer-bar keyframes, the keyframe menu and dialogs, keyframe labels and selection.

use super::*;

#[test]
fn first_drag_frame_moves_the_mark_and_previews_interleaved_properties() {
    let mut h = H::new();
    h.keys(ROT, &[(1.0, float(10.0)), (3.0, float(20.0))]);
    h.keys(POS, &[(1.0, vec3(10.0, 20.0))]);
    let keys = vec![h.key(ROT, 1.0), h.key(POS, 1.0), h.key(ROT, 3.0)];
    let mut tl = h.bars();
    h.session().lock().selected_keys = keys.clone();
    let from = bar_key(&tl, &keys[0]);
    let to = pos2(x_of(&tl, 2.0), from.y);
    h.frame(&mut tl, vec![Event::PointerMoved(from)], Modifiers::NONE);
    h.frame(
        &mut tl,
        vec![button(from, true, Modifiers::NONE)],
        Modifiers::NONE,
    );
    let r = h.frame(&mut tl, vec![Event::PointerMoved(to)], Modifiers::NONE);
    assert!(r.invocations.is_empty());
    assert!((bar_key(&tl, &keys[0]).x - to.x).abs() < 1.0);
    {
        let session = h.session();
        let s = session.lock();
        let specs = &s.key_preview.as_ref().unwrap().specs;
        assert_eq!(specs.len(), 2);
        assert_eq!(specs[0].attr, ROT);
        assert!(specs[0].spec.keyframes.contains_key(&Time(4 * SEC)));
        assert_eq!(specs[1].attr, POS);
        assert!(specs[1].spec.keyframes.contains_key(&Time(2 * SEC)));
    }
    let r = h.frame(
        &mut tl,
        vec![button(to, false, Modifiers::NONE)],
        Modifiers::NONE,
    );
    assert_eq!(r.invocations.len(), 1);
    h.apply(&r);
    assert_eq!(h.times(ROT), [2 * SEC, 4 * SEC]);
    assert_eq!(h.times(POS), [2 * SEC]);
    h.undo();
    assert_eq!(h.times(ROT), [SEC, 3 * SEC]);
    assert_eq!(h.times(POS), [SEC]);
}

#[test]
fn shift_snaps_a_dragged_keyframe_to_the_cti() {
    let mut h = H::new();
    h.keys(ROT, &[(0.0, float(0.0)), (2.0, float(90.0))]);
    let info = query::comp_info(&h.stage, &h.comp).unwrap();
    h.session().lock().set_time(&info, Time::from_seconds(1.0));
    let mut tl = h.bars();
    let k = h.key(ROT, 2.0);
    let from = bar_key(&tl, &k);
    // 3 pt right of the CTI: about one frame off.
    let to = pos2(x_of(&tl, 1.0) + 3.0, from.y);
    let r = h.drag(&mut tl, from, to, Modifiers::SHIFT);
    assert_eq!(r.invocations[0].id, "key.move");
    h.apply(&r);
    assert_eq!(h.times(ROT), vec![0, SEC], "snapped to the CTI");
    assert_eq!(h.session().lock().selected_keys, vec![h.key(ROT, 1.0)]);
    h.undo();
    assert_eq!(h.times(ROT), vec![0, 2 * SEC]);
    // Without Shift it moves by whole frames from the pointer.
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let r = h.drag(&mut tl, from, to, Modifiers::NONE);
    h.apply(&r);
    let t = h.times(ROT);
    let frame = SEC / 30;
    assert!(t[1] > SEC && t[1] % frame == 0, "{t:?}");
}

#[test]
fn alt_drag_scales_the_selected_keyframes_about_the_other_end() {
    let mut h = H::new();
    h.keys(
        ROT,
        &[(0.0, float(0.0)), (1.0, float(45.0)), (2.0, float(90.0))],
    );
    let keys = vec![h.key(ROT, 0.0), h.key(ROT, 1.0), h.key(ROT, 2.0)];
    h.session().lock().selected_keys = keys.clone();
    let mut tl = h.bars();
    // Alt-drag the last keyframe from 2 s to 4 s: the first stays, the timing doubles.
    let from = bar_key(&tl, &keys[2]);
    let to = pos2(x_of(&tl, 4.0), from.y);
    let r = h.drag(&mut tl, from, to, alt());
    assert_eq!(r.invocations.len(), 1, "one command, one undo step");
    assert_eq!(r.invocations[0].id, "key.edit");
    h.apply(&r);
    assert_eq!(h.times(ROT), vec![0, 2 * SEC, 4 * SEC]);
    assert_eq!(
        h.spec(ROT).keyframes[&Time(2 * SEC)].value,
        Value::Float(45.0),
        "values stay"
    );
    assert_eq!(
        h.session().lock().selected_keys,
        vec![h.key(ROT, 0.0), h.key(ROT, 2.0), h.key(ROT, 4.0)]
    );
    h.undo();
    assert_eq!(h.times(ROT), vec![0, SEC, 2 * SEC]);
    // Alt-dragging the first keyframe scales about the last one.
    h.session().lock().selected_keys = keys.clone();
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let from = bar_key(&tl, &keys[0]);
    let to = pos2(x_of(&tl, 1.0), from.y);
    let r = h.drag(&mut tl, from, to, alt());
    h.apply(&r);
    assert_eq!(h.times(ROT), vec![SEC, SEC + SEC / 2, 2 * SEC]);
}

#[test]
fn cmd_click_on_a_layer_bar_keyframe_converts_its_interpolation() {
    let mut h = H::new();
    h.keys(ROT, &[(0.0, float(0.0)), (1.0, float(90.0))]);
    let k = h.key(ROT, 0.0);
    let mut tl = h.bars();
    let p = bar_key(&tl, &k);
    // Linear → Auto Bezier.
    let r = h.click(&mut tl, p, cmd());
    h.apply(&r);
    let kf = h.spec(ROT).keyframes[&Time::ZERO].clone();
    assert!(kf.flags.temporal_auto_bezier, "{kf:?}");
    assert_eq!(kf.interp_out, Interpolation::Bezier);
    assert!(
        h.session().lock().selected_keys.is_empty(),
        "Cmd-click does not select"
    );
    // Bezier → Linear.
    let r = h.click(&mut tl, p, cmd());
    h.apply(&r);
    assert_eq!(
        h.spec(ROT).keyframes[&Time::ZERO].interp_out,
        Interpolation::Linear
    );
    // Cmd+Alt: Linear → Hold, and back.
    let r = h.click(&mut tl, p, cmd() | alt());
    h.apply(&r);
    let kf = h.spec(ROT).keyframes[&Time::ZERO].clone();
    assert_eq!(
        (kf.interp_in, kf.interp_out),
        (Interpolation::Hold, Interpolation::Hold)
    );
    h.undo();
    assert_eq!(
        h.spec(ROT).keyframes[&Time::ZERO].interp_out,
        Interpolation::Linear
    );
    // Shift-click toggles the selection.
    h.click(&mut tl, p, Modifiers::SHIFT);
    assert_eq!(h.session().lock().selected_keys, vec![k.clone()]);
    h.click(&mut tl, p, Modifiers::SHIFT);
    assert!(h.session().lock().selected_keys.is_empty());
}

#[test]
fn cmd_click_on_a_selected_keyframe_converts_the_whole_selection() {
    let mut h = H::new();
    h.keys(
        ROT,
        &[(0.0, float(0.0)), (1.0, float(90.0)), (2.0, float(0.0))],
    );
    let keys = vec![h.key(ROT, 0.0), h.key(ROT, 1.0), h.key(ROT, 2.0)];
    h.session().lock().selected_keys = keys.clone();
    let mut tl = h.bars();
    let p = bar_key(&tl, &keys[1]);
    let r = h.click(&mut tl, p, cmd());
    assert_eq!(r.invocations.len(), 1, "one step");
    h.apply(&r);
    assert!(
        h.spec(ROT)
            .keyframes
            .values()
            .all(|k| k.flags.temporal_auto_bezier),
        "all three became Auto Bezier (R1, AE 26)"
    );
}

#[test]
fn alt_pressed_after_mouse_down_still_moves() {
    let mut h = H::new();
    h.keys(
        ROT,
        &[(0.0, float(0.0)), (1.0, float(45.0)), (2.0, float(90.0))],
    );
    let keys = vec![h.key(ROT, 0.0), h.key(ROT, 1.0), h.key(ROT, 2.0)];
    h.session().lock().selected_keys = keys.clone();
    let mut tl = h.bars();
    let from = bar_key(&tl, &keys[2]);
    let to = pos2(x_of(&tl, 4.0), from.y);
    // Press without Alt, then hold Alt while dragging: a rigid move (AE 26).
    h.frame(&mut tl, vec![Event::PointerMoved(from)], Modifiers::NONE);
    h.frame(
        &mut tl,
        vec![button(from, true, Modifiers::NONE)],
        Modifiers::NONE,
    );
    for i in 1..=6 {
        let p = from + (to - from) * (i as f32 / 6.0);
        h.frame(&mut tl, vec![Event::PointerMoved(p)], alt());
    }
    let r = h.frame(&mut tl, vec![button(to, false, alt())], alt());
    assert_eq!(r.invocations[0].id, "key.move");
    h.apply(&r);
    assert_eq!(h.times(ROT), vec![2 * SEC, 3 * SEC, 4 * SEC]);
}

#[test]
fn keyframe_velocity_shows_linear_sides_as_ae_does() {
    let mut h = H::new();
    h.keys(ROT, &[(0.0, float(0.0)), (2.0, float(90.0))]);
    let d = crate::timeline::VelocityDialog::new(&h.stage, vec![h.key(ROT, 0.0)]).unwrap();
    // Linear: the segment's speed (45 °/s) and 16.667 % influence.
    assert!(
        (d.ease_out[0].speed - 45.0).abs() < 1e-6,
        "{:?}",
        d.ease_out
    );
    assert!((d.ease_out[0].influence - 100.0 / 6.0).abs() < 1e-6);
    // Scale: one row per dimension, Lock Dimensions on.
    h.keys(
        "transform:scale",
        &[(0.0, vec3(100.0, 100.0)), (1.0, vec3(200.0, 100.0))],
    );
    let d = crate::timeline::VelocityDialog::new(&h.stage, vec![h.key("transform:scale", 0.0)])
        .unwrap();
    assert!(d.lock_dims && d.ease_out.len() >= 2);
    assert!((d.ease_out[0].speed - 100.0).abs() < 1e-6 && d.ease_out[1].speed.abs() < 1e-6);
}

#[test]
fn keyframe_labels_and_label_groups() {
    use crate::actions::ids;
    let mut h = H::new();
    h.keys(
        ROT,
        &[(0.0, float(0.0)), (1.0, float(90.0)), (2.0, float(0.0))],
    );
    h.keys(POS, &[(0.0, vec3(0.0, 0.0)), (1.0, vec3(10.0, 0.0))]);
    let labelled = [h.key(ROT, 0.0), h.key(ROT, 2.0), h.key(POS, 1.0)];
    let edits: Vec<Json> = labelled
        .iter()
        .map(|k| json!({"key": k, "label": 3}))
        .collect();
    h.run("key.edit", json!({ "edits": edits }));
    assert_eq!(h.spec(ROT).keyframes[&Time::ZERO].label, 3);
    let session = h.session();
    crate::timeline::select_label_group(&h.stage, &session, &labelled[0]);
    let mut sel = session.lock().selected_keys.clone();
    sel.sort_by_key(|k| (k.attr.clone(), k.time));
    let mut want = labelled.to_vec();
    want.sort_by_key(|k| (k.attr.clone(), k.time));
    assert_eq!(sel, want);
    // Edit > Select Keyframe Label Group ▸ On All Layers, from one labelled key.
    let mut tl = h.bars();
    session.lock().selected_keys = vec![labelled[2].clone()];
    h.action(
        &mut tl,
        Invocation::with_params(ids::SELECT_KEY_LABEL_GROUP, json!({"scope": "all_layers"})),
    );
    assert_eq!(session.lock().selected_keys.len(), 3);
}

#[test]
fn keyframe_interpolation_dialog_sets_temporal_spatial_and_roving() {
    let mut h = H::new();
    h.keys(
        POS,
        &[
            (0.0, vec3(0.0, 0.0)),
            (1.0, vec3(100.0, 0.0)),
            (2.0, vec3(100.0, 100.0)),
        ],
    );
    let keys = vec![h.key(POS, 0.0), h.key(POS, 1.0), h.key(POS, 2.0)];
    h.session().lock().selected_keys = keys.clone();
    let mut tl = h.bars();
    let r = h.action(
        &mut tl,
        Invocation::new(crate::actions::ids::KEY_INTERPOLATION),
    );
    assert!(
        r.invocations.is_empty(),
        "the dialog opens; nothing changes yet"
    );
    {
        let s = h.session();
        let mut s = s.lock();
        let Some(crate::timeline::KeyDialog::Interpolation(d)) = &mut s.key_dialog else {
            panic!("Keyframe Interpolation is open");
        };
        d.temporal = 3; // Continuous Bezier
        d.spatial = 2; // Bezier
        d.roving = 1; // Rove Across Time
    }
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let r = h.frame(&mut tl, vec![press(egui::Key::Enter)], Modifiers::NONE);
    assert_eq!(r.invocations.len(), 1, "OK is one command");
    assert_eq!(r.invocations[0].id, "key.edit");
    assert!(h.session().lock().key_dialog.is_none());
    h.apply(&r);
    let spec = h.spec(POS);
    let ks: Vec<&bae_model::Keyframe> = spec.keyframes.values().collect();
    assert_eq!(ks.len(), 3);
    for k in &ks {
        assert_eq!(
            (k.interp_in, k.interp_out),
            (Interpolation::Bezier, Interpolation::Bezier)
        );
        assert!(k.flags.temporal_continuous && !k.flags.temporal_auto_bezier);
        assert!(!k.flags.spatial_auto_bezier && !k.flags.spatial_continuous);
    }
    // Bezier from Linear starts from the automatic tangents of the corner key.
    assert!(
        ks[1].spatial_out.is_some_and(|t| t != [0.0; 3]),
        "{:?}",
        ks[1]
    );
    assert!(!ks[0].flags.roving && ks[1].flags.roving && !ks[2].flags.roving);
    h.undo();
    let spec = h.spec(POS);
    assert!(
        spec.keyframes
            .values()
            .all(|k| k.interp_out == Interpolation::Linear && !k.flags.roving)
    );
}

#[test]
fn keyframe_dialogs_cancel_with_esc_and_need_selected_keys() {
    let mut h = H::new();
    h.keys(ROT, &[(0.0, float(0.0)), (1.0, float(90.0))]);
    let mut tl = h.bars();
    // Nothing selected: the action does nothing.
    h.action(
        &mut tl,
        Invocation::new(crate::actions::ids::KEY_INTERPOLATION),
    );
    assert!(h.session().lock().key_dialog.is_none());
    h.session().lock().selected_keys = vec![h.key(ROT, 0.0)];
    h.action(&mut tl, Invocation::new(crate::actions::ids::KEY_VELOCITY));
    assert!(h.session().lock().key_dialog.is_some());
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let r = h.frame(&mut tl, vec![press(egui::Key::Escape)], Modifiers::NONE);
    assert!(r.invocations.is_empty());
    assert!(h.session().lock().key_dialog.is_none());
}

#[test]
fn keyframe_velocity_dialog_sets_every_selected_key() {
    let mut h = H::new();
    h.keys(
        ROT,
        &[(0.0, float(0.0)), (1.0, float(90.0)), (2.0, float(0.0))],
    );
    let keys = vec![h.key(ROT, 0.0), h.key(ROT, 1.0)];
    h.session().lock().selected_keys = keys.clone();
    let mut tl = h.bars();
    h.action(&mut tl, Invocation::new(crate::actions::ids::KEY_VELOCITY));
    {
        let s = h.session();
        let mut s = s.lock();
        let Some(crate::timeline::KeyDialog::Velocity(d)) = &mut s.key_dialog else {
            panic!("Keyframe Velocity is open");
        };
        d.ease_in[0] = bae_model::Ease {
            speed: 0.0,
            influence: 75.0,
        };
        d.ease_out[0] = bae_model::Ease {
            speed: 45.0,
            influence: 50.0,
        };
        d.continuous = false;
    }
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let r = h.frame(&mut tl, vec![press(egui::Key::Enter)], Modifiers::NONE);
    assert_eq!(r.invocations.len(), 1);
    h.apply(&r);
    let spec = h.spec(ROT);
    for t in [Time::ZERO, Time(SEC)] {
        let k = &spec.keyframes[&t];
        assert_eq!(k.interp_out, Interpolation::Bezier);
        assert_eq!(k.ease_out[0].speed, 45.0);
        assert_eq!(k.ease_out[0].influence, 50.0);
        assert_eq!(k.ease_in[0].influence, 75.0);
    }
    assert_eq!(
        spec.keyframes[&Time(2 * SEC)].interp_in,
        Interpolation::Linear,
        "unselected keys stay"
    );
    h.undo();
    assert!(
        h.spec(ROT)
            .keyframes
            .values()
            .all(|k| k.interp_out == Interpolation::Linear)
    );
}

#[test]
fn select_equal_previous_and_following_keyframes() {
    use crate::timeline::Related;
    let mut h = H::new();
    h.keys(
        ROT,
        &[
            (0.0, float(0.0)),
            (1.0, float(90.0)),
            (2.0, float(0.0)),
            (3.0, float(45.0)),
        ],
    );
    let session = h.session();
    let clicked = h.key(ROT, 2.0);
    crate::timeline::select_related(&h.stage, &session, &clicked, Related::Equal);
    assert_eq!(
        session.lock().selected_keys,
        vec![h.key(ROT, 0.0), h.key(ROT, 2.0)]
    );
    crate::timeline::select_related(&h.stage, &session, &clicked, Related::Previous);
    assert_eq!(
        session.lock().selected_keys,
        vec![h.key(ROT, 0.0), h.key(ROT, 1.0), h.key(ROT, 2.0)]
    );
    crate::timeline::select_related(&h.stage, &session, &clicked, Related::Following);
    assert_eq!(
        session.lock().selected_keys,
        vec![h.key(ROT, 2.0), h.key(ROT, 3.0)]
    );
}

#[test]
fn rove_across_time_needs_inner_spatial_keyframes() {
    let mut h = H::new();
    h.keys(
        POS,
        &[
            (0.0, vec3(0.0, 0.0)),
            (1.0, vec3(100.0, 0.0)),
            (2.0, vec3(100.0, 100.0)),
        ],
    );
    h.keys(
        ROT,
        &[(0.0, float(0.0)), (1.0, float(9.0)), (2.0, float(0.0))],
    );
    let st = &h.stage;
    assert_eq!(
        crate::timeline::rove_state(st, &[h.key(POS, 1.0)]),
        (true, false)
    );
    assert!(
        !crate::timeline::rove_state(st, &[h.key(POS, 0.0)]).0,
        "first key"
    );
    assert!(
        !crate::timeline::rove_state(st, &[h.key(ROT, 1.0)]).0,
        "not spatial"
    );
    assert!(!crate::timeline::rove_state(st, &[]).0);
}

/// #551: marquee two keys, drag one, F9: the ease applies to both moved keys
/// as its own undo step (timeline and Graph Editor), whatever panels draw
/// between the drag and the move.
#[test]
fn easy_ease_after_dragging_marquee_selected_keys() {
    for graph in [false, true] {
        let mut h = H::new();
        let (t0, t1) = (62.0 / 30.0, 242.0 / 30.0);
        h.keys(POS, &[(t0, vec3(960.0, 540.0)), (t1, vec3(1500.0, 540.0))]);
        let mut tl = if graph { h.graph() } else { h.bars() };
        let keys = vec![h.key(POS, t0), h.key(POS, t1)];
        let (a, b) = if graph {
            (key_pos(&mut tl, &keys[0], 0), key_pos(&mut tl, &keys[1], 0))
        } else {
            (bar_key(&tl, &keys[0]), bar_key(&tl, &keys[1]))
        };
        // Marquee from empty space around both keys.
        let from = pos2(a.x - 20.0, a.y.min(b.y) - 8.0);
        let to = pos2(b.x + 20.0, a.y.max(b.y) + 8.0);
        let r = h.drag(&mut tl, from, to, Modifiers::NONE);
        h.apply(&r);
        let mut sel = h.session().lock().selected_keys.clone();
        sel.sort_by_key(|k| k.time);
        assert_eq!(sel, keys, "graph {graph}: marquee selects both");
        // Drag the first key about a second to the right.
        let from = if graph {
            key_pos(&mut tl, &keys[0], 0)
        } else {
            bar_key(&tl, &keys[0])
        };
        let to = pos2(x_of(&tl, t0 + 1.0), from.y);
        let r = h.drag(&mut tl, from, to, Modifiers::NONE);
        // A panel drawn after the Timeline in the same frame syncs the session
        // before the queued move has run: the selection must survive it.
        h.session().lock().sync(&h.stage);
        assert_eq!(
            h.session().lock().selected_keys.len(),
            2,
            "graph {graph}: kept"
        );
        h.apply(&r);
        let times = h.times(POS);
        assert!(
            times[0] > (t0 * SEC as f64) as i64,
            "graph {graph}: moved {times:?}"
        );
        let sel = h.session().lock().selected_keys.clone();
        for k in &sel {
            assert!(
                h.spec(POS).keyframes.contains_key(&k.time),
                "graph {graph}: selection points at a key: {k:?} in {times:?}"
            );
        }
        assert_eq!(sel.len(), 2, "graph {graph}: both stay selected");
        h.frame(&mut tl, Vec::new(), Modifiers::NONE);
        // F9.
        let r = h.action(
            &mut tl,
            Invocation::with_params(crate::actions::ids::EASE, json!({"mode": "easy_ease"})),
        );
        assert_eq!(r.invocations.len(), 1, "graph {graph}: {:?}", r.invocations);
        assert_eq!(r.invocations[0].id, "key.ease");
        h.apply(&r);
        assert!(
            h.spec(POS)
                .keyframes
                .values()
                .all(|k| k.interp_in == Interpolation::Bezier
                    && k.interp_out == Interpolation::Bezier),
            "graph {graph}: eased"
        );
        h.undo();
        assert!(
            h.spec(POS)
                .keyframes
                .values()
                .all(|k| k.interp_out == Interpolation::Linear),
            "graph {graph}: undo takes the ease back, not the drag"
        );
        assert_eq!(h.times(POS), times, "graph {graph}: the drag stays");
    }
}

/// Sequence Layers opens its dialog and OK sequences the selected layers in
/// one command; a Shift-click on the ruler snaps the CTI to a keyframe (AE).
#[test]
fn sequence_layers_dialog_and_cti_snap() {
    let mut h = H::new();
    let comp = h.comp.clone();
    let a = h.layer.clone();
    let b = path(&h.run("layer.create", json!({"comp": comp, "kind": "solid"}))["path"]);
    h.keys(ROT, &[(1.0, float(0.0)), (2.0, float(90.0))]);
    let mut tl = h.bars();
    h.session().lock().selected_layers = vec![a.clone(), b.clone()];
    let r = h.action(
        &mut tl,
        Invocation::new(crate::actions::ids::SEQUENCE_LAYERS),
    );
    assert!(r.invocations.is_empty(), "the dialog opens first");
    {
        let s = h.session();
        let mut s = s.lock();
        let Some(crate::timeline::KeyDialog::Sequence(d)) = &mut s.key_dialog else {
            panic!("Sequence Layers is open");
        };
        d.overlap = true;
        d.transition = 2;
    }
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let r = h.frame(&mut tl, vec![press(egui::Key::Enter)], Modifiers::NONE);
    assert_eq!(r.invocations.len(), 1, "OK is one command");
    assert_eq!(r.invocations[0].id, "layer.sequence");
    assert_eq!(r.invocations[0].params["transition"], "cross_dissolve");
    h.apply(&r);
    assert_eq!(query::layer_timing(&h.stage, &b).in_point, Time(9 * SEC));

    h.session().lock().selected_layers = vec![a.clone()];
    h.painted_text = Some(Vec::new());
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let header_y = h
        .painted_text
        .as_ref()
        .unwrap()
        .iter()
        .find(|(s, _)| s == bae_ui::tr("Source Name"))
        .map(|(_, r)| r.center().y)
        .expect("column header");
    // On the ruler, above the column titles (their row holds the work area, AE).
    let p = pos2(x_of(&tl, 1.0) + 5.0, header_y - 18.0);
    h.click(&mut tl, p, Modifiers::SHIFT);
    assert_eq!(h.session().lock().time(&comp), Time(SEC), "snapped");
    h.click(&mut tl, p, Modifiers::NONE);
    assert_ne!(h.session().lock().time(&comp), Time(SEC));
}

/// AE's timeline keys: M / MM / F reveal masks under their groups, Alt+Shift+M
/// keys the mask path, Shift+J / K step through the selected property's
/// keyframes, Ctrl+Alt+A and Shift+F2 select and deselect what is shown.
#[test]
fn mask_reveals_mask_keys_and_keyframe_selection_shortcuts() {
    use crate::actions::ids;
    let mut h = H::new();
    let solid = h.layer.clone();
    let mask = path(
        &h.run(
            "mask.create",
            json!({"layer": solid, "kind": "rect", "position": [10.0, 10.0], "size": [20.0, 20.0]}),
        )["mask"],
    );
    h.keys(ROT, &[(1.0, float(0.0)), (2.0, float(90.0))]);
    h.keys(POS, &[(3.0, vec3(0.0, 0.0))]);
    let mut tl = h.bars();
    let reveal = |what: &str, add: bool| {
        Invocation::with_params(ids::REVEAL, json!({"what": what, "add": add}))
    };
    let shown = |h: &H, tl: &mut TimelinePanel| {
        let s = h.session();
        let s = s.lock();
        tl.prop_rows(&h.stage, &h.comp, &s)
    };
    // M: the mask's path under Mask 1 (AE has no row Masks above it); MM: all
    // four mask properties.
    h.action(&mut tl, reveal("mask_path", false));
    assert_eq!(shown(&h, &mut tl), vec![(mask.clone(), "path".to_owned())]);
    {
        let s = h.session();
        let s = s.lock();
        let groups = tl.group_rows(&h.stage, &h.comp, &s);
        assert_eq!(groups, [format!("{solid}#{mask}")]);
    }
    h.action(&mut tl, reveal("mask_path", false));
    assert_eq!(shown(&h, &mut tl).len(), 4, "MM");
    // F: MM has the feather listed, so the layer closes (AE); then the feather.
    h.action(&mut tl, reveal("mask_feather", false));
    assert!(shown(&h, &mut tl).is_empty());
    h.session().lock().last_reveal = None;
    h.action(&mut tl, reveal("mask_feather", false));
    assert_eq!(
        shown(&h, &mut tl),
        vec![(mask.clone(), "feather".to_owned())]
    );
    // Alt+Shift+M: a Mask Path keyframe now.
    h.session().lock().selected_layers = vec![solid.clone()];
    let r = h.action(
        &mut tl,
        Invocation::with_params(ids::TOGGLE_KEY, json!({"attr": "mask_path"})),
    );
    h.apply(&r);
    assert!(
        query::attr_spec(&h.stage, &mask, "path").is_some_and(|s| s.is_animated()),
        "mask path keyed"
    );
    // Shift+K on the selected Rotation: 1 s, 2 s, then stays (Position's 3 s key
    // is not selected).
    h.session().lock().selected_props = vec![(solid.clone(), ROT.to_owned())];
    let now = |h: &H| h.session().lock().time(&h.comp);
    for want in [1.0, 2.0, 2.0] {
        h.action(&mut tl, Invocation::new(ids::NEXT_SELECTED_KEY));
        assert_eq!(now(&h), Time::from_seconds(want));
    }
    h.action(&mut tl, Invocation::new(ids::PREV_SELECTED_KEY));
    assert_eq!(now(&h), Time::from_seconds(1.0));
    // U, then Ctrl+Alt+A: every shown keyframe; Shift+F2 deselects them.
    h.session().lock().reveal.clear();
    h.action(&mut tl, reveal("animated", false));
    h.action(&mut tl, Invocation::new(ids::SELECT_VISIBLE_KEYS));
    let selected = h.session().lock().selected_keys.len();
    assert!(selected >= 3, "{selected}");
    {
        let s = h.session();
        let mut s = s.lock();
        s.selected_groups = vec![format!("{}#effects", h.layer)];
        s.selected_effects = vec![h.layer.child("effects").unwrap()];
    }
    h.action(&mut tl, Invocation::new(ids::DESELECT_KEYS));
    let s = h.session();
    let s = s.lock();
    assert!(s.selected_keys.is_empty());
    assert!(s.selected_props.is_empty());
    assert!(s.selected_groups.is_empty() && s.selected_effects.is_empty());
    assert!(!s.selected_layers.is_empty(), "the layers stay selected");
}

/// Ctrl+Down / Ctrl+Shift+Up select through the stack, numpad 3 picks layer 3,
/// Alt+PageDown nudges layers, Alt+Shift+Right nudges keyframes 10 frames,
/// numpad + rotates, Ctrl+Alt+numpad − lowers the opacity (AE).
#[test]
fn layer_selection_and_nudge_shortcuts() {
    use crate::actions::ids;
    let mut h = H::new();
    let comp = h.comp.clone();
    let solid = h.layer.clone();
    h.keys(ROT, &[(1.0, float(0.0)), (2.0, float(90.0))]);
    let b = path(&h.run("layer.create", json!({"comp": comp, "kind": "null"}))["path"]);
    let c = path(&h.run("layer.create", json!({"comp": comp, "kind": "null"}))["path"]);
    // Stack: c, b, solid.
    let mut tl = h.bars();
    let run = |h: &mut H, tl: &mut TimelinePanel, id: &str, params: Json| {
        let r = h.action(tl, Invocation::with_params(id, params));
        h.apply(&r);
    };
    let selected = |h: &H| h.session().lock().selected_layers.clone();
    h.session().lock().selected_layers = vec![c.clone()];
    run(
        &mut h,
        &mut tl,
        ids::SELECT_NEXT_LAYER,
        json!({"add": false}),
    );
    assert_eq!(selected(&h), vec![b.clone()]);
    run(
        &mut h,
        &mut tl,
        ids::SELECT_PREV_LAYER,
        json!({"add": true}),
    );
    assert_eq!(selected(&h), vec![b.clone(), c.clone()]);
    run(&mut h, &mut tl, ids::SELECT_LAYER_N, json!({"index": 3}));
    assert_eq!(selected(&h), vec![solid.clone()]);
    run(
        &mut h,
        &mut tl,
        ids::SELECT_LAYER_N,
        json!({"index": 1, "toggle": true}),
    );
    assert_eq!(selected(&h), vec![solid.clone(), c.clone()]);
    // Alt+PageDown: one frame later.
    h.session().lock().selected_layers = vec![b.clone()];
    run(&mut h, &mut tl, ids::NUDGE_TIME, json!({"frames": 1}));
    assert_eq!(query::layer_timing(&h.stage, &b).start_time, Time(SEC / 30));
    // Alt+Shift+Right on the 1 s key: 10 frames later, still selected.
    h.session().lock().selected_keys = vec![h.key(ROT, 1.0)];
    run(&mut h, &mut tl, ids::NUDGE_KEYS, json!({"frames": 10}));
    let moved = Time::from_seconds(1.0) + Time(10 * SEC / 30);
    assert!(h.spec(ROT).keyframes.contains_key(&moved));
    assert_eq!(h.session().lock().selected_keys[0].time, moved);
    // Numpad +: rotation +1° at the CTI (a key, Rotation is animated);
    // Ctrl+Alt+numpad −: opacity 99 %.
    h.session().lock().selected_layers = vec![solid.clone()];
    run(&mut h, &mut tl, ids::NUDGE_ROTATION, json!({"delta": 1}));
    assert_eq!(
        h.spec(ROT)
            .keyframes
            .get(&Time::ZERO)
            .map(|k| k.value.clone()),
        Some(Value::Float(1.0))
    );
    run(&mut h, &mut tl, ids::NUDGE_OPACITY, json!({"delta": -1}));
    assert_eq!(
        h.stage
            .prim(&solid)
            .and_then(|v| query::static_value(&v, "transform:opacity")),
        Some(Value::Float(99.0))
    );
}

/// Edit ▸ Paste Reversed Keyframes (Mac Cmd+Shift+V): the copied keyframes
/// pasted at the current time in reverse order.
#[test]
fn paste_reversed_keyframes_reverses_the_copied_keys() {
    use crate::actions::ids;
    let mut h = H::new();
    let layer = h.layer.clone();
    h.keys(ROT, &[(0.0, float(10.0)), (1.0, float(90.0))]);
    let mut tl = h.bars();
    {
        let session = h.session();
        let mut s = session.lock();
        s.selected_layers = vec![layer.clone()];
        s.selected_keys = vec![h.key(ROT, 0.0), h.key(ROT, 1.0)];
    }
    h.action(&mut tl, Invocation::new(ids::COPY));
    {
        let session = h.session();
        let mut s = session.lock();
        s.selected_keys.clear();
        let info = query::comp_info(&h.stage, &h.comp).unwrap();
        s.set_time(&info, Time::from_seconds(3.0));
    }
    let r = h.action(&mut tl, Invocation::new(ids::PASTE_REVERSED));
    h.apply(&r);
    let keys = h.spec(ROT).keyframes;
    assert_eq!(keys[&Time::from_seconds(3.0)].value, Value::Float(90.0));
    assert_eq!(keys[&Time::from_seconds(4.0)].value, Value::Float(10.0));
}

/// AE: a closed group whose properties have keyframes shows them as gray
/// summary dots on its row.
#[test]
fn closed_groups_summarize_their_keyframes() {
    let mut h = H::new();
    h.keys(ROT, &[(1.0, float(0.0)), (2.0, float(90.0))]);
    let layer = h.layer.clone();
    let mut tl = TimelinePanel::default();
    h.session().lock().reveal.clear();
    tl.expanded.insert(layer.to_string());
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let transform = format!("{layer}#transform");
    let summary = |tl: &TimelinePanel| {
        tl.last_summary
            .iter()
            .find(|(g, _)| *g == transform)
            .map(|(_, t)| t.iter().map(|t| t.as_seconds()).collect::<Vec<_>>())
    };
    assert_eq!(summary(&tl), Some(vec![1.0, 2.0]));
    tl.expanded.insert(transform.clone());
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    assert_eq!(
        summary(&tl),
        None,
        "an open group shows its properties' keys instead"
    );
}

/// AE: double-clicking a keyframe opens its property's value dialog for that
/// keyframe, wherever the current time is.
#[test]
fn double_clicking_a_keyframe_edits_its_value() {
    let mut h = H::new();
    h.keys(ROT, &[(1.0, float(0.0)), (2.0, float(90.0))]);
    let mut tl = h.bars();
    let key = h.key(ROT, 2.0);
    let at = tl
        .last_keys
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, p)| *p)
        .expect("drawn");
    h.click(&mut tl, at, Modifiers::NONE);
    h.click(&mut tl, at, Modifiers::NONE);
    assert!(
        crate::dialogs::shared(&h.resources).is_open(),
        "the Rotation dialog"
    );
    assert_eq!(
        h.session().lock().time(&h.comp),
        Time::ZERO,
        "the current time stays"
    );
    assert_eq!(h.session().lock().selected_keys, [key]);
    crate::dialogs::shared(&h.resources).lock().open = None;
}

/// AE 26.2: Alt/Option-click two keyframes and the Info panel shows the
/// duration between them ("Duration between keyframes:" / 0:00:02:00); the
/// selection stays.
#[test]
fn alt_click_two_keyframes_reports_the_duration_between_them() {
    let mut h = H::new();
    h.keys(ROT, &[(1.0, float(0.0)), (3.0, float(90.0))]);
    let mut tl = h.bars();
    let (a, b) = (
        bar_key(&tl, &h.key(ROT, 1.0)),
        bar_key(&tl, &h.key(ROT, 3.0)),
    );
    h.click(&mut tl, a, alt());
    assert!(h.session().lock().info.note.is_none());
    h.click(&mut tl, b, alt());
    let s = h.session();
    let s = s.lock();
    assert!(s.selected_keys.is_empty());
    let (layers, note) = s.info.note.clone().expect("a note");
    assert_eq!(layers, s.selected_layers);
    assert_eq!(note, "Duration between keyframes:\n0:00:02:00");
}

/// Sound turned into keyframes has one for every frame (#2542). Drawn each as a
/// widget they took the panel 90 ms a frame; now those that would cover each
/// other are drawn once, and only those near the pointer answer to it. Which
/// ones a click, a box or a menu gets stays the same.
#[test]
fn a_keyframe_every_frame_stays_fast_and_selectable() {
    let mut h = H::new();
    // 3 minutes at 60 fps.
    h.comp = path(
        &h.run(
            "comp.create",
            json!({"width": 640, "height": 360, "fps": 60, "duration": Time::from_seconds(180.0)}),
        )["path"],
    );
    let comp = h.comp.clone();
    h.layer = path(&h.run("layer.create", json!({"comp": comp, "kind": "solid"}))["path"]);
    h.session().lock().open_comp(&comp);
    let layer = h.layer.clone();
    let at = |i: i64| Time(Time::FLICKS_PER_SECOND / 60 * i);
    let mut spec = bae_model::AttrSpec::default();
    for i in 0..10_800 {
        let value = Value::Float((i % 90) as f64);
        spec.keyframes
            .insert(at(i), bae_model::Keyframe::linear(value));
    }
    let author = h.author.clone();
    h.stage
        .transact(&author, "keys", |tx| {
            tx.apply(bae_model::Op::SetAttr {
                path: layer.clone(),
                attr: ROT.into(),
                spec: Some(spec),
            })
        })
        .unwrap();
    assert_eq!(h.spec(ROT).keyframes.len(), 10_800);
    let mut tl = h.bars();
    let drawn = tl.last_keys.clone();
    assert!((300..2_000).contains(&drawn.len()), "{} drawn", drawn.len());
    let gaps = drawn.windows(2).map(|k| k[1].1.x - k[0].1.x);
    assert!(gaps.clone().fold(0.0, f32::max) < 2.0, "without a gap");
    assert!(gaps.fold(9.0, f32::min) >= 1.0);

    // A click selects the one under the pointer.
    let (key, place) = drawn[drawn.len() / 2].clone();
    h.click(&mut tl, place, Modifiers::NONE);
    assert_eq!(h.session().lock().selected_keys, [key]);
    // Its menu stays when the pointer is in it, away from the keyframe.
    h.frame(&mut tl, vec![Event::PointerMoved(place)], Modifiers::NONE);
    for pressed in [true, false] {
        let event = Event::PointerButton {
            pos: place,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        h.frame(&mut tl, vec![event], Modifiers::NONE);
    }
    for _ in 0..3 {
        let away = place + vec2(60.0, 80.0);
        h.frame(&mut tl, vec![Event::PointerMoved(away)], Modifiers::NONE);
        assert!(egui::Popup::is_any_open(&h.ctx), "the menu is open");
    }
    h.frame(&mut tl, vec![press(egui::Key::Escape)], Modifiers::NONE);
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);

    // A box selects every keyframe it covers, also those drawn as one.
    let (from, to) = (drawn[100].1, drawn[200].1);
    let up = vec2(0.0, 40.0);
    h.drag(&mut tl, from + up, to - vec2(0.0, 2.0), Modifiers::NONE);
    let selected = h.session().lock().selected_keys.len() as f32;
    let share = (to.x - from.x) / (drawn[drawn.len() - 1].1.x - drawn[0].1.x);
    assert!(
        (selected / (10_800.0 * share) - 1.0).abs() < 0.15,
        "{selected} selected"
    );
    // All selected, the panel is as fast: each look for a keyframe among the
    // selected ones went through them all.
    let all: Vec<KeyRef> = (0..10_800)
        .map(|i| KeyRef::new(layer.clone(), ROT, at(i)))
        .collect();
    h.session().lock().selected_keys = all;
    let start = std::time::Instant::now();
    for _ in 0..5 {
        h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    }
    let each = start.elapsed() / 5;
    assert!(each.as_millis() < 250, "{each:?} a frame");
}

/// AE 26.2.1: a keyframe less than half a frame from the current time is the one there: the
/// diamond shows it and takes it away, and the arrows go past it to the next one's frame.
#[test]
fn the_navigator_takes_a_keyframe_beside_the_frame_for_the_frames() {
    let mut h = H::new();
    let frame = 1.0 / 30.0;
    h.keys(
        ROT,
        &[
            (0.0, float(0.0)),
            (1.0 + 0.3 * frame, float(45.0)),
            (2.0 - 0.3 * frame, float(90.0)),
        ],
    );
    let info = query::comp_info(&h.stage, &h.comp).unwrap();
    h.session().lock().set_time(&info, Time::from_seconds(1.0));
    let mut tl = h.bars();
    let at = tl.last_swept[0].2.center();
    let r = h.click(&mut tl, at + vec2(13.0, 0.0), Modifiers::NONE);
    assert!(r.invocations.is_empty());
    assert_eq!(h.session().lock().time(&h.comp), Time::from_seconds(2.0));
    h.session().lock().set_time(&info, Time::from_seconds(1.0));
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let r = h.click(&mut tl, at, Modifiers::NONE);
    assert_eq!(r.invocations[0].id, "key.delete");
    h.apply(&r);
    assert_eq!(h.times(ROT).len(), 2);
}

#[test]
fn gaps_visible_label_groups_ignore_closed_rows() {
    use crate::actions::ids;
    use crate::session::Reveal;
    let mut h = H::new();
    h.keys(POS, &[(0.0, vec3(10.0, 20.0)), (1.0, vec3(20.0, 30.0))]);
    h.keys(ROT, &[(0.0, float(30.0))]);
    let first = h.key(POS, 0.0);
    let hidden = h.key(ROT, 0.0);
    let layer = h.layer.clone();
    h.layer = path(&h.run("layer.create", json!({"comp": h.comp, "kind":"solid"}))["path"]);
    h.keys(POS, &[(0.0, vec3(10.0, 20.0))]);
    let other = h.key(POS, 0.0);
    let edits = [&first, &hidden, &other].map(|key| json!({"key":key, "label":3}));
    h.run("key.edit", json!({"edits": edits}));
    let mut tl = TimelinePanel::default();
    let session = h.session();
    for target in [&layer, &h.layer] {
        session
            .lock()
            .reveal
            .insert(target.clone(), Reveal::Attrs(vec![POS.into()]));
    }
    session.lock().selected_layers = vec![layer];
    for (scope, count) in [
        ("visible_selected_layers", 1),
        ("visible_all_layers", 2),
        ("all_layers", 3),
    ] {
        session.lock().selected_keys = vec![first.clone()];
        h.action(
            &mut tl,
            Invocation::with_params(ids::SELECT_KEY_LABEL_GROUP, json!({"scope":scope})),
        );
        let keys = session.lock().selected_keys.clone();
        assert_eq!(keys.len(), count, "{scope}: {keys:?}");
        assert!(keys.contains(&first));
        assert_eq!(keys.contains(&hidden), count == 3);
        assert_eq!(keys.contains(&other), count > 1);
    }
}

#[test]
fn clicking_a_key_selects_the_layer_and_property_from_expanded_and_revealed_rows() {
    use crate::actions::ids;
    let mut h = H::new();
    let solid = h.layer.clone();
    let mask = path(
        &h.run(
            "mask.create",
            json!({"layer":solid,"kind":"rect","size":[120.,80.]}),
        )["mask"],
    );
    let shape = h.run(
        "shape.add",
        json!({"comp":h.comp,"kind":"rect","bezier":true,"size":[100.,80.]}),
    );
    let layer = path(&shape["layer"]);
    let group = path(&shape["group"]);
    let outline = h.stage.children(&group.child("contents").unwrap())[0].clone();
    for (p, attr) in [
        (&mask, "path"),
        (&mask, "feather"),
        (&solid, POS),
        (&outline, "path"),
    ] {
        h.run(
            "attr.set_animated",
            json!({"path":p,"attr":attr,"animated":true,"time":SEC}),
        );
    }
    let session = h.session();
    for (owner, p, attr, reveal) in [
        (&solid, &mask, "path", ""),
        (&solid, &mask, "path", "mask_path"),
        (&solid, &mask, "path", "animated"),
        (&solid, &mask, "feather", "animated"),
        (&solid, &solid, POS, "animated"),
        (&layer, &outline, "path", "animated"),
    ] {
        let mut tl = TimelinePanel::default();
        {
            let mut s = session.lock();
            s.deselect_all();
            s.reveal.clear();
            s.last_reveal = None;
            s.selected_layers.push(owner.clone());
        }
        if reveal.is_empty() {
            tl.expanded.insert(solid.to_string());
            tl.expanded.insert(format!("{solid}#masks"));
            tl.expanded.insert(format!("{solid}#{mask}"));
        } else {
            h.action(
                &mut tl,
                Invocation::with_params(ids::REVEAL, json!({"what":reveal,"add":false})),
            );
        }
        session.lock().deselect_all();
        h.frame(&mut tl, vec![], Modifiers::NONE);
        h.frame(&mut tl, vec![], Modifiers::NONE);
        let key = KeyRef::new(p.clone(), attr, Time(SEC));
        let at = bar_key(&tl, &key);
        let events = h.click(&mut tl, at, Modifiers::NONE);
        assert!(events.invocations.is_empty());
        let s = session.lock();
        assert_eq!(s.selected_keys, [key]);
        assert_eq!(
            s.selected_layers,
            std::slice::from_ref(owner),
            "{reveal} {attr}"
        );
        assert_eq!(s.selected_props, [(p.clone(), attr.to_owned())]);
        drop(s);
        let rows = bae_script::ScriptView::selection(&session);
        assert_eq!(rows.groups.contains(p), p != owner);
    }
}

#[test]
fn clicking_a_key_and_shift_clicking_another_matches_a_two_layer_marquee() {
    use crate::session::Reveal;
    let mut h = H::new();
    let a = h.layer.clone();
    let b = h.layer("solid");
    let keys = [&a, &b].map(|p| {
        h.run(
            "attr.set_animated",
            json!({"path":p,"attr":POS,"animated":true,"time":SEC}),
        );
        KeyRef::new(p.clone(), POS, Time(SEC))
    });
    let session = h.session();
    let mut tl = h.bars();
    {
        let mut s = session.lock();
        s.deselect_all();
        s.reveal.insert(b.clone(), Reveal::Animated);
    }
    h.frame(&mut tl, vec![], Modifiers::NONE);
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let [first, second] = keys.each_ref().map(|k| bar_key(&tl, k));
    let both = || {
        let s = session.lock();
        assert_eq!(s.selected_keys.len(), 2);
        for k in &keys {
            assert!(s.selected_keys.contains(k));
            assert!(s.selected_layers.contains(&k.path));
            assert!(s.selected_props.contains(&(k.path.clone(), POS.to_owned())));
        }
    };
    h.click(&mut tl, first, Modifiers::NONE);
    h.click(&mut tl, second, Modifiers::SHIFT);
    both();
    h.time += 0.6;
    h.click(&mut tl, second, Modifiers::SHIFT);
    assert_eq!(session.lock().selected_layers, [a, b]);
    assert_eq!(session.lock().selected_keys, &keys[..1]);
    session.lock().deselect_all();
    let top = first.min(second) - vec2(15., 6.);
    let bottom = first.max(second) + vec2(15., 6.);
    h.drag(&mut tl, top, bottom, Modifiers::NONE);
    both();
}

/// Ask the same command a panel calls, using this timeline as its live view.
fn read_timeline_selection(h: &mut H, source: &str) -> Json {
    use std::sync::Arc;
    let mut builder = bae_app::AppBuilder::new();
    builder.insert_resource::<Arc<dyn bae_script::ScriptView>>(Arc::new(h.session()));
    builder.add_module(bae_effects::EffectsModule);
    builder.add_module(bae_script::ScriptModule);
    let mut app = builder.build();
    let mut commands = CommandRegistry::with_builtins();
    commands
        .register_dyn(
            app.registry::<dyn bae_model::DynCommand>()
                .get(bae_script::RUN_SCRIPT)
                .unwrap(),
        )
        .unwrap();
    let report = commands
        .execute(
            &mut h.stage,
            &h.author,
            bae_script::RUN_SCRIPT,
            json!({"source":source}),
        )
        .unwrap()
        .output;
    assert!(report["error"].is_null(), "{report}");
    report["result"].clone()
}

fn read_key_rows(h: &mut H) -> Json {
    read_timeline_selection(
        h,
        r#"
        var c = app.project.activeItem, l = c.layer(1), t = l.property("ADBE Transform Group");
        var p = t.property("ADBE Rotate Z");
        [c.selectedLayers.length, c.selectedProperties.length, l.selectedProperties.length,
         l.selected, p.selected, p.selectedKeys.join(","), t.property("ADBE Position").selectedKeys.join(",")]
    "#,
    )
}

#[test]
fn shift_deselecting_the_last_slider_key_keeps_its_row_and_effect() {
    let mut h = H::new();
    super::reveal::with_effects(&mut h);
    let a = h.layer.clone();
    let slider = h.effect(&a, "ADBE Slider Control");
    let b = h.layer("solid");
    let attrs = [
        (&a, "transform:opacity"),
        (&b, "transform:scale"),
        (&slider, "param:0001"),
    ];
    for (path, attr) in attrs {
        h.run(
            "attr.set_animated",
            json!({"path":path,"attr":attr,"animated":true,"time":Time::from_seconds(1.)}),
        );
        let value = if path == &b {
            vec3(80., 90.)
        } else {
            float(50.)
        };
        for time in [2., 3.] {
            h.run(
                "attr.set_at",
                json!({"path":path,"attr":attr,"time":Time::from_seconds(time),"value":value}),
            );
        }
    }
    for layer in [&a, &b] {
        h.session()
            .lock()
            .reveal
            .insert(layer.clone(), crate::session::Reveal::Animated);
    }
    let mut tl = TimelinePanel::default();
    for _ in 0..2 {
        h.frame(&mut tl, vec![], Modifiers::NONE);
    }
    // AE 26.2.1: A3, A1, B2, B1, slider 2, slider 2 again.
    let clicks = [(0, 3.), (0, 1.), (1, 2.), (1, 1.), (2, 2.), (2, 2.)];
    for (i, (row, time)) in clicks.into_iter().enumerate() {
        let (path, attr) = attrs[row];
        let pos = bar_key(
            &tl,
            &KeyRef::new(path.clone(), attr, Time::from_seconds(time)),
        );
        h.time += 0.6;
        h.click(
            &mut tl,
            pos,
            if i == 0 {
                Modifiers::NONE
            } else {
                Modifiers::SHIFT
            },
        );
        if i < 4 {
            continue;
        }
        let result = read_timeline_selection(
            &mut h,
            r#"
            var c = app.project.activeItem, a = c.layer(2), g = a.property("ADBE Effect Parade").property(1);
            var p = g.property(1), rows = c.selectedProperties, names=[];
            for (var j=0; j<rows.length; j++) names.push(rows[j].matchName);
            [c.selectedLayers[0].index,g.selected,p.selected,p.selectedKeys.join(),p.keySelected(2),
             a.opacity.selectedKeys.join(), c.layer(1).scale.selectedKeys.join(),names.join()]
        "#,
        );
        assert_eq!(
            result,
            json!([
                2,
                true,
                true,
                if i == 4 { "2" } else { "" },
                i == 4,
                "1,3",
                "1,2",
                "ADBE Opacity,ADBE Slider Control,ADBE Slider Control-0001,ADBE Scale"
            ])
        );
        assert!(h.session().lock().selected_groups.is_empty());
    }
}

#[test]
fn shift_releases_keys_but_keeps_their_property_rows_and_layer() {
    let mut h = H::new();
    h.keys(ROT, &[(1.0, float(10.0)), (3.0, float(20.0))]);
    h.keys(POS, &[(1.0, vec3(10.0, 20.0)), (3.0, vec3(20.0, 30.0))]);
    let first = h.key(ROT, 1.0);
    h.run(
        "key.edit",
        json!({"edits":[{"key":first,"label":2},{"key":h.key(POS,3.0),"label":2}]}),
    );
    let mut tl = TimelinePanel::default();
    h.session()
        .lock()
        .reveal
        .insert(h.layer.clone(), crate::session::Reveal::Animated);
    for _ in 0..2 {
        h.frame(&mut tl, vec![], Modifiers::NONE);
    }
    let a = bar_key(&tl, &first);
    let b = bar_key(&tl, &h.key(ROT, 3.0));
    let c = bar_key(&tl, &h.key(POS, 1.0));
    let click = |h: &mut H, tl: &mut TimelinePanel, at, mods| {
        h.time += 0.6;
        h.click(tl, at, mods);
        read_key_rows(h)
    };
    assert_eq!(
        click(&mut h, &mut tl, a, Modifiers::NONE),
        json!([1, 1, 1, true, true, "1", ""])
    );
    assert_eq!(
        click(&mut h, &mut tl, b, Modifiers::SHIFT),
        json!([1, 1, 1, true, true, "1,2", ""])
    );
    assert_eq!(
        click(&mut h, &mut tl, c, Modifiers::SHIFT),
        json!([1, 2, 2, true, true, "1,2", "1"])
    );
    assert_eq!(
        click(&mut h, &mut tl, a, Modifiers::SHIFT),
        json!([1, 2, 2, true, true, "2", "1"])
    );
    assert_eq!(
        click(&mut h, &mut tl, b, Modifiers::SHIFT),
        json!([1, 2, 2, true, true, "", "1"])
    );
    assert_eq!(
        click(&mut h, &mut tl, c, Modifiers::SHIFT),
        json!([1, 2, 2, true, true, "", ""])
    );

    click(&mut h, &mut tl, a, Modifiers::NONE);
    h.action(
        &mut tl,
        Invocation::with_params(
            crate::actions::ids::SELECT_KEY_LABEL_GROUP,
            json!({"scope":"all_layers"}),
        ),
    );
    assert_eq!(
        read_key_rows(&mut h),
        json!([1, 2, 2, true, true, "1", "2"])
    );

    // A box in the outline explicitly selects the bottom property row and its layer.
    let low = if a.y > c.y { a } else { c };
    let other = if a.y > c.y {
        b
    } else {
        bar_key(&tl, &h.key(POS, 3.0))
    };
    h.drag(
        &mut tl,
        pos2(60.0, low.y + 80.0),
        pos2(low.x, low.y),
        Modifiers::NONE,
    );
    click(&mut h, &mut tl, low, Modifiers::SHIFT);
    let kept = click(&mut h, &mut tl, other, Modifiers::SHIFT);
    assert_eq!(kept, json!([1, 1, 1, true, a.y > c.y, "", ""]));
}

fn keyed_paths(h: &mut H) -> (PrimPath, PrimPath, PrimPath) {
    let mask = path(
        &h.run(
            "mask.create",
            json!({"layer":h.layer,"kind":"rect","size":[120.,80.]}),
        )["mask"],
    );
    let shape = h.run(
        "shape.add",
        json!({"comp":h.comp,"kind":"rect","bezier":true,"size":[100.,80.]}),
    );
    let layer = path(&shape["layer"]);
    let group = path(&shape["group"]);
    let outline = h.stage.children(&group.child("contents").unwrap())[0].clone();
    for p in [&mask, &outline] {
        h.run(
            "attr.set_animated",
            json!({"path":p,"attr":"path","animated":true,"time":SEC}),
        );
    }
    (mask, layer, outline)
}

#[test]
fn shift_releases_path_keys_but_keeps_both_path_groups() {
    let mut h = H::new();
    let (mask, layer, outline) = keyed_paths(&mut h);
    let mut tl = h.bars();
    let session = h.session();
    {
        let mut s = session.lock();
        s.deselect_all();
        s.reveal
            .insert(layer.clone(), crate::session::Reveal::Animated);
    }
    h.frame(&mut tl, vec![], Modifiers::NONE);
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let [a, b] =
        [&mask, &outline].map(|p| bar_key(&tl, &KeyRef::new(p.clone(), "path", Time(SEC))));
    h.click(&mut tl, a, Modifiers::NONE);
    for (at, count) in [(b, 2), (b, 1), (a, 0)] {
        h.time += 0.6;
        h.click(&mut tl, at, Modifiers::SHIFT);
        let rows = bae_script::ScriptView::selection(&session);
        assert_eq!(rows.keys.len(), count);
        assert_eq!(rows.layers.len(), 2);
        assert_eq!(rows.props.len(), 2);
        assert_eq!(rows.groups.len(), 2);
        assert!(rows.groups.contains(&mask) && rows.groups.contains(&outline));
        assert!(
            session.lock().selected_groups.is_empty(),
            "no whole objects for Delete"
        );
    }
}

fn keyed_pins(h: &mut H) -> [PrimPath; 2] {
    [40., 100.].map(|x| {
        let out = h.run(
            "puppet.add_pin",
            json!({"layer":h.layer,"pin_type":"position","at":[x,40.],"time":SEC}),
        );
        path(&out["pin"])
    })
}

#[test]
fn shift_releases_pin_keys_but_keeps_their_pin_groups() {
    let mut h = H::new();
    let pins = keyed_pins(&mut h);
    let mut tl = h.bars();
    let session = h.session();
    session.lock().deselect_all();
    let [a, b] = pins
        .each_ref()
        .map(|p| bar_key(&tl, &KeyRef::new(p.clone(), "position", Time(SEC))));
    for (at, mods, count, groups) in [
        (a, Modifiers::NONE, 1, 1),
        (b, Modifiers::SHIFT, 2, 2),
        (a, Modifiers::SHIFT, 1, 2),
        (b, Modifiers::SHIFT, 0, 2),
    ] {
        h.time += 0.6;
        h.click(&mut tl, at, mods);
        let rows = bae_script::ScriptView::selection(&session);
        assert_eq!(rows.keys.len(), count);
        assert_eq!(rows.layers, std::slice::from_ref(&h.layer));
        assert_eq!(rows.props.len(), groups);
        assert_eq!(rows.groups, &pins[..groups]);
        assert!(
            session.lock().selected_groups.is_empty(),
            "no whole objects for Delete"
        );
    }
}

/// AE 26.2.1 lists the immediate path row, and a pin's effect and mesh.
/// Check the full scripting API, including its traversal of the property tree.
fn script_row_names(h: &mut H) -> Json {
    read_timeline_selection(
        h,
        r#"
        var p = app.project.activeItem.selectedProperties, names = [];
        for (var i = 0; i < p.length; i++) names.push(p[i].matchName);
        names
    "#,
    )
}

#[test]
fn script_selection_lists_the_mask_and_path_without_the_outer_shape_group() {
    let mut h = H::new();
    let (mask, layer, outline) = keyed_paths(&mut h);
    let session = h.session();
    {
        let mut s = session.lock();
        s.selected_layers = vec![h.layer.clone(), layer];
        for p in [mask, outline] {
            s.selected_props.push((p.clone(), "path".to_owned()));
            s.selected_keys.push(KeyRef::new(p, "path", Time(SEC)));
        }
    }
    let expected = json!([
        "ADBE Mask Atom",
        "ADBE Mask Shape",
        "ADBE Vector Shape - Group",
        "ADBE Vector Shape"
    ]);
    assert_eq!(script_row_names(&mut h), expected);
    session.lock().selected_keys.clear();
    assert_eq!(script_row_names(&mut h), expected);
}

#[test]
fn script_selection_lists_the_same_mesh_and_pin_rows_as_the_timeline() {
    let mut h = H::new();
    h.painted_text = Some(Vec::new());
    let pins = keyed_pins(&mut h);
    let mut tl = h.bars();
    let session = h.session();
    let mut expected = vec!["ADBE FreePin3", "ADBE FreePin3 Mesh Atom"];
    for (index, p) in pins.iter().enumerate() {
        {
            let mut s = session.lock();
            s.selected_props.push((p.clone(), "position".to_owned()));
            s.selected_keys
                .push(KeyRef::new(p.clone(), "position", Time(SEC)));
        }
        expected.extend(["ADBE FreePin3 PosPin Atom", "ADBE FreePin3 PosPin Position"]);
        assert_eq!(script_row_names(&mut h), json!(expected));
        h.frame(&mut tl, vec![], Modifiers::NONE);
        let effect = pins[0].parent().unwrap();
        let lit = |id: &str| {
            let (_, _, at) = tl.last_groups.iter().find(|row| row.0 == id).unwrap();
            h.painted_fills
                .iter()
                .any(|(r, c)| *c == bae_ui::theme::color::ROW_SELECTED && r.contains(*at))
        };
        assert!(lit(&format!("{}#{effect}", h.layer)));
        assert!(lit(&format!("{}#{effect}#mesh", h.layer)));
        assert!(!lit(&format!("{}#{effect}#deform", h.layer)));
        for (i, pin) in pins.iter().enumerate() {
            assert_eq!(lit(&format!("{}#{pin}", h.layer)), i <= index);
        }
    }
    session.lock().selected_keys.clear();
    assert_eq!(script_row_names(&mut h), json!(expected));
}

#[test]
fn graph_key_exposes_its_property_and_keeps_the_clicked_layer() {
    let mut h = H::new();
    h.keys(ROT, &[(1.0, float(0.0)), (3.0, float(90.0))]);
    let mut tl = TimelinePanel::default();
    tl.graph_editor().settings.show_animated = true;
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let bar = bar_rect(&tl, &h.layer).center();
    h.click(&mut tl, bar, Modifiers::NONE);
    let switch = pos2(tl.last_axis.unwrap().left - 16.0, 17.0);
    h.click(&mut tl, switch, Modifiers::NONE);
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let p = key_pos(&mut tl, &h.key(ROT, 1.0), 0);
    h.click(&mut tl, p, Modifiers::NONE);
    assert_eq!(read_key_rows(&mut h), json!([1, 1, 1, true, true, "1", ""]));
    h.time += 0.6;
    h.click(&mut tl, p, Modifiers::SHIFT);
    assert_eq!(read_key_rows(&mut h), json!([1, 0, 0, true, false, "", ""]));
}

/// A key over another panel is a preset source. Moving it within the graph
/// is covered by first_drag_frame_moves_the_mark_and_previews_interleaved_properties.
#[test]
fn preset_drag_of_keys_leaves_the_original_times_alone() {
    use crate::presets::save;
    let mut h = H::new();
    h.keys(
        ROT,
        &[(1.0, float(10.0)), (2.0, float(12.0)), (3.0, float(20.0))],
    );
    let mut tl = h.bars();
    let first = bar_key(&tl, &h.key(ROT, 1.0));
    let last = bar_key(&tl, &h.key(ROT, 3.0));
    h.click(&mut tl, first, Modifiers::NONE);
    h.click(&mut tl, last, Modifiers::SHIFT);
    let outside = pos2(first.x + 120.0, -20.0);
    h.frame(&mut tl, vec![Event::PointerMoved(first)], Modifiers::NONE);
    h.frame(
        &mut tl,
        vec![button(first, true, Modifiers::NONE)],
        Modifiers::NONE,
    );
    h.frame(&mut tl, vec![Event::PointerMoved(outside)], Modifiers::NONE);
    let parts = save::dragged(&h.ctx).expect("keyframes can leave the timeline");
    let source = save::dropped(&h.stage, &h.session(), &parts).unwrap();
    let bae_motion::preset_save::What::Property { keys, .. } = &source.selected[0].what else {
        panic!()
    };
    assert_eq!(keys, &[Time(SEC), Time(3 * SEC)]);
    let r = h.frame(
        &mut tl,
        vec![button(outside, false, Modifiers::NONE)],
        Modifiers::NONE,
    );
    assert!(r.invocations.is_empty());
    assert_eq!(h.times(ROT), [SEC, 2 * SEC, 3 * SEC]);
}

#[test]
fn preset_drag_from_the_transform_heading_has_a_named_group() {
    let mut h = H::new();
    let mut tl = TimelinePanel::default();
    tl.expanded.insert(h.layer.to_string());
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let (_, _, pos) = tl
        .last_groups
        .iter()
        .find(|(id, ..)| id.ends_with("#transform"))
        .unwrap()
        .clone();
    h.frame(&mut tl, vec![Event::PointerMoved(pos)], Modifiers::NONE);
    h.frame(
        &mut tl,
        vec![button(pos, true, Modifiers::NONE)],
        Modifiers::NONE,
    );
    h.frame(
        &mut tl,
        vec![Event::PointerMoved(pos + vec2(60.0, 10.0))],
        Modifiers::NONE,
    );
    let parts = crate::presets::save::dragged(&h.ctx).expect("group drag");
    let what = crate::presets::save::dropped(&h.stage, &h.session(), &parts).unwrap();
    assert_eq!(what.selected[0].name, "Transform");
    let write = bae_motion::preset_save::to_write(&h.stage, &what.layer, &what.selected).unwrap();
    assert_eq!(write.parts[0].path[0].0, "ADBE Transform Group");
}

fn paste_property(h: &mut H, tl: &mut TimelinePanel, owner: &PrimPath, attr: &str, action: &str) {
    {
        let session = h.session();
        let mut s = session.lock();
        s.selected_layers = vec![query::owning_layer(&h.stage, owner).unwrap()];
        s.selected_props = vec![(owner.clone(), attr.into())];
        s.selected_groups.clear();
        if action == crate::actions::ids::PASTE {
            s.selected_keys.clear();
        }
    }
    let requests = h.action(tl, Invocation::new(action));
    h.apply(&requests);
}

#[test]
fn path_clipboard_traces_curves_and_selects_retimed_keys() {
    use crate::actions::ids::{COPY, PASTE};
    for (shape, closed) in [(false, false), (true, false), (false, true)] {
        let mut h = H::new();
        let mut tl = h.bars();
        let route = bae_model::BezierPath {
            vertices: vec![[10., 20.], [70., 20.], [370., 20.]],
            in_tangents: vec![[0., -9.], [0., 40.], [0.; 2]],
            out_tangents: vec![[0., 40.], [0.; 2], [0., -30.]],
            closed,
            ..Default::default()
        };
        let source = if shape {
            let group = path(
                &h.run(
                    "shape.add",
                    json!({"comp":h.comp, "kind":"path", "path":route}),
                )["group"],
            );
            h.stage.children(&group.child("contents").unwrap())[0].clone()
        } else {
            let layer = h.layer("solid");
            path(
                &h.run(
                    "mask.create",
                    json!({"layer":layer, "kind":"path","path":route}),
                )["mask"],
            )
        };
        let target = h.layer.clone();
        let info = query::comp_info(&h.stage, &h.comp).unwrap();
        paste_property(&mut h, &mut tl, &source, "path", COPY);
        h.session().lock().set_time(&info, Time(3 * SEC));
        paste_property(&mut h, &mut tl, &target, POS, PASTE);
        let spec = h.spec(POS);
        let keys: Vec<_> = spec.keyframes.values().collect();
        let times = h.times(POS);
        assert_eq!(keys.len(), if closed { 4 } else { 3 });
        assert_eq!((times[0], times[keys.len() - 1]), (3 * SEC, 5 * SEC));
        let origin = if shape { [320., 180.] } else { [0.; 2] };
        for (i, key) in keys.iter().enumerate() {
            let [x, y] = route.vertices[i % 3];
            assert_eq!(key.value, Value::Vec3([x + origin[0], y + origin[1], 0.]));
            assert_eq!(key.flags.roving, i > 0 && i + 1 < keys.len());
            assert_eq!(key.interp_out, Interpolation::Linear);
        }
        assert_eq!(keys[0].spatial_out, Some([0., 40., 0.]));
        assert_eq!(keys[1].spatial_in, Some([0., 40., 0.]));
        if closed {
            assert_eq!(keys[3].spatial_in, Some([0., -9., 0.]));
        }
        assert!(times[1] < 4 * SEC);
        let mid = Time((times[0] + times[1]) / 2);
        let Some(Value::Vec3([_, y, _])) = query::sample_attr(&h.stage, &target, POS, mid) else {
            panic!()
        };
        assert!(
            (y - origin[1] - 50.).abs() < 0.01,
            "point on the cubic: {y}"
        );
        let selected: Vec<_> = h
            .session()
            .lock()
            .selected_keys
            .iter()
            .map(|k| k.time.0)
            .collect();
        assert_eq!(selected, times);
        assert_eq!(
            query::sample_attr(&h.stage, &source, "path", Time::ZERO),
            Some(Value::Bezier(route.into()))
        );
        h.undo();
        assert!(h.times(POS).is_empty());
    }
}

#[test]
fn path_clipboard_turns_only_selected_position_keys_into_one_mask() {
    use crate::actions::ids::{COPY, PASTE};
    let mut h = H::new();
    h.keys(
        POS,
        &[
            (0., vec3(3., 4.)),
            (1., vec3(12., 34.)),
            (4., vec3(100., 50.)),
        ],
    );
    let mut tl = h.bars();
    let from = h.layer.clone();
    let layer = h.layer("solid");
    let mask = path(
        &h.run(
            "mask.create",
            json!({"layer":layer,"kind":"rect","size":[90.,80.]}),
        )["mask"],
    );
    let original = query::sample_attr(&h.stage, &mask, "path", Time::ZERO);
    h.session().lock().selected_keys = vec![h.key(POS, 4.), h.key(POS, 1.)];
    paste_property(&mut h, &mut tl, &from, POS, COPY);
    paste_property(&mut h, &mut tl, &mask, "path", PASTE);
    let Some(Value::Bezier(p)) = query::sample_attr(&h.stage, &mask, "path", Time::ZERO) else {
        panic!()
    };
    assert_eq!(p.vertices, [[12., 34.], [100., 50.]]);
    assert!(!p.closed);
    assert!(
        !query::attr_spec(&h.stage, &mask, "path")
            .unwrap()
            .is_animated()
    );
    assert!(
        !query::attr_spec(&h.stage, &layer, POS)
            .unwrap()
            .is_animated()
    );
    h.undo();
    assert_eq!(
        query::sample_attr(&h.stage, &mask, "path", Time::ZERO),
        original
    );
}

#[test]
fn path_clipboard_ae_group_translation_ignores_layer_and_parent_transforms() {
    use crate::actions::ids::{COPY, PASTE};
    let mut h = H::new();
    let mut tl = h.bars();
    let target = h.layer.clone();
    let parent = h.layer("null");
    let outline = bae_model::BezierPath {
        vertices: vec![[31., 46.], [70., 111.], [318., 73.]],
        in_tangents: vec![[-13., 19.], [-6., -11.], [-52., -23.]],
        out_tangents: vec![[21., 12.], [44., 6.], [24., 35.]],
        ..Default::default()
    };
    let shape = h.run(
        "shape.add",
        json!({"comp":h.comp,"kind":"path","path":outline}),
    );
    let group = path(&shape["group"]);
    let owner = path(&shape["layer"]);
    let source = h.stage.children(&group.child("contents").unwrap())[0].clone();
    for (p, attr, value) in [
        (&owner, POS, Value::Vec3([401., 177., 0.])),
        (&owner, ROT, Value::Float(30.)),
        (&group, POS, Value::Vec2([77., 32.])),
        (&group, ROT, Value::Float(36.)),
        (&group, "transform:scale", Value::Vec2([55., 123.])),
        (&parent, POS, Value::Vec3([30., 40., 0.])),
    ] {
        h.run("attr.set", json!({"path":p,"attr":attr,"value":value}));
    }
    h.run(
        "layer.set_parent",
        json!({"layers":[target],"parent":parent,"keep_transform":false}),
    );
    paste_property(&mut h, &mut tl, &source, "path", COPY);
    h.run(
        "attr.set",
        json!({"path":group,"attr":POS,"value":Value::Vec2([0.,0.])}),
    );
    paste_property(&mut h, &mut tl, &target, POS, PASTE);
    let keys = h.spec(POS).keyframes;
    let first = &keys[&Time::ZERO];
    assert_eq!(first.value, Value::Vec3([428., 258., 0.]));
    assert_eq!(first.spatial_out, Some([21., 12., 0.]));
    assert_eq!(keys[&Time(2 * SEC)].value, Value::Vec3([715., 285., 0.]));
    assert!((keys.keys().nth(1).unwrap().as_seconds() - 0.4658).abs() < 0.001);
    h.undo();
    assert!(h.times(POS).is_empty());
}

#[test]
fn path_clipboard_ae_mask_retains_intervening_keys_and_retimes_only_the_new_selection() {
    use crate::actions::ids::{COPY, PASTE};
    let mut h = H::new();
    let mut tl = h.bars();
    let target = h.layer.clone();
    let owner = path(
        &h.run(
            "layer.create",
            json!({"comp":h.comp,"kind":"solid","size":[60,36]}),
        )["path"],
    );
    let route = bae_model::BezierPath {
        vertices: vec![[31., 46.], [70., 111.], [318., 73.]],
        in_tangents: vec![[-13., 19.], [-6., -11.], [-52., -23.]],
        out_tangents: vec![[21., 12.], [44., 6.], [24., 35.]],
        ..Default::default()
    };
    let mask = path(
        &h.run(
            "mask.create",
            json!({"layer":owner,"kind":"path","path":route}),
        )["mask"],
    );
    for (p, attr, value) in [
        (&owner, POS, Value::Vec3([401., 177., 0.])),
        (&owner, ROT, Value::Float(30.)),
        (&target, "three_d", Value::Bool(true)),
        (&target, POS, Value::Vec3([270., 127., 37.])),
    ] {
        h.run("attr.set", json!({"path":p,"attr":attr,"value":value}));
    }
    h.keys(
        POS,
        &[
            (0., vec3(211., 9.)),
            (1.75, vec3(222., 17.)),
            (5., vec3(233., 25.)),
        ],
    );
    h.run(
        "key.edit",
        json!({"edits":[{"key":h.key(POS,1.75),"spatial_in":[0.,0.,0.],"spatial_out":[0.,0.,0.]}]}),
    );
    let info = query::comp_info(&h.stage, &h.comp).unwrap();
    h.session().lock().set_time(&info, Time(SEC));
    paste_property(&mut h, &mut tl, &mask, "path", COPY);
    paste_property(&mut h, &mut tl, &target, POS, PASTE);
    let keys = h.spec(POS).keyframes;
    assert_eq!(keys.len(), 6);
    let selected = h.session().lock().selected_keys.clone();
    assert_eq!(selected.len(), 3);
    assert_eq!(keys[&Time(SEC)].value, Value::Vec3([321., 208., 0.]));
    assert_eq!(keys[&Time(3 * SEC)].value, Value::Vec3([608., 235., 0.]));
    assert_eq!(
        keys[&Time::from_seconds(1.75)].value,
        Value::Vec3([222., 17., 0.])
    );
    let mid = selected[1].time;
    assert!((mid.as_seconds() - 1.1527).abs() < 0.001, "{mid:?}");
    assert!(keys[&mid].flags.roving);
    assert_eq!(keys[&mid].value, Value::Vec3([360., 273., 0.]));
    h.undo();
    assert_eq!(h.times(POS), [0, SEC * 7 / 4, 5 * SEC]);
}

#[test]
fn path_clipboard_ae_keeps_coincident_ends_open_and_discards_feather_on_reverse_paste() {
    use crate::actions::ids::{COPY, PASTE};
    let mut h = H::new();
    let mut tl = h.bars();
    let target = h.layer.clone();
    let owner = h.layer("solid");
    let route = bae_model::BezierPath {
        vertices: vec![[31., 46.], [70., 111.], [318., 73.]],
        in_tangents: vec![[-13., 19.], [-6., -11.], [-52., -23.]],
        out_tangents: vec![[21., 12.], [44., 6.], [24., 35.]],
        closed: true,
        feather: vec![serde_json::from_value(json!({"segment":0,"t":0.25,"radius":7.})).unwrap()],
    };
    let mask = path(
        &h.run(
            "mask.create",
            json!({"layer":owner,"kind":"path","path":route}),
        )["mask"],
    );
    paste_property(&mut h, &mut tl, &mask, "path", COPY);
    paste_property(&mut h, &mut tl, &target, POS, PASTE);
    let forward = h.spec(POS);
    assert_eq!(forward.keyframes.len(), 4);
    let end = h.key(POS, 2.);
    h.run(
        "key.edit",
        json!({"edits":[{"key":end,"spatial_in":[-14.,7.,0.],"spatial_out":[9.,-21.,0.]}]}),
    );
    h.run(
        "attr.set",
        json!({"path":owner,"attr":ROT,"value":float(30.)}),
    );
    h.session().lock().selected_keys = h
        .spec(POS)
        .keyframes
        .keys()
        .map(|&t| KeyRef::new(target.clone(), POS, t))
        .collect();
    paste_property(&mut h, &mut tl, &target, POS, COPY);
    paste_property(&mut h, &mut tl, &mask, "path", PASTE);
    let Some(Value::Bezier(p)) = query::sample_attr(&h.stage, &mask, "path", Time::ZERO) else {
        panic!()
    };
    assert_eq!(
        p.vertices,
        [[31., 46.], [70., 111.], [318., 73.], [31., 46.]]
    );
    assert!(!p.closed && p.feather.is_empty());
    assert_eq!(p.in_tangents[3], [-14., 7.]);
    assert_eq!(p.out_tangents[3], [9., -21.]);
    assert!(
        !query::attr_spec(&h.stage, &mask, "path")
            .unwrap()
            .is_animated()
    );
    h.undo();
    assert_eq!(
        query::sample_attr(&h.stage, &mask, "path", Time::ZERO),
        Some(Value::Bezier(route.into()))
    );
}

#[test]
fn skin_key_shapes_keep_their_centers_and_drag_targets() {
    use bae_ui::{skin::Key, theme};
    crate::timeline::register(&mut bae_app::AppBuilder::new());
    let mut h = H::new();
    h.keys(ROT, &[(2., float(10.)), (4., float(90.))]);
    h.painted_text = Some(Vec::new());
    let mut tl = h.bars();
    let key = h.key(ROT, 2.);
    let c = bar_key(&tl, &key);
    let mut style = theme::skin_style();
    style.timeline.key_size = 15.;
    style.timeline.key = Key::Dot;
    theme::with_skin_style(style, || {
        h.frame(&mut tl, vec![], Modifiers::NONE);
        assert!(h.painted_shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Circle(dot) if dot.center == c && dot.radius == 7.5
        )));
        let from = c + vec2(7., 0.);
        let to = pos2(x_of(&tl, 3.) + 7., c.y);
        let moved = h.drag(&mut tl, from, to, Modifiers::NONE);
        assert_eq!(moved.invocations[0].id, "key.move");
        h.apply(&moved);
        assert_eq!(h.times(ROT), [3 * SEC, 4 * SEC]);
        h.undo();
        h.session().lock().selected_keys.clear();
        let from = c + vec2(25., 35.);
        let to = c + vec2(7., 0.);
        h.drag(&mut tl, from, to, Modifiers::NONE);
        assert_eq!(h.session().lock().selected_keys, [key]);
    });
    style.timeline.key = Key::Diamond;
    style.timeline.key_size = 7.;
    theme::with_skin_style(style, || {
        h.frame(&mut tl, vec![], Modifiers::NONE);
        assert!(h.painted_shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Path(path) if path.closed && path.points.len() == 4
                && path.points.contains(&(c - vec2(0., 3.5)))
        )));
    });
}

#[test]
fn skin_key_styles_preserve_mixed_interpolation_and_roving() {
    use crate::timeline::keys::paint_key;
    use bae_ui::{skin::Key, theme};
    crate::timeline::register(&mut bae_app::AppBuilder::new());
    let ctx = bae_ui::testing::ctx_with_fonts();
    let mut style = theme::skin_style();
    style.timeline.key = Key::Dot;
    style.timeline.key_size = 15.;
    theme::with_skin_style(style, || {
        let center = pos2(50., 30.);
        let mut k = bae_model::Keyframe::hold(1.);
        let mut out = ctx.run_ui(Default::default(), |ui| {
            paint_key(ui.painter(), center, &k, false);
            k.flags.roving = true;
            paint_key(ui.painter(), center + vec2(50., 0.), &k, true);
        });
        out.textures_delta.clear();
        assert!(out.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Path(path) if path.points.contains(&(center + vec2(6., 7.5)))
        )));
        assert!(out.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Circle(dot) if dot.center.x == 100. && dot.radius > 2.5
                && dot.radius < 4. && dot.fill == theme::color::ACCENT
        )));
    });
}

// AE 26.2.1: a five-frame offset from 24 fps applied at frame 4 of a
// 25 fps comp lands at 9.208... . Clicking it leaves it there. Dragging
// without Shift by one frame lands at 10, not 10.208... .
#[test]
fn a_drag_aligns_the_grabbed_key_from_a_different_frame_rate() {
    let mut h = H::new();
    h.run("comp.set_settings", json!({"comp":h.comp, "fps":25}));
    let f = SEC / 25;
    let preset = 4 * f + 5 * SEC / 24;
    let secs = preset as f64 / SEC as f64;
    h.keys(ROT, &[(4. / 25., float(20.)), (secs, float(90.))]);
    let mut tl = h.bars();
    let info = query::comp_info(&h.stage, &h.comp).unwrap();
    tl.zoom = super::super::zoom_showing(&info, Time(2 * SEC));
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let from = bar_key(&tl, &h.key(ROT, secs));
    let r = h.click(&mut tl, from, Modifiers::NONE);
    h.apply(&r);
    assert_eq!(h.times(ROT), [4 * f, preset]);
    // Clear the click interval before the next press.
    h.time += 1.;
    let dx = x_of(&tl, 1. / 25.) - x_of(&tl, 0.);
    let r = h.drag(&mut tl, from, from + vec2(dx, 0.), Modifiers::NONE);
    assert_eq!(r.invocations.len(), 1);
    h.apply(&r);
    assert_eq!(h.times(ROT), [4 * f, 10 * f]);
    assert_eq!(h.session().lock().selected_keys, [h.key(ROT, 10. / 25.)]);
    h.undo();
    assert_eq!(h.times(ROT), [4 * f, preset]);
}

#[test]
fn moving_several_fractional_keys_uses_the_grabbed_key_as_the_reference() {
    let mut h = H::new();
    h.run("comp.set_settings", json!({"comp":h.comp, "fps":25}));
    let f = SEC / 25;
    h.keys(ROT, &[(11. / 25., float(30.)), (21.25 / 25., float(87.))]);
    let mut tl = h.bars();
    let info = query::comp_info(&h.stage, &h.comp).unwrap();
    tl.zoom = super::super::zoom_showing(&info, Time(2 * SEC));
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let keys = [h.key(ROT, 11. / 25.), h.key(ROT, 21.25 / 25.)];
    h.session().lock().selected_keys = keys.to_vec();
    let from = bar_key(&tl, &keys[1]);
    let to = pos2(x_of(&tl, 18.75 / 25.), from.y);
    let r = h.drag(&mut tl, from, to, Modifiers::NONE);
    assert_eq!(r.invocations.len(), 1);
    h.apply(&r);
    assert_eq!(h.times(ROT), [8 * f + 3 * f / 4, 19 * f]);
    h.undo();
    assert_eq!(h.times(ROT), [11 * f, 21 * f + f / 4]);
}

#[test]
fn the_same_comp_move_can_need_different_key_offsets_on_stretched_layers() {
    let mut h = H::new();
    h.keys(ROT, &[(0.5, float(12.))]);
    let first = h.key(ROT, 0.5);
    let layer = h.layer.clone();
    h.layer = path(&h.run("layer.create", json!({"comp":h.comp,"kind":"solid"}))["path"]);
    h.keys(ROT, &[(0.5, float(24.))]);
    h.run(
        "layer.time_stretch",
        json!({"layers":[h.layer],"stretch":200.}),
    );
    let second = h.key(ROT, 0.5);
    h.layer = layer;
    let at = |h: &H| {
        query::to_comp_time(
            &h.stage,
            &second.path,
            *query::attr_spec(&h.stage, &second.path, ROT)
                .unwrap()
                .keyframes
                .keys()
                .next()
                .unwrap(),
        )
    };
    let before = at(&h);
    let mut tl = h.bars();
    h.session().lock().selected_keys = vec![first.clone(), second.clone()];
    let from = bar_key(&tl, &first);
    let to = pos2(x_of(&tl, 1.), from.y);
    let r = h.drag(&mut tl, from, to, Modifiers::NONE);
    assert_eq!(r.invocations.len(), 1);
    h.apply(&r);
    assert_eq!(h.times(ROT), [SEC]);
    assert_eq!(at(&h) - before, Time(SEC / 2));
    h.undo();
    assert_eq!(at(&h), before);
    assert_eq!(h.times(ROT), [SEC / 2]);
}
