//! Free Transform Points on a mask.

use super::*;

#[test]
fn free_transform_points_moves_and_scales_a_mask() {
    let mut h = H::new();
    let a = h.solid([200.0, 100.0], [320.0, 180.0]);
    h.run(
        "mask.create",
        json!({"layer": a, "kind": "rect", "position": [100.0, 50.0], "size": [100.0, 50.0]}),
    );
    let mask = h.children(&a.child("masks").unwrap())[0].clone();
    h.select(&[&a]);
    h.tools().lock().set(Tool::Selection);
    // Double-click the top edge of the mask (comp y 155).
    h.click(320.0, 155.0, Modifiers::NONE);
    h.click(320.0, 155.0, Modifiers::NONE);
    assert!(h.viewer.select.free.is_some(), "free transform box");
    // Drag inside the box (away from the movable center anchor): every vertex
    // moves; the layer does not.
    let r = h.drag((340.0, 190.0), (360.0, 200.0), Modifiers::NONE);
    one(&r, "path.set_vertices");
    h.apply(&r);
    let b = h.bezier(&mask);
    assert!(
        near(b.vertices[0], [170.0, 35.0]) && near(b.vertices[2], [70.0, 85.0]),
        "{:?}",
        b.vertices
    );
    assert!(close3(h.v3(&a, "transform:position"), [320.0, 180.0, 0.0]));
    h.stage.undo(&h.author).unwrap();
    h.frame(Vec::new(), Modifiers::NONE);
    // The bottom-right handle (comp (370, 205)) out by (50, 25): 1.5 times
    // the size, the opposite (top-left) corner staying put (AE).
    let r = h.drag((370.0, 205.0), (420.0, 230.0), Modifiers::NONE);
    h.apply(&r);
    let b = h.bezier(&mask);
    assert!(
        near(b.vertices[0], [200.0, 25.0]) && near(b.vertices[2], [50.0, 100.0]),
        "{:?}",
        b.vertices
    );
    h.stage.undo(&h.author).unwrap();
    h.frame(Vec::new(), Modifiers::NONE);
    // Cmd/Ctrl: around the box's anchor (its center): twice the size.
    let r = h.drag((370.0, 205.0), (420.0, 230.0), Modifiers::COMMAND);
    h.apply(&r);
    let b = h.bezier(&mask);
    assert!(
        near(b.vertices[0], [200.0, 0.0]) && near(b.vertices[2], [0.0, 100.0]),
        "{:?}",
        b.vertices
    );
    // Esc ends it; the menu command starts it again on the mask selected in
    // the Timeline.
    h.key(Key::Escape);
    assert!(h.viewer.select.free.is_none());
    h.session().lock().selected_groups = vec![format!("{a}#{mask}")];
    let mut requests = PanelRequests::default();
    {
        let pid = PanelId::new("timeline");
        let mut cx = PanelContext::new(
            &pid,
            "Timeline",
            &h.stage,
            &h.author,
            &h.resources,
            &mut requests,
        );
        use bae_ui::ActionHandler as _;
        let inv = Invocation::new(crate::tools::ids::FREE_TRANSFORM);
        assert!(crate::tools::ToolActions.handle(&inv, &mut cx));
    }
    h.frame(Vec::new(), Modifiers::NONE);
    assert!(h.viewer.select.free.is_some());
}

#[test]
fn free_transform_anchor_moves_and_pivots_scale_and_rotation() {
    let mut h = H::new();
    let a = h.solid([200.0, 100.0], [320.0, 180.0]);
    h.run(
        "mask.create",
        json!({"layer": a, "kind": "rect", "position": [100.0, 50.0], "size": [100.0, 50.0]}),
    );
    let mask = h.children(&a.child("masks").unwrap())[0].clone();
    h.select(&[&a]);
    h.tools().lock().set(Tool::Selection);
    h.click(320.0, 155.0, Modifiers::NONE);
    h.click(320.0, 155.0, Modifiers::NONE);
    assert!(h.viewer.select.free.is_some());

    // Drag the center anchor from (320, 180) to (350, 180) (layer space (130, 50)):
    // vertices stay untouched and no path.set_vertices command is emitted.
    let before = h.bezier(&mask).vertices;
    let r = h.drag((320.0, 180.0), (350.0, 180.0), Modifiers::NONE);
    assert!(
        r.invocations.is_empty(),
        "moving the anchor alone should not emit commands: {:?}",
        r.invocations
    );
    assert_eq!(h.bezier(&mask).vertices, before);

    // Cmd/Ctrl-drag the bottom-right handle (370, 205) to (390, 230): scales 2x
    // around the moved anchor (layer space (130, 50)), mapping (150, 75) -> (170, 100)
    // and (50, 25) -> (-30, 0).
    let r = h.drag((370.0, 205.0), (390.0, 230.0), Modifiers::COMMAND);
    one(&r, "path.set_vertices");
    h.apply(&r);
    let b = h.bezier(&mask);
    assert!(
        near(b.vertices[0], [170.0, 0.0]) && near(b.vertices[2], [-30.0, 100.0]),
        "expected scaling around moved anchor: {:?}",
        b.vertices
    );
}

#[test]
fn free_transform_uses_rotate_icon_cursor_and_live_mask_preview() {
    let mut h = H::new();
    let a = h.solid([200.0, 100.0], [320.0, 180.0]);
    h.run(
        "mask.create",
        json!({"layer": a, "kind": "rect", "position": [100.0, 50.0], "size": [100.0, 50.0]}),
    );
    // Give the layer animated Position so we can also verify motion paths hide
    // during Free Transform Points.
    h.run(
        "attr.set_animated",
        json!({"path": a, "attr": "transform:position", "animated": true, "time": 0}),
    );
    h.run(
        "attr.set_at",
        json!({"path": a, "attr": "transform:position", "time": bae_model::Time::FLICKS_PER_SECOND, "value": {"type": "vec3", "value": [420.0, 180.0, 0.0]}}),
    );
    h.select(&[&a]);
    h.tools().lock().set(Tool::Selection);
    h.click(320.0, 155.0, Modifiers::NONE);
    h.click(320.0, 155.0, Modifiers::NONE);

    let view = h.viewer.last_view.unwrap();
    let f = h
        .viewer
        .select
        .free
        .as_ref()
        .expect("free transform active");
    // Outside the box within ROTATE_RING: custom Icon::Rotate cursor, not Alias.
    let outside = view.to_screen(bae_anim::glam::DVec2::new(382.0, 180.0));
    assert_eq!(
        f.cursor(&view, outside),
        Some(crate::tools::cursor::Cursor::Own(
            bae_ui::cursor::Shape::Icon {
                icon: bae_ui::icons::Icon::Rotate,
                hot: egui::vec2(8.0, 8.0),
                mark: None,
            }
        ))
    );
    // Motion path must stay hidden while Free Transform Points is active.
    h.frame(Vec::new(), Modifiers::NONE);
    assert!(
        h.viewer.motion_path.last.keys.is_empty() && h.viewer.motion_path.last.dots.is_empty(),
        "motion path should hide while editing free transform"
    );

    // Drag inside the box without releasing: last_comp must already hold the
    // previewed mask vertices live before mouse-up.
    h.drag_to((340.0, 190.0), (360.0, 200.0), Modifiers::NONE);
    let comp = h.viewer.last_comp.as_ref().expect("evaluated comp");
    let live_mask = &comp.layer(&a).unwrap().masks[0].shape;
    assert!(
        near(live_mask.vertices[0], [170.0, 35.0]) && near(live_mask.vertices[2], [70.0, 85.0]),
        "live comp should contain previewed mask vertices during drag: {:?}",
        live_mask.vertices
    );
    let r = h.release((360.0, 200.0), Modifiers::NONE);
    one(&r, "path.set_vertices");
}
