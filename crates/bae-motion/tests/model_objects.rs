//! Model object overrides are ordinary, undoable opinions.
use bae_model::{AuthorId, CommandRegistry, PrimPath, Stage, Value, asset::ObjectKey};
use serde_json::json;

#[test]
fn model_object_batch_undo_reconnect_and_keys() {
    let mut r = CommandRegistry::with_builtins();
    bae_motion::register_commands(&mut r);
    let mut s = Stage::new();
    let a = AuthorId::new("user:test").unwrap();
    let layer = PrimPath::new("/model").unwrap();
    r.execute(
        &mut s,
        &a,
        "prim.create",
        json!({"path":layer,"prim_type":"Layer"}),
    )
    .unwrap();
    let key = |name: &str| ObjectKey {
        path: format!("/Root/{name}"),
        name: name.into(),
        geometry: "3".into(),
    };
    let edit = |name: &str| json!({"source":key(name),"values":[["transform:position",Value::Vec3([1.,2.,3.])]]});
    let batch = json!({"layer":layer,"auto_key":true,"edits":[edit("A"),edit("B")]});
    r.execute(&mut s, &a, "model.edit_objects", batch).unwrap();
    let children = s.children(&layer);
    assert_eq!(children.len(), 2);
    s.undo(&a).unwrap();
    assert!(s.children(&layer).is_empty());
    s.redo(&a).unwrap();
    let node = &children[0];
    let remap = json!({"layer":layer,"edits":[{"node":node,"source":key("C"),"values":[]}]});
    r.execute(&mut s, &a, "model.edit_objects", remap).unwrap();
    assert_eq!(ObjectKey::read(&s.prim(node).unwrap()), Some(key("C")));
    assert_eq!(s.children(&layer), children);
    assert!(s.prim(node).unwrap().attr("transform:position").is_some());
    s.undo(&a).unwrap();
    assert_eq!(ObjectKey::read(&s.prim(node).unwrap()), Some(key("A")));
}
