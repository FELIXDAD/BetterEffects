
#[test]
fn stagger_can_be_loaded_again() {
    let source = DirSource::new(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/examples/stagger"));
    let mut regs = EffectRegistries::default();
    let mut host = PluginHost::new();
    for _ in 0..2 {
        let p = host.load_from(&source, Scope::User, &mut regs).unwrap();
        assert_eq!(p.panels()[0].page, "index.html");
        assert_eq!(p.panels()[0].id, "stagger");
    }
    host.unload("com.example.stagger", &mut regs).unwrap();
}
