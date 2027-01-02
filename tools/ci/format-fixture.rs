#[test]
fn roundtrip_through_a_released_editor() {
    use bae_interop_ae::{aep, export};
    use bae_model::{Project,asset::PictureInterpretation};
    let out = PathBuf::from(std::env::var_os("FIXTURE_DIR").unwrap());
    let tracker = Value::Bytes(vec![1].into());
    let options = Value::Bytes(b"BAE3DR01\x01".to_vec().into());
    let mut r = Run::new();
    let report = import_aep(&mut r, "t38");
    let comp = &report.comps[0];
    let track = r.stage.children(&PrimPath::new(&format!("{comp}/layers/src/motion_trackers")).unwrap())[0].clone();
    let point = PrimPath::new(&format!("{track}/point_1")).unwrap();
    import_aep(&mut r, "settings");
    let movie = r.stage.traverse().into_iter().find(|p|p.name()=="movie_highQualityFieldSeparation").unwrap();
    let checks = [
        (comp, "renderer_match_name", Value::String("BAE Test Scene".into())),
        (comp, "renderer_options", options),
        (&track, "tracker_plugin", Value::String("BAE Test Tracker".into())),
        (&track, "tracker_options", tracker),
        (&point, "enabled", Value::Bool(false)),
    ];
    for (path,attr,value) in &checks {
        r.reg.execute(&mut r.stage, &r.author, "attr.set", serde_json::json!({"path":path,"attr":attr,"value":value})).unwrap();
    }
    let file=out.join("bridge.bae");
    let edited=out.join("edited.bae");
    Project::from_stage(r.stage).save_as(&file).unwrap();
    let status=std::process::Command::new("python3").arg(out.join("edit.py")).arg(&file).arg(&edited).status().unwrap();
    assert!(status.success());
    let st=Project::open(&edited).unwrap().stage;
    assert!(st.traverse().iter().any(|p|st.prim(p).unwrap().value("name").and_then(Value::as_str)==Some("Edit in 018")));
    for (path,key,value) in &checks {
        assert_eq!(st.prim(path).unwrap().value(key), Some(value), "{path} {key}");
        println!("retained {path} {key} {value:?}");
    }
    let picture=PictureInterpretation::from_prim(&st.prim(&movie).unwrap());
    println!("retained movie depth and field order {:?}",(picture.depth,picture.lower_first,picture.high_quality));
    assert_eq!((picture.depth,picture.lower_first,picture.high_quality),(24,Some(true),true));
    struct Defs;
    impl aep::EffectDefs for Defs {
        fn def(&self, key:&str)->Option<EffectDef> {
            ae_defs(&fixture_bytes("t38"))(key).or_else(||ae_defs(&fixture_bytes("settings"))(key))
        }
        fn renderer_name(&self, key:&str)->Option<&str> {
            (key=="BAE Test Scene").then_some("BAE Scene")
        }
    }
    let doc=export::export(&st,&Default::default());
    let result=aep::encode(&doc,&Defs).unwrap();
    std::fs::write(out.join("bridge.aep"), result).unwrap();
}
