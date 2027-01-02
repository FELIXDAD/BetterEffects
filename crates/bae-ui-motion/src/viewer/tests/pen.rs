//! Pen tools: open and closed paths, masks, vertex tools, RotoBezier.

use super::*;

#[test]
fn pen_clicks_draw_an_open_path_in_a_new_shape_layer() {
    let mut h = H::new();
    h.tools().lock().set(Tool::Pen);
    // First click: a new shape layer with Shape 1 > Path 1 (one vertex).
    let r = h.click(100.0, 100.0, Modifiers::NONE);
    let p = one(&r, "shape.add");
    assert_eq!(p["kind"], "path");
    h.apply(&r);
    let layer = query::comp_layers(&h.stage, &h.comp)[0].clone();
    assert_eq!(h.name(&layer), "Shape Layer 1");
    assert_eq!(
        h.session().lock().selected_layers,
        std::slice::from_ref(&layer)
    );
    let group = h.contents(&layer)[0].clone();
    assert_eq!(h.name(&group), "Shape 1");
    let path = h.contents(&group)[0].clone();
    assert_eq!(h.name(&path), "Path 1");
    // Layer space: the comp center is the origin.
    assert!(near(h.bezier(&path).vertices[0], [-220.0, -80.0]));
    // Each further click is one path.set_vertices.
    let r = h.click(300.0, 100.0, Modifiers::NONE);
    assert_eq!(one(&r, "path.set_vertices")["path"], json!(path));
    h.apply(&r);
    // Click-drag: a smooth vertex, handles along the drag (in = mirror).
    let r = h.click_drag((300.0, 250.0), (40.0, 0.0), Modifiers::NONE);
    one(&r, "path.set_vertices");
    h.apply(&r);
    let b = h.bezier(&path);
    assert_eq!(b.vertices.len(), 3);
    assert!(!b.closed);
    assert!(near(b.out_tangents[2], [40.0, 0.0]) && near(b.in_tangents[2], [-40.0, 0.0]));
    assert!(near(b.out_tangents[1], [0.0, 0.0]), "a click is a corner");
    // Undo takes back the last vertex; the Pen follows.
    h.stage.undo(&h.author).unwrap();
    h.frame(Vec::new(), Modifiers::NONE);
    assert_eq!(h.bezier(&path).vertices.len(), 2);
    let r = h.click(200.0, 300.0, Modifiers::NONE);
    h.apply(&r);
    assert_eq!(h.bezier(&path).vertices.len(), 3);
    // Switching to the Selection tool (V) leaves the path open; the next Pen
    // click starts a new path (Shape 2 in the selected layer).
    h.tools().lock().set(Tool::Selection);
    h.frame(Vec::new(), Modifiers::NONE);
    assert!(h.viewer.pen.drawing.is_none());
    h.tools().lock().set(Tool::Pen);
    let r = h.click(500.0, 300.0, Modifiers::NONE);
    assert_eq!(one(&r, "shape.add")["layer"], json!(layer));
    h.apply(&r);
    assert_eq!(h.name(&h.contents(&layer)[0]), "Shape 2");
    assert!(!h.bezier(&path).closed);
}

#[test]
fn pen_closes_a_mask_on_its_first_vertex() {
    let mut h = H::new();
    let solid = h.layer("solid");
    h.select(&[&solid]);
    h.tools().lock().set(Tool::Pen);
    let r = h.click(100.0, 100.0, Modifiers::NONE);
    let p = one(&r, "mask.create");
    assert_eq!(p["kind"], "path");
    h.apply(&r);
    for (x, y) in [(300.0, 100.0), (300.0, 250.0)] {
        let r = h.click(x, y, Modifiers::NONE);
        h.apply(&r);
    }
    let mask = h.children(&solid.child("masks").unwrap())[0].clone();
    assert_eq!(h.name(&mask), "Mask 1");
    assert!(!h.bezier(&mask).closed);
    // An open mask is mode None until it is closed (AE 26).
    assert_eq!(h.value(&mask, "mode"), Some(Value::Enum("none".into())));
    // Back on the first vertex: closed, and the Pen starts over.
    let r = h.click(101.0, 101.0, Modifiers::NONE);
    one(&r, "path.set_vertices");
    h.apply(&r);
    let b = h.bezier(&mask);
    assert!(b.closed);
    assert_eq!(b.vertices, [[100.0, 100.0], [300.0, 100.0], [300.0, 250.0]]);
    assert_eq!(h.value(&mask, "mode"), Some(Value::Enum("add".into())));
    assert!(h.viewer.pen.drawing.is_none());
    // Shift: the segment from the last vertex snaps to 45°.
    let r = h.click(400.0, 50.0, Modifiers::NONE);
    h.apply(&r);
    let r = h.click(500.0, 140.0, Modifiers::SHIFT);
    h.apply(&r);
    let masks = h.children(&solid.child("masks").unwrap());
    assert_eq!(masks.len(), 2);
    let b = h.bezier(&masks[1]);
    let d = [
        b.vertices[1][0] - b.vertices[0][0],
        b.vertices[1][1] - b.vertices[0][1],
    ];
    assert!((d[0] - d[1]).abs() < 0.01, "45°: {d:?}");
}

#[test]
fn vertex_tools_and_the_pen_over_paths() {
    let mut h = H::new();
    let solid = h.layer("solid");
    h.run(
        "mask.create",
        json!({"layer": solid, "kind": "rect", "position": [200.0, 150.0], "size": [200.0, 100.0]}),
    );
    let mask = h.children(&solid.child("masks").unwrap())[0].clone();
    h.select(&[&solid]);
    // Add Vertex: click the top edge (AE order: top right first, clockwise; the
    // top edge is the closing segment 3 → 0).
    h.tools().lock().set(Tool::AddVertex);
    let r = h.click(200.0, 100.0, Modifiers::NONE);
    assert_eq!(one(&r, "path.insert_vertex")["segment"], 3);
    h.apply(&r);
    let b = h.bezier(&mask);
    assert_eq!(b.vertices.len(), 5);
    assert!(near(b.vertices[4], [200.0, 100.0]));
    // Delete Vertex: click it again.
    h.tools().lock().set(Tool::DeleteVertex);
    let r = h.click(200.0, 100.0, Modifiers::NONE);
    assert_eq!(one(&r, "path.delete_vertex")["index"], 4);
    h.apply(&r);
    assert_eq!(h.bezier(&mask).vertices.len(), 4);
    // Convert Vertex: a click on a corner does nothing; a drag pulls out
    // symmetric handles; a click on a smooth vertex makes it a corner (AE 26).
    h.tools().lock().set(Tool::ConvertVertex);
    let r = h.click(300.0, 100.0, Modifiers::NONE);
    assert!(r.invocations.is_empty(), "{:?}", r.invocations);
    let r = h.click_drag((300.0, 100.0), (30.0, 0.0), Modifiers::NONE);
    one(&r, "path.set_vertices");
    h.apply(&r);
    assert!(!bae_motion::path::is_corner(&h.bezier(&mask), 0));
    let r = h.click(300.0, 100.0, Modifiers::NONE);
    h.apply(&r);
    assert!(bae_motion::path::is_corner(&h.bezier(&mask), 0));
    let r = h.click_drag((300.0, 200.0), (0.0, 30.0), Modifiers::NONE);
    h.apply(&r);
    let b = h.bezier(&mask);
    assert!(near(b.out_tangents[1], [0.0, 30.0]) && near(b.in_tangents[1], [0.0, -30.0]));
    // The Pen over a segment adds, over a vertex deletes, Alt over a vertex
    // converts.
    h.tools().lock().set(Tool::Pen);
    // (The bottom edge is curved now; the left edge is straight.)
    let r = h.click(100.0, 150.0, Modifiers::NONE);
    assert_eq!(one(&r, "path.insert_vertex")["segment"], 2);
    h.apply(&r);
    assert_eq!(h.bezier(&mask).vertices.len(), 5);
    // Alt over the smooth vertex (300, 200): Convert Vertex makes it a corner.
    let r = h.click(300.0, 200.0, Modifiers::ALT);
    one(&r, "path.set_vertices");
    h.apply(&r);
    assert!(bae_motion::path::is_corner(&h.bezier(&mask), 1));
    let r = h.click(100.0, 100.0, Modifiers::NONE);
    one(&r, "path.delete_vertex");
    h.apply(&r);
    assert_eq!(h.bezier(&mask).vertices.len(), 4);
    assert!(h.viewer.pen.drawing.is_none(), "no new path was started");
}

#[test]
fn rotobezier_pen_paths_get_automatic_tangents() {
    let mut h = H::new();
    h.tools().lock().options.roto_bezier = true;
    h.tools().lock().set(Tool::Pen);
    for (x, y) in [(100.0, 100.0), (200.0, 50.0), (300.0, 100.0)] {
        let r = h.click(x, y, Modifiers::NONE);
        h.apply(&r);
    }
    let layer = query::comp_layers(&h.stage, &h.comp)[0].clone();
    let group = h.contents(&layer)[0].clone();
    let path = h.contents(&group)[0].clone();
    let b = h.bezier(&path);
    assert_eq!(b.vertices.len(), 3);
    assert!(bae_motion::path::is_corner(&b, 0) && bae_motion::path::is_corner(&b, 2));
    // The middle vertex is smooth, along the line through its neighbours, each
    // handle a third of its own segment (AE 26).
    let third = 100f64.hypot(50.0) / 3.0;
    assert!(
        near(b.out_tangents[1], [third, 0.0]),
        "{:?}",
        b.out_tangents[1]
    );
    assert!(
        near(b.in_tangents[1], [-third, 0.0]),
        "{:?}",
        b.in_tangents[1]
    );
}

#[test]
fn command_makes_the_pen_the_selection_tool() {
    let mut h = H::new();
    let solid = h.layer("solid");
    h.tools().lock().set(Tool::Pen);
    // Cmd/Ctrl-click selects the layer instead of starting a path.
    let r = h.click(320.0, 180.0, Modifiers::COMMAND);
    assert!(r.invocations.is_empty(), "{:?}", r.invocations);
    assert_eq!(
        h.session().lock().selected_layers,
        std::slice::from_ref(&solid)
    );
    assert!(h.viewer.pen.drawing.is_none());
    // An open mask path ends when Cmd-clicking away deselects the layer.
    let r = h.click(100.0, 100.0, Modifiers::NONE);
    h.apply(&r);
    let r = h.click(200.0, 100.0, Modifiers::NONE);
    h.apply(&r);
    assert!(h.viewer.pen.drawing.is_some());
    h.session().lock().selected_layers.clear();
    h.frame(Vec::new(), Modifiers::NONE);
    assert!(h.viewer.pen.drawing.is_none());
    assert_eq!(
        h.tools().lock().current(),
        Tool::Pen,
        "the tool stays the Pen"
    );
}

#[test]
fn vertex_tool_can_add_a_vertex_to_only_the_current_mask_key() {
    let mut h = H::new();
    let solid = h.layer("solid");
    h.run(
        "mask.create",
        json!({"layer": solid, "kind":"rect","position":[200.0,150.0],"size":[200.0,100.0]}),
    );
    let mask = h.children(&solid.child("masks").unwrap())[0].clone();
    h.run(
        "attr.set_animated",
        json!({"path":mask, "attr":"path","animated":true,"time":0}),
    );
    let mut prefs = bae_prefs::Preferences::default();
    prefs.set("composition.preserve_constant_vertex_feather_count", false);
    h.resources
        .insert(std::sync::Arc::new(bae_prefs::PrefsStore::new(prefs)));
    h.select(&[&solid]);
    h.tools().lock().set(Tool::AddVertex);
    let actions = h.click(200.0, 100.0, Modifiers::NONE);
    let args = one(&actions, "path.set_vertices");
    assert_eq!(args["vertices"].as_array().unwrap().len(), 5);
    assert!(args.get("topology").is_none());
    h.apply(&actions);
}

/// AE: Cmd/Ctrl+Alt/Option with the Selection tool over a path is the Pen:
/// on a segment it adds a vertex, on a vertex it converts it (a drag pulls
/// out handles, a click makes a smooth vertex a corner); off the paths it
/// stays the Selection tool.
#[test]
fn command_alt_makes_the_selection_tool_the_vertex_tools() {
    let mut h = H::new();
    let solid = h.layer("solid");
    h.run(
        "mask.create",
        json!({"layer": solid, "kind": "rect", "position": [200.0, 150.0], "size": [200.0, 100.0]}),
    );
    let mask = h.children(&solid.child("masks").unwrap())[0].clone();
    h.select(&[&solid]);
    h.tools().lock().set(Tool::Selection);
    let both = Modifiers::COMMAND | Modifiers::ALT;
    let r = h.click(200.0, 100.0, both);
    assert_eq!(one(&r, "path.insert_vertex")["segment"], 3);
    h.apply(&r);
    assert_eq!(h.bezier(&mask).vertices.len(), 5);
    let r = h.click_drag((300.0, 200.0), (0.0, 30.0), both);
    one(&r, "path.set_vertices");
    h.apply(&r);
    let b = h.bezier(&mask);
    assert!(near(b.out_tangents[1], [0.0, 30.0]) && near(b.in_tangents[1], [0.0, -30.0]));
    let r = h.click(300.0, 200.0, both);
    h.apply(&r);
    assert!(bae_motion::path::is_corner(&h.bezier(&mask), 1));
    // Off the paths: no path is started.
    let r = h.click(250.0, 150.0, both);
    assert!(r.invocations.is_empty(), "{:?}", r.invocations);
    assert!(h.viewer.pen.drawing.is_none());
    assert_eq!(h.tools().lock().current(), Tool::Selection);
}

use bae_motion::tool_path::Pen;
use std::sync::Arc;
fn bspline(h: &mut H) -> (Arc<Pen>, bae_app::Registry<dyn bae_model::DynCommand>) {
    use crate::tools::extensions::Replacement;
    let tool = Arc::new(Pen::new("org.bae.bspline", "bspline", true));
    let reg = bae_app::Registry::default();
    let replacement = Replacement {
        name: "B-Spline Pen".into(),
        command: tool.clone(),
        code: Arc::new(
            bae_script::tool::prepare(include_str!(
                "../../../../../plugins/examples/bspline/tool.js"
            ))
            .unwrap(),
        ),
    };
    h.tools().lock().install_extensions(
        "org.bae.bspline",
        std::iter::once(replacement),
        std::iter::empty(),
        &reg,
    );
    h.reg.register_dyn(reg.get(tool.id()).unwrap()).unwrap();
    h.tools().lock().choose_pen(Some(tool.id()));
    h.tools().lock().set(Tool::Pen);

    (tool, reg)
}
fn request_point(h: &mut H, x: f64) -> PanelRequests {
    let mut r = h.click(x, 80., Modifiers::NONE);
    for _ in 0..50 {
        if !r.invocations.is_empty() {
            break;
        }
        std::thread::yield_now();
        r = h.frame(Vec::new(), Modifiers::NONE);
    }
    one(&r, h.tools().lock().selected_pen().unwrap());
    r
}

fn place(h: &mut H, x: f64) {
    let r = request_point(h, x);
    h.apply(&r);
}

#[test]
fn viewer_tool_adds_an_ordinary_path_and_one_undo_step_per_point() {
    for mask in [true, false] {
        let mut h = H::new();
        if mask {
            let layer = h.layer("solid");
            h.select(&[&layer]);
        }
        let (tool, reg) = bspline(&mut h);
        place(&mut h, 100.);
        let layer = query::comp_layers(&h.stage, &h.comp)[0].clone();
        let path = if mask {
            h.stage.children(&layer.child("masks").unwrap())[0].clone()
        } else {
            h.contents(&h.contents(&layer)[0])[0].clone()
        };
        let read = |h: &H| {
            tool.controls(&h.stage, &path, bae_model::Time::ZERO)
                .unwrap()
                .as_array()
                .unwrap()
                .len()
        };
        assert_eq!(read(&h), 1);
        let point = h.bezier(&path);
        place(&mut h, 320.);
        assert_eq!(read(&h), 2);
        h.stage.undo(&h.author).unwrap();
        assert_eq!(read(&h), 1);
        assert_eq!(h.bezier(&path), point);
        h.tools().lock().install_extensions(
            "org.bae.bspline",
            std::iter::empty(),
            std::iter::empty(),
            &reg,
        );
        assert!(h.tools().lock().selected_pen().is_none());
        assert!(reg.get(tool.id()).is_none());
    }
}

#[test]
fn viewer_tool_changing_time_cancels_the_drag_and_keeps_the_committed_vertex() {
    let mut h = H::new();
    bspline(&mut h);
    place(&mut h, 110.);
    let layer = query::comp_layers(&h.stage, &h.comp)[0].clone();
    let path = h.contents(&h.contents(&layer)[0])[0].clone();
    let before = h.bezier(&path);
    let start = h.screen(300., 120.);
    h.move_to(start, Modifiers::NONE, Vec::new());
    h.pointer_button(start, true, Modifiers::NONE);
    assert!(h.viewer.pen.busy());
    let info = query::comp_info(&h.stage, &h.comp).unwrap();
    h.session()
        .lock()
        .set_time(&info, bae_model::Time::from_seconds(1.));
    let p = h.screen(350., 175.);
    h.move_to(p, Modifiers::NONE, Vec::new());
    assert!(!h.viewer.pen.busy());
    assert!(
        h.pointer_button(p, false, Modifiers::NONE)
            .invocations
            .is_empty()
    );
    assert!(h.frame(Vec::new(), Modifiers::NONE).invocations.is_empty());
    assert_eq!(h.bezier(&path), before);
    assert!(
        h.session()
            .lock()
            .selected_groups
            .iter()
            .all(|id| crate::session::group_prim(id).as_ref() != Some(&path))
    );
}

#[test]
fn viewer_tool_queued_selection_never_steals_a_different_layer() {
    let mut h = H::new();
    let first = h.layer("solid");
    let other = h.layer("solid");
    h.select(&[&first]);
    bspline(&mut h);
    let request = request_point(&mut h, 100.);
    let invocation = &request.invocations[0];
    h.run(&invocation.id, invocation.params.clone());
    // Resolve the command receipt after another panel has changed selection.
    h.select(&[&other]);
    h.frame(Vec::new(), Modifiers::NONE);
    assert_eq!(
        h.session().lock().selected_layers.as_slice(),
        std::slice::from_ref(&other)
    );
    assert_eq!(h.stage.children(&first.child("masks").unwrap()).len(), 1);
    place(&mut h, 300.);
    assert_eq!(h.stage.children(&other.child("masks").unwrap()).len(), 1);
}

#[test]
fn viewer_tool_exit_discards_only_the_in_flight_gesture() {
    for escape in [true, false] {
        let mut h = H::new();
        bspline(&mut h);
        place(&mut h, 100.);
        let layer = query::comp_layers(&h.stage, &h.comp)[0].clone();
        let path = h.contents(&h.contents(&layer)[0])[0].clone();
        let before = h.bezier(&path);
        let at = h.screen(230., 100.);
        h.move_to(at, Modifiers::NONE, Vec::new());
        h.pointer_button(at, true, Modifiers::NONE);
        assert!(h.viewer.pen.busy());
        if escape {
            h.key(Key::Escape);
        } else {
            h.tools().lock().set(Tool::Selection);
            h.frame(Vec::new(), Modifiers::NONE);
        }
        assert!(!h.viewer.pen.busy());
        assert!(
            h.pointer_button(at, false, Modifiers::NONE)
                .invocations
                .is_empty()
        );
        assert_eq!(h.bezier(&path), before);
        assert!(h.session().lock().selected_groups.is_empty());
    }
}

#[test]
fn viewer_tool_primary_release_returns_without_reentering_the_input_lock() {
    let mut h = H::new();
    bspline(&mut h);
    let at = h.screen(180., 110.);
    h.move_to(at, Modifiers::NONE, Vec::new());
    h.pointer_button(at, true, Modifiers::NONE);
    assert!(h.viewer.pen.busy());
    // A real click sets Response::CLICKED on release. Checking its count
    // inside Ui::input would take the same context lock a second time.
    h.pointer_button(at, false, Modifiers::NONE);
    assert!(!h.viewer.pen.busy());
}

// Move in screen points, independent of the test composition's zoom.
fn jitter(h: &mut H, at: (f64, f64), far: bool, m: Modifiers) -> PanelRequests {
    let a = h.screen(at.0, at.1);
    let jitter = if cfg!(target_os = "macos") { 1. } else { 3.84 };
    let b = a + egui::vec2(0., jitter);
    h.move_to(a, m, vec![]);
    h.pointer_button(a, true, m);
    if far {
        h.move_to(a + egui::vec2(0., 27.), m, vec![]);
    }
    h.move_to(b, m, vec![]);
    h.pointer_button(b, false, m)
}

#[test]
fn light_press_keeps_a_shape_corner_even_after_excursion_or_snapping() {
    let mut h = H::new();
    h.tools().lock().set(Tool::Pen);
    for (at, far, m) in [
        ((100., 100.), false, Modifiers::NONE),
        ((250., 100.), true, Modifiers::NONE),
        ((350., 175.), false, Modifiers::SHIFT),
    ] {
        let r = jitter(&mut h, at, far, m);
        h.apply(&r);
    }
    let layer = &query::comp_layers(&h.stage, &h.comp)[0];
    let path = &h.contents(&h.contents(layer)[0])[0];
    let shape = h.bezier(path);
    assert_eq!(shape.vertices.len(), 3);
    assert_eq!(shape.in_tangents, [[0.; 2]; 3]);
    assert_eq!(shape.out_tangents, [[0.; 2]; 3]);
    let r = h.click_drag((405., 250.), (32., 26.), Modifiers::SHIFT);
    h.apply(&r);
    let [x, y] = h.bezier(path).out_tangents[3];
    assert!(x > 0. && (x - y).abs() < 0.001);
}

#[test]
fn light_press_closing_a_mask_preserves_curves_and_converting_makes_a_corner() {
    let mut h = H::new();
    let solid = h.layer("solid");
    h.select(&[&solid]);
    h.tools().lock().set(Tool::Pen);
    let r = h.click_drag((100., 100.), (20., 0.), Modifiers::NONE);
    h.apply(&r);
    let mask = h.children(&solid.child("masks").unwrap())[0].clone();
    let first = h.bezier(&mask);
    for at in [(300., 100.), (300., 250.), (101., 100.)] {
        let r = jitter(&mut h, at, true, Modifiers::NONE);
        h.apply(&r);
    }
    let p = h.bezier(&mask);
    assert!(p.closed);
    assert_eq!(p.in_tangents[0], first.in_tangents[0]);
    assert_eq!(p.out_tangents[0], first.out_tangents[0]);
    assert!(bae_motion::path::is_corner(&p, 1));
    h.tools().lock().set(Tool::ConvertVertex);
    let r = jitter(&mut h, (100., 100.), true, Modifiers::NONE);
    h.apply(&r);
    assert!(bae_motion::path::is_corner(&h.bezier(&mask), 0));
}

#[test]
fn light_press_does_not_draw_a_tiny_rectangle_or_move_a_pin() {
    let mut h = H::new();
    h.tools().lock().set(Tool::Rectangle);
    let r = jitter(&mut h, (300., 100.), true, Modifiers::NONE);
    assert!(r.invocations.is_empty());
    let solid = h.solid([200., 100.], [320., 180.]);
    h.select(&[&solid]);
    h.frame(vec![], Modifiers::NONE);
    h.tools().lock().set(Tool::PuppetPosition);
    let r = h.click(320., 180., Modifiers::NONE);
    h.apply(&r);
    h.frame(vec![], Modifiers::NONE);
    let r = jitter(&mut h, (320., 180.), true, Modifiers::NONE);
    assert!(r.invocations.is_empty());
    assert!(h.session().lock().scrub.is_none());
}

#[test]
fn light_press_does_not_inflate_a_mask_feather() {
    let mut h = H::new();
    let solid = h.layer("solid");
    h.run(
        "mask.create",
        json!({"layer": solid, "kind": "rect",
        "position": [200., 150.], "size": [200., 100.]}),
    );
    let mask = h.children(&solid.child("masks").unwrap())[0].clone();
    h.select(&[&solid]);
    h.tools().lock().set(Tool::MaskFeather);
    let r = jitter(&mut h, (200., 100.), true, Modifiers::NONE);
    h.apply(&r);
    assert_eq!(h.bezier(&mask).feather[0].radius, 0.);
    let r = jitter(&mut h, (200., 100.), false, Modifiers::NONE);
    assert!(r.invocations.is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn pen_handle_length_matches_ae_at_full_and_half_zoom() {
    // AE 26.2.1: at two screen points the whole displacement counts.
    for zoom in [1.0, 0.5] {
        let mut h = H::new();
        let solid = h.layer("solid");
        h.select(&[&solid]);
        h.tools().lock().set(Tool::Pen);
        h.viewer.zoom = Some(zoom);
        h.frame(vec![], Modifiers::NONE);
        for (i, dx) in [1., 2., 8., 0.].into_iter().enumerate() {
            let press = h.screen(140. + 100. * i as f64, 175.);
            let end = press + egui::vec2(dx, 0.);
            h.move_to(press, Modifiers::NONE, vec![]);
            h.pointer_button(press, true, Modifiers::NONE);
            if dx == 0. {
                h.move_to(press + egui::vec2(8., 0.), Modifiers::NONE, vec![]);
            }
            h.move_to(end, Modifiers::NONE, vec![]);
            let r = h.pointer_button(end, false, Modifiers::NONE);
            h.apply(&r);
            let mask = h.children(&solid.child("masks").unwrap())[0].clone();
            let path = h.bezier(&mask);
            let n = if dx >= 2. { f64::from(dx / zoom) } else { 0. };
            assert!(near(path.out_tangents[i], [n, 0.]));
            assert!(near(path.in_tangents[i], [-n, 0.]));
        }
    }
}
