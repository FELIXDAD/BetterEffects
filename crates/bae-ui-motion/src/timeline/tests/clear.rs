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
    let (mut h, layer, path) = styled();
    group(&mut h, &layer, &[], &format!("{layer}#styles"));
    assert!(!h.stage.has_prim(&path));
    h.undo();
    assert!(h.stage.has_prim(&path));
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
    let pair = [mask(&mut h), mask(&mut h)];
    group(&mut h, &layer, &[], &format!("{layer}#masks"));
    assert!(pair.iter().all(|m| !h.stage.has_prim(m)));
    h.undo();
    assert!(pair.iter().all(|m| h.stage.has_prim(m)));
}

#[test]
fn a_mask_and_its_group_are_cleared_once() {
    let mut h = H::new();
    let layer = h.layer.clone();
    let item = mask(&mut h);
    let mut tl = h.bars();
    h.session().lock().selected_groups = vec![format!("{layer}#masks"), format!("{layer}#{item}")];
    let r = h.action(&mut tl, Invocation::new(ids::DELETE));
    assert_eq!(r.invocations[0].params["prims"], json!([item]));
    h.apply(&r);
    assert!(h.stage.has_prim(&layer) && !h.stage.has_prim(&item));
    h.undo();
    assert!(h.stage.has_prim(&item));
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

#[test]
fn all_shape_contents() {
    let mut h = H::new();
    let item = h.run(
        "shape.add",
        json!({"comp": h.comp, "kind": "rect",
        "position": [0, 0], "size": [100, 50]}),
    );
    let (layer, shape) = (path(&item["layer"]), path(&item["group"]));
    group(&mut h, &layer, &[], &format!("{layer}#contents"));
    assert!(!h.stage.has_prim(&shape));
    h.undo();
    assert!(h.stage.has_prim(&shape));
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

fn remap() -> (H, TimelinePanel, PrimPath) {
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
    (h, tl, layer)
}

#[test]
fn clearing_time_remap_and_another_key_undoes_in_one_step() {
    let (mut h, mut tl, layer) = remap();
    h.layer = layer.clone();
    h.keys(ROT, &[(0., float(0.)), (1., float(90.))]);
    let mut keys = vec![h.key(ROT, 0.)];
    keys.extend(
        h.spec("time_remap")
            .keyframes
            .keys()
            .map(|t| KeyRef::new(layer.clone(), "time_remap", *t)),
    );
    h.session().lock().selected_keys = keys;
    clear(&mut h, &mut tl, &layer);
    assert!(!query::is_remapped(&h.stage, &layer));
    assert_eq!(h.spec(ROT).keyframes.len(), 1);
    h.undo();
    assert!(query::is_remapped(&h.stage, &layer));
    assert_eq!(h.spec("time_remap").keyframes.len(), 2);
    assert_eq!(h.spec(ROT).keyframes.len(), 2);
}

#[test]
fn time_remap_without_selected_keys() {
    let (mut h, mut tl, layer) = remap();
    h.session().lock().selected_props = vec![(layer.clone(), "time_remap".into())];
    clear(&mut h, &mut tl, &layer);
    assert!(!query::is_remapped(&h.stage, &layer));
    h.undo();
    let spec = query::attr_spec(&h.stage, &layer, "time_remap").unwrap();
    let keys: Vec<_> = spec
        .keyframes
        .keys()
        .map(|t| KeyRef::new(layer.clone(), "time_remap", *t))
        .collect();
    assert_eq!(keys.len(), 2);
    h.session().lock().selected_keys = vec![keys[0].clone()];
    clear(&mut h, &mut tl, &layer);
    assert!(query::is_remapped(&h.stage, &layer));
    h.undo();
    h.session().lock().selected_props = vec![(layer.clone(), "time_remap".into())];
    h.session().lock().selected_keys = keys;
    clear(&mut h, &mut tl, &layer);
    assert!(!query::is_remapped(&h.stage, &layer));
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
    let other = path(&h.run("layer.create", json!({"comp": h.comp, "kind": "solid"}))["path"]);
    let selected = vec![layer.clone(), other];
    h.session().lock().selected_layers = selected.clone();
    h.frame(&mut tl, Vec::new(), Modifiers::NONE);
    let marker = markers(&h, &layer).remove(0).0;
    let pos = marker_pos(&tl, &marker);
    h.click(&mut tl, pos, Modifiers::NONE);
    assert_eq!(h.session().lock().selected_layers, selected);
    clear(&mut h, &mut tl, &layer);
    assert_eq!(h.session().lock().selected_layers, selected);
}

#[test]
fn psd_style_is_removed_from_one_instance_and_undo_restores_inheritance() {
    use bae_interop_psd::{format::PsdFile, import::describe};
    use bae_model::psd::{LayerImage, LayerKey};
    let mut h = H::new();
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../bae-interop-psd/tests/fixtures/art.psd");
    let parsed = PsdFile::from_bytes(&std::fs::read(&file).unwrap()).unwrap();
    let mut doc = describe(&parsed).unwrap();
    let key = LayerKey::Id(2);
    let base = doc
        .layers
        .iter_mut()
        .filter_map(|l| l.children.as_mut())
        .flatten()
        .find(|l| l.key == key)
        .unwrap();
    base.styles.insert(300, Value::Bool(true));
    let selection = LayerImage {
        key,
        canvas: true,
        mask: Default::default(),
    };
    let item = h.run(
        "item.import_photoshop",
        json!({
            "file": file, "document": doc, "kind": "footage", "selection": selection,
            "editable": false, "ignore_styles": false, "fps": 30.0
        }),
    );
    let params = json!({"comp": h.comp, "kind": "footage", "source": item});
    let layer = path(&h.run("layer.create", params.clone())["path"]);
    let other = path(&h.run("layer.create", params)["path"]);
    let source = layer_styles::source_styles(&h.stage, &layer).unwrap();
    let local = layer.child(layer_styles::PRIM).unwrap();
    assert!(!h.stage.has_prim(&local));
    group(
        &mut h,
        &layer,
        &["styles"],
        &format!("{layer}#styles#outerGlow"),
    );
    assert_eq!(
        layer_styles::effective_styles(&h.stage, &layer).as_ref(),
        Some(&local)
    );
    assert!(query::attr_spec(&h.stage, &local, &param_attr(300)).is_none());
    assert!(query::attr_spec(&h.stage, &local, &param_attr(106)).is_some());
    assert_eq!(
        layer_styles::effective_styles(&h.stage, &other).as_ref(),
        Some(&source)
    );
    assert!(query::attr_spec(&h.stage, &source, &param_attr(300)).is_some());
    h.undo();
    assert!(!h.stage.has_prim(&local));
    assert_eq!(
        layer_styles::effective_styles(&h.stage, &layer),
        Some(source)
    );
}

fn style_action(h: &mut H, tl: &mut TimelinePanel, id: &str) {
    let r = h.action(tl, Invocation::new(id));
    h.apply(&r);
}

fn style_select(h: &H, targets: &[PrimPath], rows: Vec<String>) {
    let session = h.session();
    let mut s = session.lock();
    s.selected_layers = targets.to_vec();
    s.selected_groups = rows;
    s.selected_props.clear();
    s.selected_keys.clear();
    s.sync_effects_from_groups();
}

#[test]
fn style_transfer_whole_group_replaces_all_across_comps_and_survives_reopen() {
    let (mut h, from, p) = styled();
    let mut tl = h.bars();
    let alpha = param_attr(103);
    for (attr, value) in [
        (param_attr(3), Value::Float(61.)),
        (param_attr(300), Value::Bool(false)),
        ("enabled".to_owned(), Value::Bool(false)),
    ] {
        h.run("attr.set", json!({"path":p,"attr":attr,"value":value}));
    }
    h.run(
        "attr.set_animated",
        json!({"path":p,"attr":alpha,"animated":true,"time":0}),
    );
    h.run(
        "attr.set_at",
        json!({"path":p,"attr":alpha,"time":SEC,"value":Value::Float(77.)}),
    );
    h.run(
        "attr.set_expression",
        json!({"path":p,"attr":alpha,"source":"value + 1","enabled":false}),
    );
    style_select(
        &h,
        std::slice::from_ref(&from),
        vec![format!("{from}#styles")],
    );
    style_action(&mut h, &mut tl, ids::COPY);
    assert!(h.session().lock().layer_clipboard.is_empty());
    let other = path(&h.run("comp.create", json!({"width":640,"height":360}))["path"]);
    let targets =
        [0, 1].map(|_| path(&h.run("layer.create", json!({"comp":other,"kind":"solid"}))["path"]));
    h.run(
        "layer.styles",
        json!({"layers":[targets[1]],"operation":"add","style":"frameFX"}),
    );
    h.session().lock().open_comp(&other);
    style_select(&h, &targets, vec![]);
    style_action(&mut h, &mut tl, ids::PASTE);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("styles.bae");
    // A read-only mirror has no persisted document. Save the edited stage itself.
    let mut project = bae_model::Project::from_stage(std::mem::take(&mut h.stage));
    project.save_as(&file).unwrap();
    h.stage = project.stage;
    let saved = bae_model::Project::open(&file).unwrap();
    for target in &targets {
        let q = target.child(layer_styles::PRIM).unwrap();
        for attr in [
            alpha.clone(),
            param_attr(300),
            param_attr(3),
            "enabled".to_owned(),
        ] {
            let source = query::attr_spec(&h.stage, &p, &attr);
            assert_eq!(query::attr_spec(&h.stage, &q, &attr), source);
            assert_eq!(query::attr_spec(&saved.stage, &q, &attr), source);
        }
        assert!(query::attr_spec(&saved.stage, &q, &param_attr(900)).is_none());
    }
    h.undo();
    assert!(layer_styles::effective_styles(&h.stage, &targets[0]).is_none());
    let q = targets[1].child(layer_styles::PRIM).unwrap();
    assert!(query::attr_spec(&h.stage, &q, &param_attr(900)).is_some());
}

#[test]
fn style_transfer_partial_replaces_only_the_named_style() {
    let (mut h, from, p) = styled();
    let mut tl = h.bars();
    let target = path(&h.run("layer.create", json!({"comp":h.comp,"kind":"solid"}))["path"]);
    for style in ["dropShadow", "frameFX"] {
        h.run(
            "layer.styles",
            json!({"layers":[target],"operation":"add","style":style}),
        );
    }
    h.run(
        "attr.set",
        json!({"path":p,"attr":param_attr(103),"value":Value::Float(23.)}),
    );
    style_select(
        &h,
        std::slice::from_ref(&from),
        vec![format!("{from}#styles#dropShadow")],
    );
    style_action(&mut h, &mut tl, ids::CUT);
    assert_eq!(
        query::static_value(&h.stage.prim(&p).unwrap(), &param_attr(100)),
        Some(Value::Bool(false))
    );
    assert!(query::attr_spec(&h.stage, &p, &param_attr(300)).is_some());
    style_select(&h, std::slice::from_ref(&target), vec![]);
    style_action(&mut h, &mut tl, ids::PASTE);
    let q = target.child(layer_styles::PRIM).unwrap();
    let read = |h: &H, id| query::static_value(&h.stage.prim(&q).unwrap(), &param_attr(id));
    assert_eq!(read(&h, 103), Some(Value::Float(23.)));
    assert_eq!(read(&h, 900), Some(Value::Bool(true)));
    assert_eq!(read(&h, 300), None);
    h.undo();
    assert_eq!(read(&h, 103), Some(Value::Float(75.)));
    h.undo();
    assert!(query::attr_spec(&h.stage, &p, &param_attr(100)).is_some());
}

#[test]
fn style_transfer_effect_and_shadow_cut_and_paste_together() {
    let (mut h, from, p) = styled();
    let mut tl = h.bars();
    let fx = layers::slider(&mut h);
    let to = path(&h.run("layer.create", json!({"comp":h.comp,"kind":"solid"}))["path"]);
    style_select(
        &h,
        std::slice::from_ref(&from),
        vec![format!("{from}#{fx}"), format!("{from}#styles#dropShadow")],
    );
    style_action(&mut h, &mut tl, ids::CUT);
    assert!(!h.stage.has_prim(&fx));
    assert_eq!(
        query::static_value(&h.stage.prim(&p).unwrap(), &param_attr(100)),
        Some(Value::Bool(false))
    );
    h.undo();
    assert!(h.stage.has_prim(&fx));
    assert!(query::attr_spec(&h.stage, &p, &param_attr(100)).is_some());
    style_select(&h, std::slice::from_ref(&to), vec![]);
    style_action(&mut h, &mut tl, ids::PASTE);
    assert_eq!(bae_motion::effect::effects_of(&h.stage, &to).len(), 1);
    assert!(layer_styles::effective_styles(&h.stage, &to).is_some());
    h.undo();
    assert!(bae_motion::effect::effects_of(&h.stage, &to).is_empty());
    assert!(layer_styles::effective_styles(&h.stage, &to).is_none());
}

#[test]
fn style_transfer_parameter_and_keys_create_missing_group_only() {
    let (mut h, from, p) = styled();
    let mut tl = h.bars();
    let to = path(&h.run("layer.create", json!({"comp":h.comp,"kind":"solid"}))["path"]);
    let q = to.child(layer_styles::PRIM).unwrap();
    let dist = param_attr(106);
    let alpha = param_attr(103);
    h.run(
        "attr.set",
        json!({"path":p,"attr":dist,"value":Value::Float(19.)}),
    );
    h.run(
        "attr.set_animated",
        json!({"path":p,"attr":alpha,"animated":true,"time":0}),
    );
    h.run(
        "attr.set_at",
        json!({"path":p,"attr":alpha,"time":SEC,"value":Value::Float(77.)}),
    );
    for keys in [false, true] {
        style_select(&h, std::slice::from_ref(&from), vec![]);
        if keys {
            h.session().lock().selected_keys = [Time::ZERO, Time(SEC)]
                .map(|time| KeyRef::new(p.clone(), &alpha, time))
                .into();
        } else {
            h.session().lock().selected_props = vec![(p.clone(), dist.clone())];
        }
        style_action(&mut h, &mut tl, ids::COPY);
        style_select(&h, std::slice::from_ref(&to), vec![]);
        style_action(&mut h, &mut tl, ids::PASTE);
        let value = query::attr_spec(&h.stage, &q, &dist).unwrap().value.clone();
        assert_eq!(value, Some(Value::Float(if keys { 5. } else { 19. })));
        let copied = query::attr_spec(&h.stage, &q, &alpha).unwrap();
        assert_eq!(copied.keyframes.len(), if keys { 2 } else { 0 });
        assert!(query::attr_spec(&h.stage, &q, &param_attr(300)).is_none());
        h.undo();
        assert!(!h.stage.has_prim(&q));
    }
}

#[test]
fn style_transfer_duplicate_copies_layer_and_cut_disables_the_group() {
    let (mut h, from, p) = styled();
    let mut tl = h.bars();
    for suffix in ["styles", "styles#dropShadow"] {
        style_select(
            &h,
            std::slice::from_ref(&from),
            vec![format!("{from}#{suffix}")],
        );
        style_action(&mut h, &mut tl, ids::DUPLICATE);
        let all = query::comp_layers(&h.stage, &h.comp);
        assert_eq!(all.len(), 2);
        assert!(
            all.iter()
                .all(|l| layer_styles::effective_styles(&h.stage, l).is_some())
        );
        h.undo();
    }
    style_select(
        &h,
        std::slice::from_ref(&from),
        vec![format!("{from}#styles")],
    );
    style_action(&mut h, &mut tl, ids::CUT);
    for a in ["enabled".to_owned(), param_attr(100), param_attr(300)] {
        assert_eq!(
            query::static_value(&h.stage.prim(&p).unwrap(), &a),
            Some(Value::Bool(false))
        );
    }
    assert_eq!(
        query::static_value(&h.stage.prim(&p).unwrap(), &param_attr(103)),
        Some(Value::Float(75.))
    );
    h.undo();
    assert_eq!(
        query::static_value(&h.stage.prim(&p).unwrap(), &param_attr(100)),
        Some(Value::Bool(true))
    );
}

#[test]
fn style_transfer_between_apps_uses_only_the_newest_copy() {
    #[derive(Default)]
    struct Board(parking_lot::Mutex<(u64, Vec<u8>)>);
    impl crate::artwork::Source for Board {
        fn sequence(&self) -> Option<u64> {
            Some(self.0.lock().0)
        }
        fn glance(&self) -> (Option<u64>, bool) {
            (self.sequence(), false)
        }
        fn native(&self) -> Option<Vec<u8>> {
            None
        }
        fn pdf(&self) -> Option<Vec<u8>> {
            None
        }
        fn text(&self) -> Option<String> {
            None
        }
        fn has_styles(&self) -> bool {
            !self.0.lock().1.is_empty()
        }
        fn read_styles(&self) -> Option<Vec<u8>> {
            Some(self.0.lock().1.clone())
        }
        fn write_styles(&self, bytes: Vec<u8>) {
            let mut b = self.0.lock();
            b.0 += 1;
            b.1 = bytes;
        }
    }
    let board = std::sync::Arc::new(Board::default());
    let (mut h, from, _) = styled();
    let mut tl = h.bars();
    h.session().lock().artwork.source = Some(board.clone());
    style_select(
        &h,
        std::slice::from_ref(&from),
        vec![format!("{from}#styles#dropShadow")],
    );
    style_action(&mut h, &mut tl, ids::COPY);
    assert!(!board.0.lock().1.is_empty());
    let mut other = H::new();
    let mut there = other.bars();
    other.session().lock().artwork.source = Some(board);
    style_action(&mut other, &mut there, ids::PASTE);
    let path = layer_styles::effective_styles(&other.stage, &other.layer).unwrap();
    assert!(query::attr_spec(&other.stage, &path, &param_attr(100)).is_some());
    assert!(query::attr_spec(&other.stage, &path, &param_attr(300)).is_none());
    other.undo();
    style_select(&other, std::slice::from_ref(&other.layer), vec![]);
    style_action(&mut other, &mut there, ids::COPY);
    style_action(&mut other, &mut there, ids::PASTE);
    assert_eq!(query::comp_layers(&other.stage, &other.comp).len(), 2);
}

#[test]
fn refused_style_cut_does_not_disable_the_previous_copy() {
    let (mut h, from, p) = styled();
    let mut tl = h.bars();
    style_select(
        &h,
        std::slice::from_ref(&from),
        vec![format!("{from}#styles#dropShadow")],
    );
    style_action(&mut h, &mut tl, ids::COPY);
    let other = h.layer("solid");
    style_select(
        &h,
        std::slice::from_ref(&other),
        vec![format!("{other}#styles#dropShadow")],
    );
    style_action(&mut h, &mut tl, ids::CUT);
    assert_eq!(
        query::static_value(&h.stage.prim(&p).unwrap(), &param_attr(100)),
        Some(Value::Bool(true))
    );
    assert!(h.stage.has_prim(&other));
}

#[test]
fn copying_a_style_row_replaces_a_previous_layer_copy_without_adding_a_layer() {
    for suffix in ["styles", "styles#dropShadow"] {
        let (mut h, from, _) = styled();
        let target = h.layer("solid");
        let mut tl = TimelinePanel::default();
        tl.expanded.insert(from.to_string());
        tl.expanded.insert(format!("{from}#styles"));
        style_select(&h, std::slice::from_ref(&from), vec![]);
        style_action(&mut h, &mut tl, ids::COPY);
        assert!(!h.session().lock().layer_clipboard.is_empty());

        h.frame(&mut tl, Vec::new(), Modifiers::NONE);
        let id = format!("{from}#{suffix}");
        let at = tl.last_groups.iter().find(|r| r.0 == id).unwrap().2;
        h.click(&mut tl, at, Modifiers::NONE);
        assert!(h.session().lock().selected_groups.contains(&id));
        style_action(&mut h, &mut tl, ids::COPY);
        style_select(&h, std::slice::from_ref(&target), vec![]);
        let before = query::comp_layers(&h.stage, &h.comp);
        style_action(&mut h, &mut tl, ids::PASTE);
        assert_eq!(query::comp_layers(&h.stage, &h.comp), before, "{suffix}");
        let p = layer_styles::effective_styles(&h.stage, &target).unwrap();
        assert!(query::attr_spec(&h.stage, &p, &param_attr(100)).is_some());
        h.undo();
        assert!(layer_styles::effective_styles(&h.stage, &target).is_none());
    }
}

#[test]
fn tracker_panel_tracks_the_selection_without_following_it() {
    let mut h = H::new();
    let source = path(
        &h.run(
            "layer.create",
            json!({"comp":h.comp, "kind":"solid","name":"Source B"}),
        )["path"],
    );
    let selected = h.layer.clone();
    let session = h.session();
    session.lock().selected_layers = vec![selected.clone()];
    let mut panel = crate::tracker::panel_for_test(&mut h.resources);
    h.painted_text = Some(Vec::new());
    let mut pick = |h: &mut H, title: &str, dx: f32| {
        for _ in 0..3 {
            h.frame(&mut panel, vec![], Modifiers::NONE);
        }
        let text = h.painted_text.as_ref().unwrap();
        let rect = text
            .iter()
            .rev()
            .find(|(t, _)| t == title)
            .unwrap_or_else(|| panic!("{title}: {text:?}"))
            .1;
        let p = if dx == 0. {
            rect.center()
        } else {
            rect.right_center() + vec2(dx, 0.)
        };
        let r = h.click(&mut panel, p, Modifiers::NONE);
        h.apply(&r);
    };
    pick(&mut h, bae_ui::tr("Motion Source:"), 40.);
    let name = query::display_name_of(&h.stage, &source);
    pick(&mut h, &name, 0.);
    assert_eq!(session.lock().layer_panel.as_ref(), Some(&source));
    assert!(session.lock().selected_layers.is_empty());
    session.lock().selected_layers = vec![selected.clone()];
    for _ in 0..2 {
        pick(&mut h, bae_ui::tr("Track Motion"), 0.);
    }
    assert!(bae_motion::tracker::trackers(&h.stage, &source).is_empty());
    assert_eq!(bae_motion::tracker::trackers(&h.stage, &selected).len(), 2);
    session.lock().selected_layers = vec![source.clone()];
    h.frame(&mut panel, vec![], Modifiers::NONE);
    assert_eq!(session.lock().layer_panel.as_ref(), Some(&selected));
}

#[test]
fn tracker_panel_clear_only_the_chosen_tracker_and_undo() {
    let mut h = H::new();
    let layer = h.layer.clone();
    let [first, second] = [1, 2].map(|_| {
        path(&h.run(
            "tracker.create",
            json!({"layer":layer, "center":[110.,90.]}),
        ))
    });
    let mut panel = crate::tracker::panel_for_test(&mut h.resources);
    crate::tracker::show_for_test(&mut h.resources, second.clone());
    let source = query::display_name_of(&h.stage, &layer);
    let name = query::display_name_of(&h.stage, &second);
    let mut check_panel = |h: &mut H, current: &str| {
        h.painted_text = Some(Vec::new());
        h.frame(&mut panel, vec![], Modifiers::NONE);
        let text = h.painted_text.as_ref().unwrap();
        assert!(text.iter().any(|(t, _)| t == &source), "{text:?}");
        assert!(text.iter().any(|(t, _)| t == current), "{text:?}");
    };
    check_panel(&mut h, &name);
    let points = bae_motion::tracker::points(&h.stage, &second);
    assert!(!points.is_empty());
    assert!(group(&mut h, &layer, &["trackers"], second.as_str()));
    assert_eq!(
        bae_motion::tracker::trackers(&h.stage, &layer),
        std::slice::from_ref(&first)
    );
    assert!(!h.stage.has_prim(&points[0]));
    check_panel(&mut h, bae_ui::tr("None"));
    assert!(!clear(&mut h, &mut TimelinePanel::default(), &layer));
    h.undo();
    check_panel(&mut h, &name);
    assert_eq!(h.session().lock().selected_groups, [second.to_string()]);
    assert_eq!(
        bae_motion::tracker::trackers(&h.stage, &layer),
        [first, second.clone()]
    );
    assert_eq!(bae_motion::tracker::points(&h.stage, &second), points);
}

#[test]
fn split_delete_immediately_and_in_succession() {
    for consecutive in [false, true] {
        let mut h = H::new();
        let mut tl = TimelinePanel::default();
        let info = query::comp_info(&h.stage, &h.comp).unwrap();
        let session = h.session();
        for i in 0..50 {
            let at = info.frame_rate.frame_to_time(200 - i);
            {
                let mut s = session.lock();
                s.deselect_all();
                s.selected_layers.push(h.layer.clone());
                s.set_time(&info, at);
                match i % 5 {
                    1 => s.selected_props.push((h.layer.clone(), POS.into())),
                    2 => s.selected_groups.push(format!("{}#transform", h.layer)),
                    3 => s.selected_groups.push(format!("{}#effects", h.layer)),
                    4 => s.selected_props.push((h.layer.clone(), ROT.into())),
                    _ => {}
                }
            }
            let split = h.action(&mut tl, Invocation::new(ids::SPLIT));
            h.apply(&split);
            if !consecutive {
                session.lock().sync(&h.stage);
            }
            let delete = h.action(&mut tl, Invocation::new(ids::DELETE));
            h.apply(&delete);
            assert_eq!(
                query::comp_layers(&h.stage, &h.comp).as_slice(),
                std::slice::from_ref(&h.layer)
            );
            assert_eq!(query::layer_timing(&h.stage, &h.layer).out_point, at);
            if !consecutive {
                h.undo();
                assert_eq!(query::comp_layers(&h.stage, &h.comp).len(), 2);
                h.undo();
            }
        }
    }
}

#[test]
fn split_delete_preserves_both_originals_through_undo() {
    let mut h = H::new();
    let mut tl = TimelinePanel::default();
    let other = h.layer("solid");
    let info = query::comp_info(&h.stage, &h.comp).unwrap();
    let at = info.frame_rate.frame_to_time(24);
    let originals = query::comp_layers(&h.stage, &h.comp);
    let session = h.session();
    {
        let mut s = session.lock();
        s.selected_layers = vec![h.layer.clone(), other];
        s.selected_props.push((h.layer.clone(), POS.into()));
        s.set_time(&info, at);
    }
    let split = h.action(&mut tl, Invocation::new(ids::SPLIT));
    h.apply(&split);
    assert_eq!(query::comp_layers(&h.stage, &h.comp).len(), 4);
    let delete = h.action(&mut tl, Invocation::new(ids::DELETE));
    h.apply(&delete);
    assert_eq!(query::comp_layers(&h.stage, &h.comp), originals);
    for layer in &originals {
        assert_eq!(query::layer_timing(&h.stage, layer).out_point, at);
    }
    h.undo();
    assert_eq!(query::comp_layers(&h.stage, &h.comp).len(), 4);
    h.undo();
    assert_eq!(query::comp_layers(&h.stage, &h.comp), originals);
    for layer in &originals {
        assert!(query::layer_timing(&h.stage, layer).out_point > at);
    }
}

fn click_header(h: &mut H, tl: &mut TimelinePanel, row: &str, mods: Modifiers) {
    h.frame(tl, Vec::new(), Modifiers::NONE);
    let at = tl.last_groups.iter().find(|r| r.0 == row).unwrap().2;
    h.click(tl, at, mods);
}

#[test]
fn group_headers_select_the_visible_range_and_toggle_the_effects_group() {
    let (mut h, layer, _) = text();
    h.layer = layer.clone();
    let effect = layers::slider(&mut h);
    let mut tl = TimelinePanel::default();
    tl.expanded.insert(layer.to_string());
    let rows = ["text", "effects", "transform"].map(|g| format!("{layer}#{g}"));
    click_header(&mut h, &mut tl, &rows[0], Modifiers::NONE);
    click_header(&mut h, &mut tl, &rows[2], Modifiers::SHIFT);
    let session = h.session();
    assert_eq!(session.lock().selected_groups, rows);
    assert_eq!(session.lock().selected_effects, [effect]);
    click_header(&mut h, &mut tl, &rows[1], Modifiers::COMMAND);
    assert_eq!(
        session.lock().selected_groups,
        [rows[0].clone(), rows[2].clone()]
    );
    assert!(session.lock().selected_effects.is_empty());
    click_header(&mut h, &mut tl, &rows[1], Modifiers::COMMAND);
    assert!(session.lock().selected_groups.contains(&rows[1]));
}

#[test]
fn group_headers_shift_across_layers_keeps_both_targets() {
    let (mut h, first, _) = text();
    let last = h.layer.clone();
    let mut tl = TimelinePanel::default();
    tl.expanded.extend([first.to_string(), last.to_string()]);
    let start = format!("{last}#transform");
    let end = format!("{first}#text");
    click_header(&mut h, &mut tl, &start, Modifiers::NONE);
    click_header(&mut h, &mut tl, &end, Modifiers::SHIFT);
    let session = h.session();
    let s = session.lock();
    assert!(s.selected_layers.contains(&first) && s.selected_layers.contains(&last));
    assert!(s.selected_groups.contains(&start) && s.selected_groups.contains(&end));
    assert!(s.selected_groups.contains(&format!("{first}#transform")));
}

#[test]
fn group_headers_replace_text_animation_effects_and_transform_but_keep_the_mask() {
    let (mut h, src, _) = text();
    h.layer = src.clone();
    layers::slider(&mut h);
    h.keys(ROT, &[(1.0, float(30.)), (2.0, float(80.))]);
    let dst = path(
        &h.run(
            "text.create",
            json!({"comp":h.comp, "text":"Other", "position":[321,142]}),
        )["path"],
    );
    h.layer = dst.clone();
    let m = mask(&mut h);
    layers::slider(&mut h);
    layers::slider(&mut h);
    h.keys(ROT, &[(0.0, float(40.)), (5.0, float(50.))]);
    let old = h.spec(ROT);
    let mut tl = TimelinePanel::default();
    style_select(&h, std::slice::from_ref(&src), Vec::new());
    style_action(&mut h, &mut tl, ids::COPY);
    assert!(!h.session().lock().layer_clipboard.is_empty());
    let rows = ["text", "effects", "transform"].map(|g| format!("{src}#{g}"));
    style_select(&h, std::slice::from_ref(&src), rows.into());
    style_action(&mut h, &mut tl, ids::COPY);
    assert!(h.session().lock().layer_clipboard.is_empty());
    style_select(&h, std::slice::from_ref(&dst), vec![]);
    let info = query::comp_info(&h.stage, &h.comp).unwrap();
    h.session().lock().set_time(&info, Time(2 * SEC));
    let before = query::comp_layers(&h.stage, &h.comp);
    style_action(&mut h, &mut tl, ids::PASTE);
    assert_eq!(query::comp_layers(&h.stage, &h.comp), before);
    assert!(h.stage.has_prim(&m));
    assert_eq!(
        h.spec("text:source"),
        *query::attr_spec(&h.stage, &src, "text:source").unwrap()
    );
    assert_eq!(
        bae_motion::text_animators::animators_of(&h.stage, &dst).len(),
        1
    );
    assert_eq!(bae_motion::effect::effects_of(&h.stage, &dst).len(), 1);
    assert_eq!(
        h.spec(ROT).keyframes.keys().copied().collect::<Vec<_>>(),
        [Time(2 * SEC), Time(3 * SEC)]
    );
    h.undo();
    assert_eq!(h.spec(ROT), old);
    assert_eq!(bae_motion::effect::effects_of(&h.stage, &dst).len(), 2);
    assert!(bae_motion::text_animators::animators_of(&h.stage, &dst).is_empty());
}

#[test]
fn group_headers_cut_a_mask_or_contents_without_cutting_the_layer() {
    for group in ["masks", "contents"] {
        let mut h = H::new();
        let create = |h: &mut H| {
            if group == "masks" {
                h.layer = h.layer("solid");
                return (h.layer.clone(), mask(h));
            }
            let item = h.run(
                "shape.add",
                json!({"comp":h.comp,"kind":"rect","position":[0,0],"size":[100,50]}),
            );
            (path(&item["layer"]), path(&item["group"]))
        };
        let (src, item) = create(&mut h);
        let (dst, other) = create(&mut h);
        h.run(
            "attr.set",
            json!({"path":item,"attr":"name","value":Value::String("Source".into())}),
        );
        let mut tl = TimelinePanel::default();
        let before = query::comp_layers(&h.stage, &h.comp);
        style_select(
            &h,
            std::slice::from_ref(&src),
            vec![format!("{src}#{group}")],
        );
        style_action(&mut h, &mut tl, ids::CUT);
        assert!(h.stage.has_prim(&src) && !h.stage.has_prim(&item));
        assert!(h.session().lock().layer_clipboard.is_empty());
        style_select(&h, std::slice::from_ref(&dst), vec![]);
        style_action(&mut h, &mut tl, ids::PASTE);
        assert_eq!(query::comp_layers(&h.stage, &h.comp), before);
        let children = h.stage.children(&dst.child(group).unwrap());
        assert_eq!(children.len(), 1);
        assert_eq!(query::display_name_of(&h.stage, &children[0]), "Source");
        h.undo();
        assert!(h.stage.has_prim(&other));
        h.undo();
        assert!(h.stage.has_prim(&item));
    }
}

#[test]
fn group_headers_cut_only_removable_contents_and_skip_incompatible_targets() {
    let (mut h, src, animator) = text();
    let dst = h.layer.clone();
    h.layer = src.clone();
    let fx = layers::slider(&mut h);
    let mut tl = TimelinePanel::default();
    let rows = ["text", "effects", "transform"].map(|g| format!("{src}#{g}"));
    style_select(&h, std::slice::from_ref(&src), rows.into());
    style_action(&mut h, &mut tl, ids::CUT);
    assert!(h.stage.has_prim(&animator) && !h.stage.has_prim(&fx));
    style_select(&h, std::slice::from_ref(&dst), vec![]);
    style_action(&mut h, &mut tl, ids::PASTE);
    assert!(query::attr_spec(&h.stage, &dst, "text:source").is_none());
    assert_eq!(
        query::attr_spec(&h.stage, &src, POS),
        query::attr_spec(&h.stage, &dst, POS)
    );
    assert_eq!(bae_motion::effect::effects_of(&h.stage, &dst).len(), 1);
    h.undo();
    h.undo();
    assert!(h.stage.has_prim(&fx));
    for name in ["transform", "text"] {
        style_select(
            &h,
            std::slice::from_ref(&src),
            vec![format!("{src}#{name}")],
        );
        style_action(&mut h, &mut tl, ids::CUT);
        assert!(h.stage.has_prim(&src) && h.stage.has_prim(&animator));
        assert!(h.session().lock().layer_clipboard.is_empty());
    }
}

#[test]
fn group_headers_never_clear_an_individual_item_left_out_of_the_clipboard() {
    let (mut h, layer, animator) = text();
    h.layer = layer.clone();
    let fx = layers::slider(&mut h);
    let mut tl = TimelinePanel::default();
    style_select(
        &h,
        std::slice::from_ref(&layer),
        vec![format!("{layer}#text"), format!("{layer}#{fx}")],
    );
    style_action(&mut h, &mut tl, ids::CUT);
    assert!(h.stage.has_prim(&fx) && h.stage.has_prim(&animator));
    assert!(h.session().lock().layer_clipboard.is_empty());
}
