use bae_app::AppBuilder;
use bae_media::{FrameCache, MediaFormats, MediaLibrary};
use bae_model::{EffectDef, Stage, Time, Value, PrimTree};
use bae_render::{AnimEvaluator, CompEvaluator, Effect, OutputAlpha, RenderRequest, Renderer,LayerContent};
use std::sync::Arc;
use std::path::PathBuf;
fn select(t: &mut PrimTree, which: &str) {
    if t.spec.attrs.contains_key("adjustment_layer") {
        let name=t.spec.attrs.get("name").unwrap().value.as_ref().unwrap().as_str().unwrap();
        let show=name=="Chart" || name==which;
        t.spec.attrs.get_mut("enabled").unwrap().value=Some(Value::Bool(show));
    }
    for q in &mut t.children { select(q,which); }
}
#[test]
fn psd_frames() {
    let dir = PathBuf::from(std::env::var("EXAMPLES").unwrap());
    let out = PathBuf::from(std::env::var("OUTPUT").unwrap());
    let mut app=AppBuilder::new();
    app.add_module(bae_effects::EffectsModule);
    let app=app.build();
    let defs=app.get_registry::<EffectDef>().unwrap();
    let effects=app.get_registry::<dyn Effect>().unwrap();
    let gpu=bae_gpu::testing::shared_context().unwrap();
    let library=Arc::new(MediaLibrary::new(MediaFormats::builtin(),Arc::new(FrameCache::new(1<<24))));
    let cases=["Chart","Curves","Hue","Levels","Brightness","Balance","Exposure","PhotoFilter","Mixer","Invert","Posterize","Threshold","GradientMap","SelectiveColor","Vibrance","BlackWhite","Solid","Gradient"];
    for (group,case) in [("Pair","Chart"),("Pair","Curves"),("Pair","Hue"),("Pair-enabled","Both"),("Pair-raw","Raw")].into_iter().chain(cases.into_iter().map(|name|("All",name))){
        let path=dir.join(format!("{group}.aep"));
        let mut doc=bae_interop_ae::read_project(&path).unwrap();
        if group=="Pair" || group=="All" { for t in &mut doc.prims {select(t,case);} }
        let mut stage=Stage::new();
        let report=bae_interop_ae::open_document_into(&doc,&path,&mut stage,&|s|defs.get(s).map(|d| (*d).clone())).unwrap();
        let comp=&report.comps[0];
        let mut eval=AnimEvaluator::new(None);
        let rc=eval.evaluate(&stage,comp,Time::ZERO).unwrap();
        let mut renderer=Renderer::new(gpu.clone());
        renderer.sync_effects(&effects);
        renderer.set_media_library(library.clone());
        for l in &rc.layers {
            if !l.visible {continue;}
            if let LayerContent::Footage(f)=&l.content {
                println!("{group} {case} {} adj={} source={:?} {:?} {:?} effects={:?}",l.path,l.adjustment,f.psd_layer,f.file,f.size,l.effects);
            }
        }
        let mut frames=bae_render::eval::EvaluatorFrames { stage:&stage, evaluator:&mut eval };
        let frame=renderer.render_frame_with(&rc,&RenderRequest { purpose: bae_render::RenderPurpose::Final, ..RenderRequest::full() },Some(&mut frames)).unwrap();
        let data=renderer.read_rgba8(&frame,OutputAlpha::Straight).unwrap();
        println!("RESULT {group} {case} {:?}",data.pixel(128,64));
        let mut pixels=Vec::<u8>::new();
        for y in 0..128 {for x in 0..256 { let px=data.pixel(x,y); pixels.extend_from_slice(&px[..4]); }}
        std::fs::write(out.join(format!("{group}-{case}.rgba")),pixels).unwrap();
    }
}
