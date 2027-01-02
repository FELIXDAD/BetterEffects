//! Path values are geometry. Only their temporal progress can be edited in a graph.
use super::*;
use crate::graph::GraphType;

fn scene(shape: bool, end: f64) -> (H, PrimPath, [KeyRef; 2]) {
    let mut h = H::new();
    let triangle = |x: f64| bae_model::BezierPath {
        vertices: vec![[x, 0.], [x + 25., 0.], [x, 25.]],
        in_tangents: vec![[0.; 2]; 3],
        out_tangents: vec![[0.; 2]; 3],
        closed: true,
        ..Default::default()
    };
    let target = if shape {
        let out = h.run(
            "shape.add",
            json!({"comp":h.comp, "kind":"path", "path":triangle(0.)}),
        );
        h.layer = path(&out["layer"]);
        let group = path(&out["group"]);
        h.stage
            .children(&group.child(query::CONTENTS).unwrap())
            .into_iter()
            .find(|p| {
                h.stage
                    .prim(p)
                    .is_some_and(|v| v.is_a(&bae_model::PrimType::PATH))
            })
            .unwrap()
    } else {
        path(
            &h.run(
                "mask.create",
                json!({"layer":h.layer,"kind":"path","path":triangle(0.)}),
            )["mask"],
        )
    };
    let keys = [1., end].map(|t| KeyRef::new(target.clone(), "path", Time::from_seconds(t)));
    h.run(
        "attr.set_animated",
        json!({"path":target,"attr":"path","animated":true,"time":keys[0].time}),
    );
    for (key, x) in keys.iter().zip([0., 100.]) {
        h.run("attr.set_at",json!({"path":target,"attr":"path","time":key.time,"value":Value::Bezier(triangle(x).into())}));
    }
    h.session().lock().selected_props = vec![(target.clone(), "path".to_owned())];
    h.session().lock().selected_keys = keys.to_vec();
    (h, target, keys)
}

#[test]
fn mask_and_shape_path_value_graph_draws_progress_but_does_not_edit_vertices() {
    for shape in [false, true] {
        let (mut h, target, keys) = scene(shape, 4.);
        let mut tl = h.graph();
        tl.graph.settings.graph_type = GraphType::Value;
        tl.graph.settings.show_reference = false;
        h.painted_text = Some(Vec::new());
        h.frame(&mut tl, vec![], Modifiers::NONE);
        let va = vaxis(&mut tl, "path");
        let a = pos2(x_of(&tl, 1.), va.y(0.));
        let b = pos2(x_of(&tl, 4.), va.y(1.));
        assert!(
            h.painted_shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Path(line)
            if line.points.first().is_some_and(|p| p.distance(a) < 0.5)
            && line.points.last().is_some_and(|p| p.distance(b) < 0.5))),
            "path progress line"
        );
        assert!(tl.graph.last.handles.is_empty());
        let before = query::attr_spec(&h.stage, &target, "path").unwrap().clone();
        assert!(
            h.drag(&mut tl, b, b + vec2(12., 32.), Modifiers::NONE)
                .invocations
                .is_empty()
        );
        assert!(
            h.click(&mut tl, a.lerp(b, 0.5), cmd())
                .invocations
                .is_empty()
        );
        h.session().lock().selected_keys = keys.to_vec();
        let ease = button_rect(&mut tl, "Easy Ease");
        assert!(
            h.click(&mut tl, ease.center(), Modifiers::NONE)
                .invocations
                .is_empty()
        );
        assert_eq!(query::attr_spec(&h.stage, &target, "path"), Some(&before));
    }
}

#[test]
fn mask_and_shape_path_speed_handles_change_the_actual_morph_in_one_undo() {
    for shape in [false, true] {
        let (mut h, target, keys) = scene(shape, 4.);
        let before = query::attr_spec(&h.stage, &target, "path").unwrap().clone();
        let mut tl = h.graph();
        for (i, key) in keys.iter().enumerate() {
            if i == 1 {
                tl.graph.settings.graph_type = GraphType::Speed;
            }
            h.session().lock().selected_keys = keys.to_vec();
            h.frame(&mut tl, vec![], Modifiers::NONE);
            let va = vaxis(&mut tl, "path");
            let pos = key_pos(&mut tl, key, 0);
            assert!(
                (pos.y - va.y(1.)).abs() < 0.1,
                "linear speed is 1 over the whole segment"
            );
            h.click(&mut tl, pos, Modifiers::NONE);
            assert_eq!(h.session().lock().selected_keys, std::slice::from_ref(key));
            h.frame(&mut tl, vec![], Modifiers::NONE);
            let handle = handle_pos(&mut tl, key, i == 0);
            assert!((handle.y - pos.y).abs() < 0.1);
            let to = handle + vec2(if i == 0 { 14. } else { -14. }, -45.);
            let r = h.drag(&mut tl, handle, to, Modifiers::NONE);
            assert_eq!(r.invocations.len(), 1);
            h.apply(&r);
            let spec = query::attr_spec(&h.stage, &target, "path").unwrap();
            let edited = &spec.keyframes[&key.time];
            let ease = if i == 0 {
                edited.ease_out[0]
            } else {
                edited.ease_in[0]
            };
            assert!(ease.speed > 1. && ease.influence > 17., "{ease:?}");
            for k in &keys {
                assert_eq!(
                    spec.keyframes[&k.time].value,
                    before.keyframes[&k.time].value
                );
            }
            let Value::Bezier(path) =
                query::sample_attr(&h.stage, &target, "path", Time::from_seconds(2.5)).unwrap()
            else {
                panic!()
            };
            let x = path.vertices[0][0];
            assert!(if i == 0 { x > 50. } else { x < 50. }, "{x}");
            h.undo();
            assert_eq!(query::attr_spec(&h.stage, &target, "path"), Some(&before));
        }
    }
}
