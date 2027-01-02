//! Masks: the Mask Feather tool.

use super::*;

#[test]
fn mask_feather_tool_adds_drags_and_deletes_feather_points() {
    let mut h = H::new();
    let solid = h.layer("solid");
    h.run(
        "mask.create",
        json!({"layer": solid, "kind": "rect", "position": [200.0, 150.0], "size": [200.0, 100.0]}),
    );
    let mask = h.children(&solid.child("masks").unwrap())[0].clone();
    h.select(&[&solid]);
    h.tools().lock().set(Tool::MaskFeather);
    let points = |h: &H| h.bezier(&mask).feather;
    // Press on the top edge (segment 3 → 0) and drag 20 px out.
    let r = h.click_drag((200.0, 100.0), (0.0, -20.0), Modifiers::NONE);
    h.apply(&r);
    let p = points(&h);
    assert_eq!(p.len(), 1, "{p:?}");
    assert_eq!(p[0].segment, 3);
    assert!(
        (p[0].t - 0.5).abs() < 0.05 && (p[0].radius - 20.0).abs() < 1.0 && !p[0].inner,
        "{p:?}"
    );
    // Drag the point 10 px further.
    let r = h.click_drag((200.0, 80.0), (0.0, -10.0), Modifiers::NONE);
    h.apply(&r);
    assert!(
        (points(&h)[0].radius - 30.0).abs() < 1.0,
        "{:?}",
        points(&h)
    );
    // Alt+click deletes it; undo brings it back.
    let r = h.click(200.0, 70.0, Modifiers::ALT);
    h.apply(&r);
    assert!(points(&h).is_empty());
    h.stage.undo(&h.author).unwrap();
    assert_eq!(points(&h).len(), 1);
}

/// Layer ▸ Mask and Shape Path on the selected mask: Set First Vertex on the
/// selected vertex, RotoBezier on and off, Closed (greyed while closed).
#[test]
fn mask_and_shape_path_menu_edits_the_selected_mask() {
    let mut h = H::new();
    let a = h.solid([200.0, 100.0], [320.0, 180.0]);
    h.run(
        "mask.create",
        json!({"layer": a, "kind": "rect", "position": [100.0, 50.0], "size": [100.0, 50.0]}),
    );
    let mask = h.children(&a.child("masks").unwrap())[0].clone();
    h.select(&[&a]);
    h.tools().lock().set(Tool::Selection);
    let before = h.bezier(&mask);
    // The layer's top-left corner is at comp (220, 130).
    let v = before.vertices[2];
    h.click(v[0] + 220.0, v[1] + 130.0, Modifiers::NONE);
    assert_eq!(h.viewer.select.vertices.indices, [2]);
    let r = tool_action(&h, crate::path_menu::SET_FIRST_VERTEX, json!({}));
    h.apply(&r);
    let after = h.bezier(&mask);
    assert_eq!(after.vertices[0], before.vertices[2]);
    assert_eq!(after.vertices[2], before.vertices[0]);
    h.frame(Vec::new(), Modifiers::NONE);
    assert_eq!(h.viewer.select.vertices.indices, [0], "still that vertex");
    // RotoBezier: the tangents follow the vertices; off again, they stay.
    let r = tool_action(&h, crate::path_menu::ROTOBEZIER, json!({}));
    h.apply(&r);
    assert!(bae_motion::path::is_roto_bezier(&h.stage, &mask));
    let smooth = h.bezier(&mask);
    assert!(smooth.out_tangents.iter().all(|t| *t != [0.0, 0.0]));
    let r = tool_action(&h, crate::path_menu::ROTOBEZIER, json!({}));
    h.apply(&r);
    assert!(!bae_motion::path::is_roto_bezier(&h.stage, &mask));
    assert_eq!(h.bezier(&mask), smooth);
    // Closed does nothing to a closed mask; an open one closes.
    let r = tool_action(&h, crate::path_menu::CLOSED, json!({}));
    assert!(r.invocations.is_empty());
    let mut open = h.bezier(&mask);
    open.closed = false;
    let mut params = serde_json::to_value(&open).unwrap();
    params["path"] = json!(mask);
    h.run("path.set_vertices", params);
    let r = tool_action(&h, crate::path_menu::CLOSED, json!({}));
    h.apply(&r);
    assert!(h.bezier(&mask).closed);
}

#[test]
fn gaps_alt_delete_targets_mask_points_then_whole_masks_only() {
    let mut h = H::new();
    let layer = h.solid([200.0, 100.0], [320.0, 180.0]);
    h.run(
        "mask.create",
        json!({"layer":layer, "kind":"rect", "position":[100.0,50.0], "size":[100.0,50.0]}),
    );
    let mask = h.children(&layer.child("masks").unwrap())[0].clone();
    h.select(&[&layer]);
    h.tools().lock().set(Tool::Selection);
    let v = h.bezier(&mask).vertices[2];
    h.click(v[0] + 220.0, v[1] + 130.0, Modifiers::NONE);
    assert_eq!(h.viewer.select.vertices.indices, [2]);
    let clear = "motion.layer.delete_mask_or_vertices";
    let keys = crate::actions::bindings();
    for panel in ["composition", "layer"] {
        for chord in ["Alt+Backspace", "Alt+Delete"] {
            let chord = bae_ui::Chord::parse(chord).unwrap();
            assert!(keys.bindings.iter().any(|b| b.action == clear
                && b.when.as_deref() == Some(panel)
                && b.chord == chord));
        }
    }
    let r = h.action_with(clear, json!({}));
    h.apply(&r);
    assert_eq!(h.bezier(&mask).vertices.len(), 3);
    h.stage.undo(&h.author).unwrap();
    assert_eq!(h.bezier(&mask).vertices.len(), 4);
    h.session().lock().selected_groups = vec![crate::session::group_id(&mask).unwrap()];
    let r = h.action_with(clear, json!({}));
    h.apply(&r);
    assert!(!h.stage.has_prim(&mask));
    assert!(h.stage.has_prim(&layer));
    h.stage.undo(&h.author).unwrap();
    assert!(h.stage.has_prim(&mask));
    h.session().lock().deselect_all();
    h.select(&[&layer]);
    assert!(h.action_with(clear, json!({})).invocations.is_empty());
}

#[test]
fn feather_tension_drag_preserves_radius_and_opens_point_menu() {
    let mut h = H::new();
    let solid = h.layer("solid");
    h.run(
        "mask.create",
        json!({"layer":solid,"kind":"rect","position":[200.,150.],"size":[200.,100.]}),
    );
    let mask = h.children(&solid.child("masks").unwrap())[0].clone();
    h.select(&[&solid]);
    h.tools().lock().set(Tool::MaskFeather);
    let r = h.click_drag((200., 100.), (0., -20.), Modifiers::NONE);
    h.apply(&r);
    let initial = h.bezier(&mask);
    let r = h.click_drag((200., 80.), (-30., 20.), Modifiers::ALT);
    assert_eq!(r.invocations.len(), 1);
    h.apply(&r);
    let point = h.bezier(&mask).feather[0];
    assert!((point.tension - 0.36447).abs() < 0.01, "{point:?}");
    assert_eq!(point.radius, initial.feather[0].radius);
    assert_eq!(point.t, initial.feather[0].t);
    h.stage.undo(&h.author).unwrap();
    assert_eq!(initial, h.bezier(&mask));
    h.right_click(200., 80.);
    assert!(h.labeled("Edit Radius...").is_some());
    h.choose("Edit Tension...");
    h.frame(Vec::new(), Modifiers::NONE);
    assert!(h.labeled("Feather Tension").is_some());
}

#[test]
fn feather_hold_and_angle_target_only_the_right_clicked_point() {
    let mut h = H::new();
    let solid = h.layer("solid");
    h.run(
        "mask.create",
        json!({"layer":solid,"kind":"rect","position":[200.,150.],"size":[200.,100.]}),
    );
    let mask = h.children(&solid.child("masks").unwrap())[0].clone();
    h.select(&[&solid]);
    h.tools().lock().set(Tool::MaskFeather);
    let r = h.click_drag((200., 100.), (0., -20.), Modifiers::NONE);
    h.apply(&r);
    h.right_click(200., 80.);
    assert!(h.labeled("Edit Corner Angle...").is_some());
    let r = h.choose("Hold");
    h.apply(&r);
    assert!(h.bezier(&mask).feather[0].hold);
    h.stage.undo(&h.author).unwrap();
    assert!(!h.bezier(&mask).feather[0].hold);
    let r = h.click_drag((300., 100.), (-25., 25.), Modifiers::NONE);
    h.apply(&r);
    let p = h.bezier(&mask).feather[1];
    assert!(p.inner && (p.corner_angle - 0.5).abs() < 0.01, "{p:?}");
    assert!((p.radius - 25. * 2_f64.sqrt()).abs() < 0.5);
    h.right_click(275., 125.);
    assert!(h.labeled("Hold").is_some());
}

/// GetAsyncKeyState may report up before the window receives its button-up.
/// A genuinely lost release or a change of focus must still cancel the edit.
#[test]
fn feedback019_mask_release_can_follow_the_physical_sample() {
    use bae_ui::dock::{ScreenPointer, gesture};
    for (release, blur) in [(true, false), (false, false), (true, true)] {
        let mut h = H::new();
        let layer = h.solid([200., 100.], [320., 180.]);
        h.run(
            "mask.create",
            json!({"layer":layer, "kind":"rect", "position":[100.,50.], "size":[100.,50.]}),
        );
        let mask = h.children(&layer.child("masks").unwrap())[0].clone();
        let before = h.bezier(&mask).vertices[2];
        let (x, y) = (before[0] + 220., before[1] + 130.);
        let to = (x + 25., y + 15.);
        h.select(&[&layer]);
        h.tools().lock().set(Tool::Selection);
        let m = Modifiers::NONE;
        h.click(x, y, m);
        h.drag_to((x, y), to, m);
        assert!(h.viewer.select.path_dragging());
        let up = Some(ScreenPointer {
            pos: h.screen(to.0, to.1),
            down: false,
        });
        assert!(gesture::sample(&h.ctx, up, true));
        let events = if blur {
            vec![Event::WindowFocused(false)]
        } else {
            Vec::new()
        };
        assert!(h.frame(events, m).invocations.is_empty());
        assert!(!gesture::sample(&h.ctx, up, false));
        if !release {
            assert!(h.frame(Vec::new(), m).invocations.is_empty());
        }
        let r = h.release(to, m);
        if release && !blur {
            assert_eq!(r.invocations.len(), 1);
            h.apply(&r);
            let after = h.bezier(&mask).vertices[2];
            assert!((after[0] - before[0] - 25.).abs() < 1e-5);
            assert!((after[1] - before[1] - 15.).abs() < 1e-5);
        } else {
            assert!(r.invocations.is_empty());
            assert_eq!(h.bezier(&mask).vertices[2], before);
        }
    }
}
