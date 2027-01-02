use super::*;

#[test]
fn long_input_never_moves_the_canvas() {
    for zoom in [0.5, 2.] {
        for tool in [Tool::TypeHorizontal, Tool::TypeVertical] {
            for word in ["W", "宽"] {
                let mut h = H::new();
                h.fonts();
                h.tools().lock().set(tool);
                h.viewer.zoom = Some(zoom);
                h.frame(vec![], Modifiers::NONE);
                let before = h.screen(0., 0.);
                let bounds = h.extent;
                let area = h.viewer.last_area.unwrap();
                h.click(320., 180., Modifiers::NONE);
                let value = word.repeat(200);
                h.type_text(vec![Event::Text(value.clone())]);
                for _ in 0..3 {
                    h.frame(vec![], Modifiers::NONE);
                    assert_eq!(
                        h.extent, bounds,
                        "text expanded the viewer at {zoom}x {tool:?} {word}"
                    );
                    assert_eq!(h.screen(0., 0.), before);
                }
                let caret=h.shapes.iter().any(|s|matches!(s.shape,
                    egui::Shape::LineSegment{points,stroke} if stroke.width==1.5 &&
                    stroke.color==egui::Color32::WHITE && area.contains(points[0]+(points[1]-points[0])*0.5)));
                assert!(caret, "caret outside the viewer at {zoom}x {tool:?} {word}");
                let r = h.commit_text();
                assert_eq!(one(&r, "text.create")["text"], value);
                h.apply(&r);
                h.frame(vec![], Modifiers::NONE);
                assert_eq!(h.screen(0., 0.), before);
                assert_eq!(h.extent, bounds);
            }
        }
    }
}

#[test]
fn nine_hits_across_each_selected_text_box_edit_the_same_layer() {
    for case in [
        "plain",
        "vertical",
        "paragraph",
        "animated",
        "scale",
        "rotation",
    ] {
        // A commit normally goes through the command gate. Start each
        // point with a fresh document, never with a pending live override.
        for point in 0..9 {
            let mut h = H::new();
            h.fonts();
            let mut params = json!({"comp":h.comp,"text":"W  W","position":[200.,140.]});
            if case == "vertical" {
                params["line_orientation"] = json!("vertical")
            }
            if case == "paragraph" {
                params["box_size"] = json!([300., 180.])
            }
            let layer = path(&h.run("text.create", params)["path"]);
            let mut shift = 0.;
            let mut margin = 2.;
            match case {
                "animated" => {
                    let a = h.run(
                        "text.animate",
                        json!({"layers":[layer],"property":"position"}),
                    )["animators"][0]
                        .clone();
                    shift = 135.;
                    h.run(
                    "attr.set",
                    json!({"path":a,"attr":"animator:position","value":Value::Vec3([0.,shift,0.])}),
                );
                }
                "scale" => {
                    margin = 4.;
                    h.run("attr.set",json!({"path":layer,"attr":"transform:scale","value":Value::Vec3([50.,50.,100.])}));
                }
                "rotation" => {
                    h.run(
                        "attr.set",
                        json!({"path":layer,"attr":"transform:rotation","value":Value::Float(30.)}),
                    );
                }
                _ => {}
            }
            let doc = h.doc(&layer);
            assert_eq!(
                doc.line_orientation == bae_model::LineOrientation::Vertical,
                case == "vertical"
            );
            assert_eq!(doc.box_size.is_some(), case == "paragraph");
            let layout = h.layout(&doc);
            let rect = layout
                .box_rect
                .unwrap_or_else(|| layout.line_rect(&layout.lines[0]));
            let comp = bae_anim::evaluate_comp(&h.stage, &h.comp, bae_model::Time::ZERO).unwrap();
            let world = comp.layer(&layer).unwrap().world_matrix;
            h.tools().lock().set(if case == "vertical" {
                Tool::TypeVertical
            } else {
                Tool::TypeHorizontal
            });
            let x = [rect.x0 - margin, rect.center().x, rect.x1 + margin][point % 3];
            let y = [rect.y0 - margin, rect.center().y, rect.y1 + margin][point / 3];
            h.select(&[&layer]);
            h.time += 1.;
            h.frame(vec![], Modifiers::NONE);
            let p = world.transform_point3(bae_anim::glam::DVec3::new(x, y + shift, 0.));
            h.click(p.x, p.y, Modifiers::NONE);
            assert_eq!(
                h.viewer.type_tool.edited_layer(),
                Some(&layer),
                "missed selected text {case} at {p:?}"
            );
            h.frame(vec![], Modifiers::NONE);
            let typed = h.type_text(vec![Event::Text("!".into())]);
            assert!(typed.invocations.is_empty());
            let r = h.commit_text();
            let change = one(&r, "text.set_text");
            let mut want = doc.text.clone();
            want.insert(layout.cursor_at(x, y).unwrap(), '!');
            assert_eq!(change["text"], want, "nearest insertion {case} at {p:?}");
            assert_eq!(change["layer"], json!(layer));
        }
    }
}

#[test]
fn selected_text_wins_an_overlap_then_the_topmost_text_wins() {
    let mut h = H::new();
    h.fonts();
    let mut create = || {
        path(
            &h.run(
                "text.create",
                json!({"comp":h.comp,"text":"ABC","position":[200.,140.]}),
            )["path"],
        )
    };
    let a = create();
    let b = create();
    let layers = query::comp_layers(&h.stage, &h.comp);
    assert_eq!(layers.len(), 2);
    let bottom = if layers[0] == a { b } else { a };
    h.tools().lock().set(Tool::TypeHorizontal);
    h.select(&[&bottom]);
    h.click(210., 120., Modifiers::NONE);
    assert_eq!(
        h.viewer.type_tool.edited_layer(),
        Some(&bottom),
        "selected text must win"
    );
    h.escape();
    h.select(&[]);
    h.time += 1.;
    h.frame(vec![], Modifiers::NONE);
    h.click(210., 120., Modifiers::NONE);
    assert_eq!(h.viewer.type_tool.edited_layer(), Some(&layers[0]));
}
