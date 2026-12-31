    #[test]
    fn label_panel_session() {
        let (d, _prefs) = desktop(false);
        let defs = Arc::new(bae_app::Registry::<bae_model::EffectDef>::new());
        let mut commands = bae_script::standard_commands(defs.clone());
        let run = bae_script::RunScript::standalone(defs).with_application(Arc::new(d));
        commands.register(run).unwrap();
        let author = bae_model::AuthorId::new("user:test").unwrap();
        let dir = std::path::PathBuf::from(std::env::var_os("RUNNER_TEMP").unwrap()).join("results");
        let msg: Value = serde_json::from_slice(&std::fs::read(dir.join("request.json")).unwrap()).unwrap();
        let params = json!({"session":"test.labels", "source":msg["script"], "waits":true});
        let report = commands.execute(&mut Stage::new(), &author, bae_script::RUN_SCRIPT, params).unwrap().output;
        std::fs::write(dir.join("response.json"), report.to_string()).unwrap();
    }
