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
}
