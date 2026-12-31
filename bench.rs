    #[test]
    fn bench_slot_cost() {
        use bae_render::{Renderer,RendererConfig,RenderRequest,RenderPurpose,RenderComp,RenderEffect,RenderLayer,LayerContent};
        use std::sync::atomic::Ordering::Relaxed;
        let gpu=bae_gpu::testing::shared_context().unwrap();
        for (mode,w,h,n) in [("play",320u32,180u32,50),("drag",320,180,50),("both",320,180,30),("static4k",3840,2160,12)] {
            let plugin=unstartable("CopyRace");
            plugin.state.lock().runner=Some(stand_in());
            let effect=Arc::new(AexEffect::new(
                EffectDef{match_name:"TEST CopyRace".into(),name:"CopyRace".into(),category:String::new(),plugin:None,params:Vec::new(),thread_safe:false,gpu:false},
                plugin,Vec::new(),EffectCaps::default()));
            let make=|purpose,color|{
                let mut renderer=Renderer::with_config(gpu.clone(),RendererConfig{
                    frame_cache_bytes:0,layer_cache:false,batch:purpose==RenderPurpose::Final,..Default::default()
                });
                renderer.effects_mut().register(effect.clone());
                let mut comp=RenderComp::new(PrimPath::new("/comps/main").unwrap(),w,h);
                let mut layer=RenderLayer::new(PrimPath::new("/comps/main/layers/test").unwrap(),LayerContent::Solid{color,width:w,height:h});
                layer.effects.push(RenderEffect{path:PrimPath::new("/comps/main/layers/test/effects/copy").unwrap(),effect:"TEST CopyRace".into(),enabled:true,params:Vec::new()});
                comp.layers.push(layer);
                move |i:i64|{
                    comp.time=Time::from_flicks(if mode=="drag" {0}else{i*23520000});
                    comp.layers[0].effects[0].params=vec![(1,Value::Vec2([i as f64,1.0]))];
                    let frame=renderer.render_frame(&comp,&RenderRequest{purpose,..Default::default()}).unwrap();
                    assert!(!frame.incomplete && frame.effect_failures.is_empty(),"{:?}",frame.effect_failures);
                }
            };
            let mut view=make(RenderPurpose::Preview,[1.,0.,0.,1.]);
            let mut export=make(RenderPurpose::Final,[0.,1.,0.,1.]);
            view(-1);
            if mode=="both" { export(-1); }
            let wait=||gpu.device().poll(wgpu::PollType::wait_indefinitely()).unwrap();
            wait();
            for run in 0..3 {
                CALLS.store(0,Relaxed); SKIPS.store(0,Relaxed); SWAPS.store(0,Relaxed);
                let start=Instant::now();
                std::thread::scope(|s|{
                    if mode=="both" { s.spawn(||for i in 0..n {export(i);}); }
                    for i in 0..n { view(i); }
                });
                wait();
                let calls=CALLS.load(Relaxed);
                eprintln!("MEASURE {mode} run={run} us={} calls={calls} reuse={} swaps={} peak_shared={}",start.elapsed().as_micros()/(calls.max(1) as u128),SKIPS.load(Relaxed),SWAPS.load(Relaxed),PEAK.swap(0,Relaxed));
                assert_eq!(calls,if mode=="both" {2*n as usize} else {n as usize});
            }
        }
    }
