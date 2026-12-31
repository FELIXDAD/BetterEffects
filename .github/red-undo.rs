/// A menu script can undo an earlier edit even when it does nothing else.
/// MCP scripts keep the existing author check and do not use this menu path.
#[test]
fn a_standalone_user_script_undoes_the_previous_step() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = desktop(dir.path());
    let opacity = |h: &mut Ui| {
        let report = h
            .state_mut()
            .run_script(
                json!({
                    "source": "app.project.activeItem.layer(1).property('Opacity').value"
                }),
                false,
            )
            .1;
        assert_eq!(report["error"], serde_json::Value::Null, "{report}");
        report["result"].as_f64().unwrap()
    };
    run(
        &mut h,
        r#"var c = app.project.items.addComp("Only", 200, 200, 1, 4, 25);
        c.layers.addSolid([1, 0, 0], "Card", 50, 50, 1);
        c.openInViewer(); 1"#,
    );
    run(
        &mut h,
        "app.project.activeItem.layer(1).property('Opacity').setValue(40);",
    );
    assert_eq!(opacity(&mut h), 40.0);
    run(&mut h, "app.executeCommand(16);");
    assert_eq!(opacity(&mut h), 100.0);
    run(&mut h, "app.executeCommand(2035);");
    assert_eq!(opacity(&mut h), 40.0);
}
