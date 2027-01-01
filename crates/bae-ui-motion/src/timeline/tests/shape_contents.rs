use super::*;
use crate::session::Reveal;

fn find_shape_layer(stage: &Stage) -> PrimPath {
    let mut stack = vec![PrimPath::root()];
    while let Some(parent) = stack.pop() {
        for child in stage.children(&parent) {
            if let Some(view) = stage.prim(&child)
                && view.is_a(&bae_model::PrimType::LAYER)
                && query::layer_kind(stage, &child).as_deref() == Some("shape")
            {
                return child;
            }
            stack.push(child);
        }
    }
    panic!("no shape layer in imported AEP");
}

fn child_named(stage: &Stage, parent: &PrimPath, name: &str) -> PrimPath {
    let path = parent.child(name).unwrap();
    assert!(stage.has_prim(&path), "missing {path}");
    path
}

fn collect_props(nodes: &[crate::props::Node], out: &mut Vec<(PrimPath, String)>) {
    for n in nodes {
        match n {
            crate::props::Node::Group { children, .. } => collect_props(children, out),
            crate::props::Node::Prop { path, attr, .. } => out.push((path.clone(), attr.clone())),
        }
    }
}

fn collect_groups(nodes: &[crate::props::Node], out: &mut Vec<String>) {
    for n in nodes {
        if let crate::props::Node::Group {
            id,
            label,
            children,
        } = n
        {
            out.push(format!("{label}|{id}"));
            collect_groups(children, out);
        }
    }
}

/// A shape group's items live under a `contents` container that an .aep
/// leaves untyped (`prim_type: None`). The timeline must list the group's
/// fill, stroke, path and their keyframes, and U must reveal the animated ones.
#[test]
fn aep_imported_shape_group_lists_fill_stroke_and_keyframes() {
    let mut h = H::new();
    let shape = h.run(
        "shape.add",
        json!({"comp": h.comp, "kind": "rect", "position": [0, 0], "size": [100, 50]}),
    );
    let group = path(&shape["group"]);
    let fill = path(
        &h.run(
            "shape.add_item",
            json!({"targets": [group], "item": "fill"}),
        )["items"][0],
    );
    let stroke = path(
        &h.run(
            "shape.add_item",
            json!({"targets": [group], "item": "stroke"}),
        )["items"][0],
    );
    h.run(
        "attr.set_animated",
        json!({"path": fill, "attr": "color", "animated": true, "time": 0}),
    );
    h.run(
        "attr.set_at",
        json!({"path": fill, "attr": "color", "time": 450000, "value": {"type": "color", "value": [1, 0, 0, 1]}}),
    );
    h.run(
        "attr.set_animated",
        json!({"path": stroke, "attr": "width", "animated": true, "time": 0}),
    );
    h.run(
        "attr.set_at",
        json!({"path": stroke, "attr": "width", "time": 450000, "value": float(12.0)}),
    );

    let exported = bae_interop_ae::export::export(&h.stage, &Default::default());
    let bytes = bae_interop_ae::aep::encode(&exported, &|_: &str| None).expect("encode aep");
    let dir = tempfile::tempdir().unwrap();
    let aep_path = dir.path().join("shapes.aep");
    std::fs::write(&aep_path, &bytes).unwrap();
    let mut stage = Stage::new();
    bae_interop_ae::open_project_into(&aep_path, &mut stage, &|_| None).expect("open aep");

    let layer = find_shape_layer(&stage);
    let group = stage
        .children(&child_named(&stage, &layer, "contents"))
        .into_iter()
        .find(|p| {
            stage
                .prim(p)
                .is_some_and(|v| v.is_a(&bae_model::PrimType::SHAPE_GROUP))
        })
        .expect("imported shape group");
    let inner = child_named(&stage, &group, "contents");
    assert!(stage.prim(&inner).and_then(|v| v.prim_type()).is_none());

    let tree = crate::props::layer_tree(&stage, &layer);
    let mut flat = Vec::new();
    collect_props(&tree, &mut flat);
    assert!(
        flat.iter().any(|(_, a)| a == "size"),
        "rect size listed: {flat:?}"
    );
    assert!(
        flat.iter().any(|(_, a)| a == "width"),
        "stroke width listed: {flat:?}"
    );

    // U (properties with keyframes) reveals the animated fill color and stroke width.
    let listed = crate::reveal::items(&stage, &layer, &Reveal::Keyframed);
    assert!(
        listed.iter().any(|(p, a)| a == "color"
            && stage
                .prim(p)
                .is_some_and(|v| v.is_a(&bae_model::PrimType::FILL))),
        "U lists the fill's animated color inside the group: {listed:?}"
    );
    assert!(
        listed.iter().any(|(p, a)| a == "width"
            && stage
                .prim(p)
                .is_some_and(|v| v.is_a(&bae_model::PrimType::STROKE))),
        "U lists the stroke's animated width inside the group: {listed:?}"
    );
    assert!(
        !listed.iter().any(|(_, a)| a == "size"),
        "U does not list unanimated Size: {listed:?}"
    );
}

/// Group items directly inside an untyped container (no `prim_type` on the
/// folder) are listed in place, without a row of their own.
#[test]
fn shape_items_in_untyped_folders_are_listed() {
    use bae_model::PrimTree;
    let mut h = H::new();
    let shape = h.run(
        "shape.add",
        json!({"comp": h.comp, "kind": "rect", "position": [0, 0], "size": [100, 50]}),
    );
    let layer = path(&shape["layer"]);
    let group = path(&shape["group"]);
    let item: PrimTree = serde_json::from_value(serde_json::json!({
        "name": "Paint",
        "prim_type": "Fill",
        "attrs": {"name": {"value": {"type": "string", "value": "Paint"}}},
    }))
    .unwrap();
    let container: PrimTree = serde_json::from_value(serde_json::json!({
        "name": "untyped_items",
        "children": [item],
    }))
    .unwrap();
    assert!(container.spec.prim_type.is_none());
    let target_path = PrimPath::new(&format!("{group}/untyped_items")).unwrap();
    let author = h.author.clone();
    h.stage
        .transact::<_, bae_model::ModelError>(&author, "test", |tx| {
            tx.apply(bae_model::Op::RestorePrim {
                path: target_path,
                tree: container,
                index: None,
            })
        })
        .unwrap();
    let tree = crate::props::layer_tree(&h.stage, &layer);
    let mut flat = Vec::new();
    collect_props(&tree, &mut flat);
    assert!(flat.iter().any(|(p, a)| a == "color" && p.parent() == Some(group.child("untyped_items").unwrap())), "fill color listed: {flat:?}");
    let mut groups = Vec::new();
    collect_groups(&tree, &mut groups);
    assert!(
        !groups.iter().any(|g| g.starts_with("untyped_items|")),
        "no container row in groups: {groups:?}"
    );
}

/// AE 26 saved this fixture (build_t8.jsx). Unlike a BAE round trip it
/// contains a nested animated star and an animated free path in another group.
#[test]
fn ae_saved_shape_groups_respond_to_u_and_uu() {
    use crate::timeline::RowKind;
    use bae_model::PrimType;
    use std::io::Read;

    let fixture = include_bytes!("../../../../bae-interop-ae/tests/aep/t8.aep.gz");
    let mut bytes = Vec::new();
    flate2::read::GzDecoder::new(&fixture[..])
        .read_to_end(&mut bytes)
        .unwrap();
    let doc = bae_interop_ae::aep::read_aep(&bytes, "t8.aep").unwrap();
    let mut h = H::new();
    h.stage = Stage::new();
    bae_interop_ae::open_document_into(&doc, std::path::Path::new("t8.aep"), &mut h.stage, &|_| {
        None
    })
    .unwrap();
    h.layer = find_shape_layer(&h.stage);
    h.comp = query::owning_comp(&h.stage, &h.layer).unwrap();
    let layer = h.layer.clone();
    for keys in ["U", "UU"] {
        let session = h.session();
        {
            let mut s = session.lock();
            s.open_comp(&h.comp);
            s.selected_layers = vec![layer.clone()];
            s.reveal.clear();
            s.twirled = Default::default();
        }
        let mut tl = TimelinePanel::default();
        super::reveal_keys::press_keys(&mut h, &mut tl, std::slice::from_ref(&layer), keys);
        let layers = tl.layer_list(&h.stage, &h.comp);
        let rows = tl.rows(&h.stage, &layers, &session.lock());
        let shown = |ty: PrimType, name: &str| {
            rows.iter().any(|row| {
                matches!(&row.kind, RowKind::Prop {path, attr, ..}
                if attr == name && h.stage.prim(path).is_some_and(|p| p.is_a(&ty)))
            })
        };
        assert!(shown(PrimType::PATH, "path"), "{keys}: free path");
        assert!(shown(PrimType::STAR, "rotation"), "{keys}: nested star");
        // The box's fill and stroke differ from their defaults but have no keys.
        assert_eq!(shown(PrimType::FILL, "color"), keys == "UU");
        assert_eq!(shown(PrimType::STROKE, "width"), keys == "UU");
    }
}
