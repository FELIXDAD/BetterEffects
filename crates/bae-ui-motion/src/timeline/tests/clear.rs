//! Edit > Clear, Backspace and Delete all invoke motion.delete.
use super::*;
use crate::actions::ids;
use bae_model::{effect::param_attr, layer_styles};

fn clear(h: &mut H, tl: &mut TimelinePanel, layer: &PrimPath) -> bool {
    let r = h.action(tl, Invocation::new(ids::DELETE));
    assert!(r.invocations.iter().all(|i| i.id != "layer.delete"));
    h.apply(&r);
    assert!(h.stage.has_prim(layer));
    !r.invocations.is_empty()
}

fn group(h: &mut H, layer: &PrimPath, parents: &[&str], id: &str) -> bool {
    let mut tl = TimelinePanel::default();
    tl.expanded.insert(layer.to_string());
    for parent in parents {
        tl.expanded.insert(format!("{layer}#{parent}"));
    }
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let name = tl.last_groups.iter().find(|r| r.0 == id).unwrap().2;
    h.click(&mut tl, name, Modifiers::NONE);
    assert!(h.session().lock().selected_groups.iter().any(|g| g == id));
    clear(h, &mut tl, layer)
}

fn styled() -> (H, PrimPath, PrimPath) {
    let mut h = H::new();
    let layer = h.layer.clone();
    for style in ["dropShadow", "outerGlow"] {
        h.run(
            "layer.styles",
            json!({"layers": [layer], "operation": "add", "style": style}),
        );
    }
    let path = layer.child(layer_styles::PRIM).unwrap();
    (h, layer, path)
}

#[test]
fn outer_glow_only_and_undo() {
    let (mut h, layer, path) = styled();
    let opacity = param_attr(302);
    h.run(
        "attr.set_expression",
        json!({"path": path, "attr": opacity, "source": "value"}),
    );
    let before = query::attr_spec(&h.stage, &path, &opacity).unwrap().clone();
    group(
        &mut h,
        &layer,
        &["styles"],
        &format!("{layer}#styles#outerGlow"),
    );
    assert!(query::attr_spec(&h.stage, &path, &param_attr(100)).is_some());
    assert!(query::attr_spec(&h.stage, &path, &param_attr(300)).is_none());
    assert!(query::attr_spec(&h.stage, &path, &opacity).is_none());
    h.undo();
    assert_eq!(query::attr_spec(&h.stage, &path, &opacity), Some(&before));
}

#[test]
fn layer_styles() {
    let (mut h, layer, _) = styled();
    group(&mut h, &layer, &[], &format!("{layer}#styles"));
}

#[test]
fn blending_options() {
    let (mut h, layer, _) = styled();
    let id = format!("{layer}#styles#blendingOptions");
    assert!(!group(&mut h, &layer, &["styles"], &id));
}

#[test]
fn transform() {
    let mut h = H::new();
    let layer = h.layer.clone();
    assert!(!group(&mut h, &layer, &[], &format!("{layer}#transform")));
}

#[test]
fn unknown_or_stale_row() {
    let mut h = H::new();
    let layer = h.layer.clone();
    let mut tl = h.bars();
    h.session().lock().selected_groups = vec![format!("{layer}#future")];
    assert!(!clear(&mut h, &mut tl, &layer));
}

fn mask(h: &mut H) -> PrimPath {
    path(
        &h.run(
            "mask.create",
            json!({"layer": h.layer, "kind": "rect", "position": [10, 10], "size": [20, 20]}),
        )["mask"],
    )
}

#[test]
fn masks_group() {
    let mut h = H::new();
    let layer = h.layer.clone();
    mask(&mut h);
    group(&mut h, &layer, &[], &format!("{layer}#masks"));
}

#[test]
fn single_mask() {
    let mut h = H::new();
    let layer = h.layer.clone();
    let m = mask(&mut h);
    let other = mask(&mut h);
    group(&mut h, &layer, &["masks"], &format!("{layer}#{m}"));
    assert!(!h.stage.has_prim(&m) && h.stage.has_prim(&other));
}

#[test]
fn effects_group() {
    let mut h = H::new();
    let layer = h.layer.clone();
    let effect = layers::slider(&mut h);
    group(&mut h, &layer, &[], &format!("{layer}#effects"));
    assert!(!h.stage.has_prim(&effect));
}

#[test]
fn single_effect() {
    let mut h = H::new();
    let layer = h.layer.clone();
    let effect = layers::slider(&mut h);
    group(&mut h, &layer, &["effects"], &format!("{layer}#{effect}"));
    assert!(!h.stage.has_prim(&effect));
}

#[test]
fn contents_group_item() {
    let mut h = H::new();
    let item = h.run(
        "shape.add",
        json!({"comp": h.comp, "kind": "rect", "position": [0, 0], "size": [100, 50]}),
    );
    let (layer, shape) = (path(&item["layer"]), path(&item["group"]));
    group(&mut h, &layer, &["contents"], &format!("{layer}#{shape}"));
    assert!(!h.stage.has_prim(&shape));
}

fn text() -> (H, PrimPath, PrimPath) {
    let mut h = H::new();
    let layer = path(
        &h.run(
            "text.create",
            json!({"comp": h.comp, "text": "Hi", "position": [10, 50]}),
        )["path"],
    );
    h.run(
        "text.animate",
        json!({"layers": [layer], "property": "opacity"}),
    );
    let animator = bae_motion::text_animators::animators_of(&h.stage, &layer).remove(0);
    (h, layer, animator)
}

#[test]
fn text_animator() {
    let (mut h, layer, animator) = text();
    group(&mut h, &layer, &["text"], &format!("{animator}#animator"));
    assert!(!h.stage.has_prim(&animator));
}

#[test]
fn text_selector() {
    let (mut h, layer, animator) = text();
    let sel = bae_motion::text_animators::selectors_of(&h.stage, &animator).remove(0);
    let mut tl = TimelinePanel::default();
    tl.expanded.extend([
        layer.to_string(),
        format!("{layer}#text"),
        format!("{animator}#animator"),
    ]);
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let id = format!("{sel}#selector");
    let name = tl.last_groups.iter().find(|r| r.0 == id).unwrap().2;
    h.click(&mut tl, name, Modifiers::NONE);
    clear(&mut h, &mut tl, &layer);
    assert!(!h.stage.has_prim(&sel) && h.stage.has_prim(&animator));
}

#[test]
fn time_remap_without_selected_keys() {
    let mut h = H::new();
    let inner = h.run("comp.create", json!({"width": 64, "height": 36, "fps": 30}));
    let layer = path(
        &h.run(
            "layer.create",
            json!({"comp": h.comp, "kind": "pre_comp", "source": inner["path"]}),
        )["path"],
    );
    let mut tl = TimelinePanel::default();
    h.session().lock().selected_layers = vec![layer.clone()];
    h.apply(&h.action(&mut tl, Invocation::new(ids::TIME_REMAP)));
    h.session().lock().selected_props = vec![(layer.clone(), "time_remap".into())];
    clear(&mut h, &mut tl, &layer);
}

#[test]
fn property_without_keys() {
    let mut h = H::new();
    let layer = h.layer.clone();
    let mut tl = h.bars();
    h.session().lock().selected_props = vec![(layer.clone(), POS.into())];
    assert!(!clear(&mut h, &mut tl, &layer));
}

#[test]
fn expression_label() {
    let mut h = H::new();
    let layer = h.layer.clone();
    let mut tl = h.bars();
    h.session().lock().selected_props = vec![(layer.clone(), POS.into())];
    h.apply(&h.action(&mut tl, Invocation::new(ids::ADD_EXPRESSION)));
    h.session().lock().selected_props.clear();
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let eq = tl.last_expr.iter().find(|e| e.1 == POS).unwrap().2;
    h.click(&mut tl, eq - vec2(50., 0.), Modifiers::NONE);
    clear(&mut h, &mut tl, &layer);
}

#[test]
fn layer_marker() {
    let mut h = H::new();
    let layer = h.layer.clone();
    let info = query::comp_info(&h.stage, &h.comp).unwrap();
    h.session().lock().set_time(&info, Time::ONE_SECOND);
    let mut tl = h.bars();
    h.apply(&h.action(&mut tl, Invocation::new(ids::ADD_MARKER)));
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let marker = markers(&h, &layer).remove(0).0;
    let pos = marker_pos(&tl, &marker);
    h.click(&mut tl, pos, Modifiers::NONE);
    clear(&mut h, &mut tl, &layer);
}
