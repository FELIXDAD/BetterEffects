
#[test]
fn data_graphics_joins_live_project_and_undoes_in_one_step() {
    let mut h = Harness::new();
    bae_interop_ae::register_commands(&mut h.reg, std::sync::Arc::new(|_| None)).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let dirs = bae_platform::AppDirs::under_root(dir.path());
    std::fs::create_dir_all(&dirs.data).unwrap();
    h.resources.insert(dirs);
    h.run("comp.create", json!({"name":"Existing"}));
    let before = query::comps(&h.stage);
    assert_eq!(before.len(),1);
    let id = PanelId::new("effects");
    let mut requests = PanelRequests::default();
    let mut cx = PanelContext::new(&id, "effects", &h.stage, &h.author, &h.resources,&mut requests);
    let entry = bae_ui::data::Entry {
        id:"data:org.example.data-essential-graphics.studio".into(),
        name:"Title".into(), kind:"essential-graphics".into(), category:"general".into(),
        path:std::env::var_os("EXAMPLE_GRAPHICS").unwrap().into(), payload:std::sync::Arc::new(()),
    };
    crate::data::open_graphics(&mut cx, &entry);
    assert_eq!(requests.invocations.len(),1, "expected one import");
    let inv = &requests.invocations[0];
    assert_eq!(inv.id,"ae.import");
    h.exec(inv);
    let after = query::comps(&h.stage);
    assert!(after.contains(&before[0]));
    assert_eq!(after.len(),2,"{after:?}");
    h.stage.undo(&h.author).unwrap();
    assert_eq!(before,query::comps(&h.stage));
}
