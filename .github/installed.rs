#[test]
fn registered_replacement_from_the_selected_file() {
    let root = tempfile::tempdir().unwrap();
    let selected = std::env::var_os("BAE_TEST_INSTALLED_FILE");
    let (file, effects) = if let Some(path) = selected {
        let path = std::path::PathBuf::from(path);
        assert!(path.is_absolute() && path.extension().is_some_and(|s| s == "plugin"));
        let effects = describe(&path).unwrap();
        (path, effects)
    } else {
        let name = "CC Particle World";
        let path = root.path().join("Particles.plugin");
        bae_aex_host::testing::effect_bundle(&path, name, name, 1);
        let info = EffectInfo {
            // reported-version
            match_name: name.to_owned(),
            name: name.to_owned(),
            category: "Simulation".into(),
            caps: bae_aex_host::caps::EffectCaps::default(),
            params: Vec::new(),
            options_button: None,
            idle: false,
            commands: Vec::new(),
        };
        (path, vec![Ok(info)])
    };
    assert!(effects.iter().all(Result::is_ok));
    let out = bae_aex::catalog::inventory_for_test(&file, effects, root.path().join("test.json"));
    assert_eq!(out.len(), 1);
    if std::env::var_os("BAE_TEST_INSTALLED_FILE").is_none() {
        assert_eq!(out[0].0, "CC Particle World");
        assert!(out[0].1);
    }
    println!(
        "\nSDK018_STAND_IN {}",
        serde_json::to_string(&out[0]).unwrap()
    );
    if DESCRIBED.load(std::sync::atomic::Ordering::Relaxed) {
        drop(root);
        end(0);
    }
}
