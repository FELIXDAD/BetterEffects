from pathlib import Path
p=Path('crates/bae-host/src/aep.rs')
s=p.read_text()
a=s.index('    fn every_value_of_every_effect_comes_back_from_an_ae_project()')
b=s.index('        fn effect(t:',a)
body=s[a:b].replace('every_value_of_every_effect_comes_back_from_an_ae_project','grain_amount_keeps_the_fraction').replace('ParamKind, ','')
body+='''        use bae_model::{AuthorId, CommandRegistry};
        let defs=|m:&str| bae_effects::get(m).map(|b|b.registered_def());
        let def=defs("VISINF Grain Removal").unwrap();
        let set=vec![(param_attr(63),Value::Float(0.5))];
'''
body+=s[s.index('            let text = |s: &str|',b):s.index('            // What the user is told of',b)]
body+='''        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("clean.aep");
        let bytes = aep::encode(&doc, &defs).unwrap();
        std::fs::write(&file,bytes).unwrap();
        let (opened,(source,_))=load_ae(&file,&defs).unwrap();
        let mut project=opened.project;
        let path=project.stage.prims_of(&PrimType::EFFECT)[0].clone();
        assert_eq!(project.stage.prim(&path).unwrap().value("param:0063"),Some(&Value::Float(0.5)));
        let commands=CommandRegistry::with_builtins();
        commands.execute(&mut project.stage,&AuthorId::system(),"attr.set",serde_json::json!({"path":path,"attr":"param:0063","value":Value::Float(0.375)})).unwrap();
        assert_eq!(project.stage.prim(&path).unwrap().value("param:0063"),Some(&Value::Float(0.375)));
        let (_,notes)=write_aep_with(Saving::of(&project,None),Some(&source),false,&file,defs,&|_|{}).unwrap();
        println!("registered: {notes:?}");
        assert!(notes.iter().all(|n|!n.contains("not in the AE file")));
        let bytes = std::fs::read(&file).unwrap();
        let name=b"VISINF Grain Removal-0063";
        let i=bytes.windows(name.len()).position(|v|v==name).unwrap();
        assert_eq!(&bytes[i+40..i+44],b"pard");
        assert_eq!(bytes[i+63],2);
        assert_eq!(&bytes[i+48+124..i+48+132],&[0,0,0,0,0,1,0,0]);
        assert_eq!(&bytes[i+48+144..i+48+146],&[0,3]);
        let (opened,_)=load_ae(&file,&defs).unwrap();
        let path=opened.project.stage.prims_of(&PrimType::EFFECT)[0].clone();
        assert_eq!(opened.project.stage.prim(&path).unwrap().value("param:0063"),Some(&Value::Float(0.375)));
        println!("stored FIX_SLIDER 2 0..1 precision 3, 0.5 -> 0.375");
        let copy = dir.path().join("no-registry.aep");
        let notes=save_ae(&project,&mut Some(source),&copy).unwrap();
        println!("empty registry: {notes:?}");
    }

    #[test]
'''
p.write_text(s[:a]+body+s[a:])
p=Path('crates/bae-effects/tests/noise_grain.rs')
p.write_text(p.read_text()+"""
#[test]
fn amount_time() {
    let gpu = context().unwrap();
    let rect = IRect::from_size(640,360);
    let image = test_image(rect).upload(&gpu,F16);
    let fx = builtin("VISINF Grain Removal");
    for amount in [0.,1.] {
        let inst=instance(&fx.info.match_name, vec![(15,Value::Int(4)),(63,Value::Float(amount))]);
        let p=EffectParams {scale:1.,float:true,..EffectParams::new(&inst)};
        for i in 0..15 {
            let t=std::time::Instant::now();
            let mut target=Standalone::new(gpu.clone(), F16);
            let out=fx.render(&mut target,&p,&image,rect).unwrap();
            target.finish().unwrap();
            let time=t.elapsed().as_nanos();
            std::hint::black_box(out);
            if i>=3 {println!("TIME {amount} {time}");}
        }
    }
}
""")
