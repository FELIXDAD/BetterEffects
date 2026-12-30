
#[test]
fn es5_panel_public() {
    let mut fx = Fx::new();
    let mut run = |source: &str| fx.script(source, json!({"session":"public"}));
    let probe = std::fs::read_to_string("package/probe.jsx").unwrap();
    println!("initial {:?}", run(&probe).result);
    for part in ["es5-shim.js", "es5-sham.js"] {
        let source = std::fs::read_to_string(format!("package/{part}")).unwrap();
        let init = run(&source);
        assert_eq!(init.error, None, "{part}, {:?}", init.error_at);
        println!("after {part} {:?}", run(&probe).result);
    }
    let watch = run(r#"
        var installed = Object.defineProperty, calls = [];
        Object.defineProperty = function (o, k, d) {
            calls.push([k, "get" in d, "set" in d, "value" in d].join(","));
            return installed(o, k, d);
        };
        "ready"
    "#);
    assert_eq!(watch.error, None);
    let source = std::fs::read_to_string("package/panel.jsx").unwrap();
    let init = run(&source);
    assert_eq!(init.error, None, "panel {:?} calls {:?}", init.error_at, run("calls.join('|')").result);
    let click = run("button.notify('onClick'); [button.size.width, app.project.item(1).layer(1).position.value[1]]");
    let calls = run("calls.join('|')").result;
    println!("panel calls {calls}");
    assert_eq!(click.error, None, "click {:?}, calls {calls}", click.error_at);
    assert_eq!(norm(click.result), norm(json!([90,34])));
    assert_eq!(calls, "");
    let direct = run("Object.defineProperty({},'x',{get:function(){return 1;}})");
    assert!(direct.error.as_deref().is_some_and(|s|s.contains("getters & setters can not be defined on this javascript engine")), "{:?}", direct.error);
}
