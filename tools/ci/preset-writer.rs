#[test]
fn s1_save_marked_names() {
    use bae_motion::preset_save::{Selected, What, to_write};
    let mut fx = Fx::new();
    let solid = fx.solid();
    let effect = p(fx.run(
        "effect.apply",
        json!({"layers": [solid], "match_name": "ADBE Slider Control"}),
    )["effects"][0]
        .as_str()
        .unwrap());
    let name = "\tBAE Fade";
    fx.run(
        "attr.set",
        json!({"path":effect,"attr":"name","value":{"type":"string","value":name}}),
    );
    fx.run(
        "attr.set_expression",
        json!({"path":solid,"attr":"transform:opacity","source":"effect(\"\tBAE Fade\")(1)"}),
    );
    let selected = [
        Selected {
            what: What::Item(effect),
            name: name.into(),
        },
        Selected {
            what: What::Property {
                path: solid.clone(),
                attr: "transform:opacity".into(),
                keys: Vec::new(),
            },
            name: "Opacity".into(),
        },
    ];
    let saved = to_write(&fx.stage, &solid, &selected).unwrap();
    let defs = |m: &str| definitions().into_iter().find(|d| d.match_name == m);
    let place = (saved.comp.as_str(), saved.layer.as_str());
    let data = bae_interop_ae::aep::write_ffx(&saved.doc, place, &saved.parts, &defs).unwrap();
    let out = std::path::PathBuf::from(std::env::var_os("S1_RESULT").unwrap());
    std::fs::write(out.join("marked.ffx"), &data).unwrap();
    assert!(
        data.windows(name.len())
            .filter(|x| *x == name.as_bytes())
            .count()
            >= 2
    );
    let check = bae_interop_ae::aep::read_ffx(&data).unwrap();
    assert_eq!(check.effects[0].name, "BAE Fade");
    assert_eq!(
        check.properties[0].spec.expression.as_ref().unwrap().source,
        "effect(\"BAE Fade\")(1)"
    );
}
