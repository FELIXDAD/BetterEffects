#[test]
fn numbers_inventory() {
    let v: Vec<_> = bae_effects::builtins().iter().map(|b| serde_json::json!({"def": b.registered_def(),"zh":b.info.param_names_zh})).collect();
    std::fs::write("catalog.json", serde_json::to_vec(&v).unwrap()).unwrap();
}
