
#[test]
fn parameter_results() {
    use serde_json::json;
    use std::io::Write;
    let reg = commands();
    let mut stage = bae_model::Stage::new();
    let author = bae_model::AuthorId::new("user:size").unwrap();
    let mut f = std::io::BufWriter::new(std::fs::File::create(std::env::var("COMPARISON").unwrap()).unwrap());
    let mut ids: Vec<_> = reg.infos().map(|c| c.id.clone()).collect();
    ids.sort();
    let mut count = 0;
    for id in ids {
        let info = reg.get(&id).unwrap().info();
        let mut inputs = vec![json!(null), json!(false), json!(""), json!(1), json!([]), json!({}), json!([null]),
                              json!({"unknown":3}), json!(["/a","Comp"]),json!({"path":"/a","prim_type":"Comp"})];
        if let Some(fields) = info.params_schema["properties"].as_object() {
            for field in fields.keys() {
                for v in [json!(null), json!(7), json!("foo"), json!([]), json!({})] {
                    inputs.push(json!({(field):v}));
                }
            }
        }
        for value in inputs {
            let got = reg.execute(&mut stage, &author, &id, value.clone());
            let out = got.map(|o| o.output).map_err(|e| e.to_string());
            writeln!(f, "{}", json!([id, value, out])).unwrap();
            count += 1;
        }
    }
    println!("{count} parameter cases");
    assert!(count > 3000);
}
