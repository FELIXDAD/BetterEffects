//! Edit the two keys created by Enable Time Remapping through the graph.

use super::*;
use crate::graph::GraphType;

const REMAP: &str = "time_remap";

fn remapped() -> H {
    let mut h = H::new();
    let source = h.run(
        "comp.create",
        json!({"width":64,"height":36,"fps":30,"duration":4*SEC}),
    );
    h.layer = path(
        &h.run(
            "layer.create",
            json!({"comp":h.comp,"kind":"pre_comp","source":source["path"]}),
        )["path"],
    );
    h.run(
        "layer.time_remap",
        json!({"layers":[h.layer],"enabled":true}),
    );
    h
}

#[test]
fn remap_pen_adds_source_time_in_both_graphs() {
    for mode in [GraphType::Value, GraphType::Speed] {
        let mut h = remapped();
        let tools = crate::tools::SharedTools::default();
        tools.lock().set(crate::tools::Tool::Pen);
        h.resources.insert(tools);
        let mut tl = h.graph();
        tl.graph_editor().settings.graph_type = mode;
        h.frame(&mut tl, vec![], Modifiers::NONE);
        let a = key_pos(&mut tl, &h.key(REMAP, 0.), 0);
        let b = key_pos(&mut tl, &h.key(REMAP, 4.), 0);
        let r = h.click(&mut tl, a.lerp(b, 0.25), Modifiers::NONE);
        assert_eq!(r.invocations.len(), 1);
        h.apply(&r);
        assert_eq!(
            h.spec(REMAP).keyframes[&Time(SEC)].value,
            Value::Time(Time(SEC))
        );
        assert_eq!(h.session().lock().selected_keys, [h.key(REMAP, 1.)]);
        h.undo();
        assert_eq!(h.spec(REMAP).keyframes.len(), 2);
    }
}

#[test]
fn remap_speed_has_seconds_per_second_and_alt_converts_a_key() {
    let mut h = remapped();
    h.painted_text = Some(Vec::new());
    let mut tl = h.graph();
    tl.graph_editor().settings.graph_type = GraphType::Speed;
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let secs = bae_ui::tr("sec");
    assert!(
        h.painted_text
            .as_ref()
            .unwrap()
            .iter()
            .any(|(s, _)| s.ends_with(&format!("{secs}/{secs}")))
    );
    let end = h.key(REMAP, 4.);
    let at = key_pos(&mut tl, &end, 0);
    let r = h.click(&mut tl, at, alt());
    assert_eq!(r.invocations.len(), 1);
    h.apply(&r);
    assert_eq!(
        h.spec(REMAP).keyframes[&end.time].interp_in,
        Interpolation::Bezier
    );
    h.undo();
    assert_eq!(
        h.spec(REMAP).keyframes[&end.time].interp_in,
        Interpolation::Linear
    );
}
