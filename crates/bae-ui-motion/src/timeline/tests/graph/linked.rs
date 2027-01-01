//! Constrain Proportions in both graphs, including a selection made before relinking.

use super::*;

const SCALE: &str = "transform:scale";

fn drag_once(h: &mut H, tl: &mut TimelinePanel, from: Pos2, by: egui::Vec2) -> bae_model::AttrSpec {
    let before = h.spec(SCALE);
    let r = h.drag(tl, from, from + by, Modifiers::NONE);
    assert_eq!(r.invocations.len(), 1);
    assert_eq!(r.invocations[0].id, "key.edit");
    h.apply(&r);
    let after = h.spec(SCALE);
    assert_ne!(before, after);
    h.undo();
    assert_eq!(h.spec(SCALE), before);
    h.frame(tl, vec![], Modifiers::NONE);
    after
}

#[test]
fn coincident_keys_and_handles_follow_the_live_chain() {
    for speed in [false, true] {
        let mut h = H::new();
        h.keys(SCALE, &[(1., vec3(100., 100.)), (3., vec3(200., 200.))]);
        let key = h.key(SCALE, 1.);
        h.run("key.ease", json!({"keys":[key,h.key(SCALE,3.)]}));
        h.session().lock().reveal.insert(
            h.layer.clone(),
            crate::session::Reveal::Attrs(vec![SCALE.into()]),
        );
        let mut tl = h.graph();
        if speed {
            tl.graph_editor().settings.graph_type = crate::graph::GraphType::Speed;
            h.frame(&mut tl, vec![], Modifiers::NONE);
        }
        let point = key_pos(&mut tl, &key, 0);
        h.click(&mut tl, point, Modifiers::NONE);
        h.frame(&mut tl, vec![], Modifiers::NONE);
        let before = h.spec(SCALE);
        let initial = &before.keyframes[&key.time];
        for flag in [None, Some(true), Some(false)] {
            if flag.is_some() {
                let pos = tl
                    .last_chains
                    .iter()
                    .find(|(_, a, _)| a == SCALE)
                    .unwrap()
                    .2
                    .center();
                let r = h.click(&mut tl, pos, Modifiers::NONE);
                h.apply(&r);
                h.frame(&mut tl, vec![], Modifiers::NONE);
            }
            assert_eq!(
                query::attr_spec(&h.stage, &h.layer, "transform:scale_unlinked")
                    .and_then(|s| s.value.clone()),
                flag.map(Value::Bool)
            );
            assert_eq!(h.session().lock().selected_keys, std::slice::from_ref(&key));
            let linked = flag != Some(true);
            let handle = handle_pos(&mut tl, &key, true);
            let after = drag_once(&mut h, &mut tl, handle, vec2(20., -25.));
            let result = &after.keyframes[&key.time];
            assert_eq!(result.value, initial.value);
            let e = &result.ease_out;
            assert_ne!(e[0].speed, 0.);
            assert_ne!(e[0].influence, initial.ease_out[0].influence);
            assert_eq!(e[1], if linked { e[0] } else { initial.ease_out[1] });
            assert_eq!(e[2], initial.ease_out[2]);
            let after = drag_once(&mut h, &mut tl, point, vec2(0., -22.));
            let result = &after.keyframes[&key.time];
            if speed {
                assert_ne!(result.ease_out[0].speed, 0.);
                assert_eq!(
                    result.ease_out[1].speed,
                    if linked { result.ease_out[0].speed } else { 0. }
                );
                assert_eq!(result.value, initial.value);
            } else {
                let Value::Vec3([x, y, z]) = result.value else {
                    panic!()
                };
                assert!(x > 100.);
                assert_eq!([y, z], [if linked { x } else { 100. }, 0.]);
                assert_eq!(result.ease_out, initial.ease_out);
            }
        }
    }
}

#[test]
fn linked_3d_graph_preserves_offsets_and_the_other_side() {
    for speed in [false, true] {
        let mut h = H::new();
        h.run(
            "attr.set",
            json!({"path":h.layer,"attr":"three_d","value":Value::Bool(true)}),
        );
        let v = |x| json!(Value::Vec3([x, x * 1.5, x * 2.]));
        h.keys(SCALE, &[(1., v(70.)), (3., v(100.)), (5., v(130.))]);
        let key = h.key(SCALE, 3.);
        let eases = [8., 12., 16.].map(|speed| bae_model::Ease {
            speed,
            influence: 35.,
        });
        h.run("key.edit",json!({"edits":[{"key":key,"interp_in":"bezier","interp_out":"bezier","ease_in":eases,"ease_out":eases}]}));
        let mut tl = h.graph();
        if speed {
            tl.graph_editor().settings.graph_type = crate::graph::GraphType::Speed;
            h.frame(&mut tl, vec![], Modifiers::NONE);
        }
        let pt = key_pos(&mut tl, &key, 0);
        h.click(&mut tl, pt, Modifiers::NONE);
        h.frame(&mut tl, vec![], Modifiers::NONE);
        let after = drag_once(&mut h, &mut tl, pt, vec2(0., -22.));
        let k = &after.keyframes[&key.time];
        assert_eq!(k.ease_in, eases);
        if speed {
            for (e, old) in k.ease_out.iter().zip(eases) {
                assert!((e.speed - old.speed - (k.ease_out[0].speed - 8.)).abs() < 1e-6);
            }
        } else {
            let Value::Vec3([x, y, z]) = k.value else {
                panic!()
            };
            assert!((y - x - 50.).abs() < 1e-6 && (z - x - 100.).abs() < 1e-6);
        }
        let handle = handle_pos(&mut tl, &key, true);
        let after = drag_once(&mut h, &mut tl, handle, vec2(25., -16.));
        let k = &after.keyframes[&key.time];
        assert_eq!(k.ease_in, eases);
        for (e, old) in k.ease_out.iter().zip(eases) {
            assert!(e.speed > old.speed && e.influence > old.influence);
            if speed {
                assert_eq!(e.influence, k.ease_out[0].influence);
                assert!((e.speed - old.speed - (k.ease_out[0].speed - 8.)).abs() < 1e-6);
            }
        }
    }
}

#[test]
fn marquee_and_transform_box_respect_the_chain() {
    for linked in [true, false] {
        let mut h = H::new();
        h.keys(SCALE, &[(1., vec3(100., 100.)), (3., vec3(200., 200.))]);
        h.run(
            "attr.constrain",
            json!({"paths":[h.layer],"attr":SCALE,"on":linked}),
        );
        let mut tl = h.graph();
        let k = h.key(SCALE, 3.);
        let a = key_pos(&mut tl, &h.key(SCALE, 1.), 0);
        let b = key_pos(&mut tl, &k, 0);
        h.drag(
            &mut tl,
            a + vec2(-10., 10.),
            b + vec2(10., -10.),
            Modifiers::NONE,
        );
        h.frame(&mut tl, vec![], Modifiers::NONE);
        let from =
            tl.graph_editor().last.selection_box.unwrap().center_top() - vec2(0., BOX_GRIP_HALF);
        let after = drag_once(&mut h, &mut tl, from, vec2(0., 35.));
        let Value::Vec3([x, y, _]) = after.keyframes[&k.time].value else {
            panic!()
        };
        assert!(x < 200.);
        assert_eq!(y, if linked { x } else { 200. });
    }
}

#[test]
fn nested_properties_use_their_own_chain() {
    for (kind, attr) in [
        ("ShapeGroup", SCALE),
        ("TextAnimator", "animator:scale"),
        ("ShapeOperator", "repeater:scale"),
        ("Ellipse", "size"),
        ("Rect", "size"),
        ("Mask", "feather"),
    ] {
        let mut h = H::new();
        let path = h.layer.child("Item").unwrap();
        h.run("prim.create", json!({"path":path,"prim_type":kind}));
        h.run(
            "attr.set_animated",
            json!({"path":path,"attr":attr,"animated":true,"time":Time(SEC)}),
        );
        let v = if kind == "TextAnimator" {
            Value::Vec3([200.; 3])
        } else {
            Value::Vec2([200.; 2])
        };
        h.run(
            "attr.set_at",
            json!({"path":path,"attr":attr,"time":Time(3*SEC),"value":v}),
        );
        let key = KeyRef::new(path.clone(), attr, Time(SEC));
        h.run("key.ease", json!({"keys":[key]}));
        let mut tl = h.graph();
        let from = key_pos(&mut tl, &key, 0);
        h.click(&mut tl, from, Modifiers::NONE);
        h.frame(&mut tl, vec![], Modifiers::NONE);
        let start = handle_pos(&mut tl, &key, true);
        let r = h.drag(&mut tl, start, start + vec2(12., -20.), Modifiers::NONE);
        h.apply(&r);
        let e = &query::attr_spec(&h.stage, &path, attr).unwrap().keyframes[&key.time].ease_out;
        assert_ne!(e[0].speed, 0., "{kind}");
        assert_eq!(e[0], e[1], "{kind}");
        h.undo();
        assert_eq!(
            query::attr_spec(&h.stage, &path, attr).unwrap().keyframes[&key.time].ease_out[0].speed,
            0.
        );
    }
}
