
#[test]
fn wrong_preview() {
    use crate::live_preview::{LiveJob, LivePreview, LiveScene};
    use bae_model::{EffectDef, AttrSpec, Value, PrimPath};
    use bae_render::{Effect, EffectParams, EncodeContext, GpuImage, IRect, RenderError};
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};
    static DRAWS: AtomicUsize = AtomicUsize::new(0);
    struct Slow(EffectDef);
    impl Effect for Slow {
        fn def(&self) -> &EffectDef { &self.0 }
        fn varies_with_time(&self, _: &EffectParams<'_>) -> bool { true }
        fn render(&self, _: &mut EncodeContext<'_>, _: &EffectParams<'_>, input: &GpuImage, _: IRect)
            -> Result<GpuImage,RenderError> {
            DRAWS.fetch_add(1,Ordering::Relaxed);
            std::thread::sleep(Duration::from_millis(40));
            Ok(input.clone())
        }
    }
    let gpu = bae_gpu::testing::shared_context().unwrap();
    let mut h = super::Harness::new();
    let mut modules = bae_app::AppBuilder::new();
    modules.add_module(bae_effects::EffectsModule);
    let mut app = modules.build();
    bae_motion::effect::register_effect_commands(&mut h.reg,app.registry());
    let effects = app.registry::<dyn Effect>();
    let id = bae_render::effect::registry_id("ADBE Ramp");
    let def = effects.get(&id).unwrap().def().clone();
    effects.replace(bae_app::Owner::Core,id.into_owned(),Arc::new(Slow(def))).unwrap();
    h.resources.insert(crate::gpu_preview::PreviewEffects(effects.clone()));
    let outer = h.run("comp.create",json!({"width":384,"height":128,"fps":30,"name":"Outer"}))["path"].clone();
    let mut layer = serde_json::Value::Null;
    for i in 0..3 {
        let mut color = [0.0,0.0,0.0,1.0]; color[i] = 1.0;
        let inner = h.run("comp.create",json!({"width":128,"height":128,"fps":30,"name":format!("Inner{i}")}))["path"].clone();
        h.run("layer.create",json!({"comp":inner,"kind":"solid","color":color}));
        layer = h.run("layer.create",json!({"comp":outer,"kind":"pre_comp","source":inner,"position":[64+128*i,64]}))["path"].clone();
        h.run("attr.set",json!({"path":layer,"attr":"three_d","value":Value::Bool(true)}));
    }
    let fx = h.run("effect.apply",json!({"layers":[layer],"match_name":"ADBE Ramp"}))["effects"][0].clone();
    let fx = PrimPath::new(fx.as_str().unwrap()).unwrap();
    let outer = PrimPath::new(outer.as_str().unwrap()).unwrap();
    let scene = Arc::new(LiveScene{files:Arc::default(), key:(h.stage.revision(),None,Some(1)),snapshot:crate::preview_snapshot::PreviewSnapshot::take(&h.stage),sources:None,effects:Some(crate::gpu_preview::PreviewEffects(effects.clone()))});
    let mut eval = bae_anim::Evaluator::new();
    let mut job = |i:usize,t| {
        let overrides=vec![bae_anim::AttrOverride{prim:fx.clone(),attr:"param:0001".into(),spec:AttrSpec::with_value(Value::Vec2([i as f64/3.0,32.0]))}];
        eval.set_overrides(overrides.clone());
        let comp = eval.evaluate_comp(&h.stage,&outer,FrameRate::FPS_30.frame_to_time(t)).unwrap();
        LiveJob {scene:scene.clone(),comp:Arc::new(comp),camera:None,overrides,resolution:[1;2],display:bae_render::Display::default(),roi:None,keep_shown:false,plays:false,measure:false,samples:None,render:true,histogram:None,unseen:None}
    };
    let mut live=LivePreview::new(gpu.clone());
    let mut count=0; let mut bad=0;
    let mut check=|live:&LivePreview,wait:bool| {
        let deadline=Instant::now()+Duration::from_secs(30);
        loop {
            if let Some(frame)=live.take() {
                if frame.source.is_some() {
                    let image=bae_gpu::transfer::read_texture(&gpu,frame.view.texture()).unwrap();
                    let rgb:Vec<_>=(0..3).map(|i|{
                        let p = (image.height/2*image.bytes_per_row+(image.width*(2*i+1)/6)*4) as usize;
                        image.data[p..p+4].to_vec()
                    }).collect();
                    let ok=rgb.iter().enumerate().all(|(i,c)| c[i]>200 && c[(i+1)%3]<50 && c[(i+2)%3]<50);
                    count+=1; bad+=usize::from(!ok);
                    println!("asked={} t={:?} newest={} ok={ok} {rgb:?}",frame.asked,frame.time,frame.newest);
                    if frame.newest { break; }
                }
            }
            if !wait {break;}
            assert!(Instant::now()<deadline,"no final image");
            std::thread::sleep(Duration::from_millis(1));
        }
    };
    live.submit(job(0,54)); check(&live,true);
    let start=Instant::now();
    for i in 1..=300 {
        live.submit(job(i,54));
        while start.elapsed()<Duration::from_millis(i as u64*10) {
            check(&live,false); std::thread::sleep(Duration::from_millis(1));
        }
    }
    check(&live,true);
    for f in [55,54] {live.submit(job(300,f)); check(&live,true);}
    println!("CHECKED={count} WRONG={bad} DRAWS={}",DRAWS.load(Ordering::Relaxed));
    assert!(count>5 && DRAWS.load(Ordering::Relaxed)>5);
    assert_eq!(bad,0);
}
