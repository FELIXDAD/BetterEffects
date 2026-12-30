//! A reproducible timeline probe, with no external media or third-party project.
use super::*;
use std::time::Instant;

fn make(file: &std::path::Path) {
    let mut h = H::new();
    let comp = path(&h.run("comp.create", json!({"width":1920,"height":1080,"fps":30,"name":"Motion"}))["path"]);
    h.layer = path(&h.run("layer.create", json!({"comp":comp,"kind":"null","name":"Control"}))["path"]);
    let mut spec = bae_model::AttrSpec::default();
    for i in 0..20 {
        let v = Value::Vec3([100. + i as f64 * 50., 200. + i as f64 * 20., 0.]);
        spec.keyframes.insert(Time((10 + 14*i)*SEC/30), bae_model::Keyframe::linear(v));
    }
    h.stage.transact(&h.author,"fixture",|tx| tx.apply(bae_model::Op::SetAttr{
        path:h.layer.clone(),attr:POS.into(),spec:Some(spec)
    })).unwrap();
    let mut doc=bae_interop_ae::export::export(&h.stage,&Default::default());
    let comps=&mut doc.prims.iter_mut().find(|t|t.name=="comps").unwrap().children;
    comps.retain(|t|t.name==comp.name());
    let layers=&mut comps[0].children.iter_mut().find(|t|t.name=="layers").unwrap().children;
    let layer=layers.pop().unwrap();
    for i in 0..1000 {
        let mut next=layer.clone();
        next.name=format!("Control{i}");
        next.spec.attrs.insert("name".into(),bae_model::AttrSpec::with_value(Value::String(next.name.clone())));
        layers.push(next);
    }
    std::fs::write(file,bae_interop_ae::aep::encode(&doc,&|_:&str|None).unwrap()).unwrap();
}

#[test]
#[ignore = "timing probe"]
fn measure_import_drag() {
    let dir = tempfile::tempdir().unwrap();
    let file=dir.path().join("Motion.aep");
    make(&file);
    let mut h=H::new();
    h.tessellate=true;
    let import=bae_interop_ae::ImportAe::new(std::sync::Arc::new(|_|None));
    h.reg.register(import.clone()).unwrap();
    let t=Instant::now();
    let work=import.prepare(&h.stage,file.to_string_lossy().into_owned(),None);
    let worker=std::thread::spawn(work);
    let handoff=t.elapsed();
    let prepared=worker.join().unwrap().unwrap();
    eprintln!("PROBE dispatch={handoff:?} background ready={:?}",t.elapsed());
    let t=Instant::now();
    let (params,rx)=import.queue(prepared);
    let report=h.run("ae.import",params);
    rx.try_recv().unwrap();
    eprintln!("PROBE foreground commit={:?}",t.elapsed());
    assert_eq!(report["counts"]["layers"],1000);
    assert_eq!(report["counts"]["keyframes"],20000);
    let comp=query::comps(&h.stage).into_iter().find(|p|p!=&h.comp).unwrap();
    h.session().lock().selected_items=vec![comp.clone()];
    let t=Instant::now();
    h.frame(&mut crate::ProjectPanel::default(),vec![],Modifiers::NONE);
    eprintln!("PROBE project panel={:?} no external media, font layers or plug-ins",t.elapsed());
    let t=Instant::now();
    h.session().lock().open_comp(&comp);
    h.comp=comp;
    h.frame(&mut TimelinePanel::default(),vec![],Modifiers::NONE);
    eprintln!("PROBE first timeline={:?}",t.elapsed());
    let layers=query::comp_layers(&h.stage,&h.comp);
    h.layer=layers[0].clone();
    let keys:Vec<_>=layers.iter().take(100).flat_map(|l|{
        query::attr_spec(&h.stage,l,POS).unwrap().keyframes.keys().map(move |t|KeyRef::new(l.clone(),POS,*t))
    }).collect();
    for n in [1usize,100,2000] {
        let mut tl=h.bars();
        h.session().lock().selected_keys=keys[..n].to_vec();
        let start=bar_key(&tl,&keys[0]);
        h.frame(&mut tl,vec![Event::PointerMoved(start)],Modifiers::NONE);
        h.frame(&mut tl,vec![button(start,true,Modifiers::NONE)],Modifiers::NONE);
        let mut elapsed=Vec::new();
        let mut first=None; let mut first_frame=0;
        let t=Instant::now();
        for i in 0..16 {
            let at=start+vec2(12.+(i%4) as f32*4.,0.);
            let f=Instant::now();
            let req=h.frame(&mut tl,vec![Event::PointerMoved(at)],Modifiers::NONE);
            elapsed.push(f.elapsed());
            if first.is_none() && bar_key(&tl,&keys[0]).x>start.x+1. {first=Some(t.elapsed()); first_frame=i+1;}
            assert!(req.invocations.is_empty());
        }
        let preview=h.session().lock().key_preview.as_ref().unwrap().specs.len();
        assert_eq!(preview,n.div_ceil(20));
        elapsed.sort();
        eprintln!("PROBE n={n} first frame={first_frame} first CPU mark={:?} p50={:?} max={:?}",first.unwrap(),elapsed[8],elapsed[15]);
        let end=start+vec2(24.,0.);
        let req=h.frame(&mut tl,vec![button(end,false,Modifiers::NONE)],Modifiers::NONE);
        assert_eq!(req.invocations[0].params["keys"].as_array().unwrap().len(),n);
        h.apply(&req);
        h.undo();
        h.session().lock().key_preview=None;
    }
}
