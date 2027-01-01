//! The registry accepts the same object and positional forms as the public params.
use bae_model::{Command, commands::*};
use serde_json::{Value, json};

fn compare<C: Command>(input: Value) {
    let expected = serde_json::from_value::<C::Params>(input.clone());
    let actual = C::read_params(input.clone());
    assert_eq!(
        expected.err().map(|e| e.to_string()),
        actual.err().map(|e| e.to_string()),
        "{}: {input}",
        C::ID
    );
}

#[test]
fn command_parameters_keep_serde_errors_and_positional_defaults() {
    for input in [
        json!(false),
        json!({}),
        json!([]),
        json!(["/a"]),
        json!(["/a", "opacity"]),
        json!(["/a", "opacity", null]),
        json!(["/a", "opacity", "x", false, 1]),
        json!({"attr": "opacity", "path": 2, "enabled": []}),
        json!({"path": "/a", "attr": "opacity", "unknown": [1]}),
    ] {
        compare::<SetExpression>(input);
    }
    for input in [
        json!([]),
        json!({}),
        json!(["/a", "/b"]),
        json!({"path": "/a", "other": 1}),
    ] {
        compare::<DeletePrim>(input);
    }
    let params = SetExpression::read_params(json!({"path":"/a","attr":"opacity"})).unwrap();
    assert!(params.enabled);
    assert_eq!(params.source, None);
    let params = SetExpression::read_params(json!(["/a", "opacity", "x", false])).unwrap();
    assert!(!params.enabled);
    assert_eq!(params.source.as_deref(), Some("x"));
    let params = CreatePrim::read_params(json!(["/a", "Layer"])).unwrap();
    assert_eq!(params.index, None);
}
