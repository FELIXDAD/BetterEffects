
    #[test]
    fn wrong_preview_plugin() {
        use bae_render::{Renderer,RendererConfig,RenderRequest,RenderPurpose,RenderComp,RenderEffect,RenderLayer,LayerContent,LayerCache};
        let gpu=bae_gpu::testing::shared_context().unwrap();
        let draw=|name:&str| {
            let plugin=unstartable(name);
            plugin.state.lock().runner=Some(stand_in());
            let effect=Arc::new(AexEffect::new(
                EffectDef{match_name:format!("TEST {name}"),name:name.into(),category:String::new(),plugin:None,params:Vec::new(),thread_safe:false,gpu:false},
                plugin,Vec::new(),EffectCaps::default()));
            let make=|purpose,color|{
                let mut renderer=Renderer::with_config(gpu.clone(),RendererConfig{
                    frame_cache_bytes:0,batch:purpose==RenderPurpose::Final,..Default::default()
                });
                renderer.set_layer_cache(Some(LayerCache::private(4<<20)));
                renderer.effects_mut().register(effect.clone());
                let mut comp=RenderComp::new(PrimPath::new("/comps/main").unwrap(),64,64);
                let mut layer=RenderLayer::new(PrimPath::new("/comps/main/layers/test").unwrap(),LayerContent::Solid{color,width:64,height:64});
                layer.effects.push(RenderEffect{path:PrimPath::new("/comps/main/layers/test/effects/copy").unwrap(),effect:format!("TEST {name}"),enabled:true,params:Vec::new()});
                comp.layers.push(layer);
                let frame=renderer.render_frame(&comp,&RenderRequest{purpose,..Default::default()}).unwrap();
                let pixel=bae_render::testing::read_pixels(&gpu,&frame.image).unwrap()[32*64+32];
                eprintln!("{purpose:?} intended={color:?} actual={pixel:?} incomplete={} failures={:?} cache={:?}",frame.incomplete,frame.effect_failures,renderer.layer_cache().unwrap().stats());
                assert!(frame.effect_failures.is_empty());
                (pixel,frame.incomplete,renderer.layer_cache().unwrap().stats().entries)
            };
            let red=[1.,0.,0.,1.]; let green=[0.,1.,0.,1.];
            if name=="CancelRace"{
                let (_,incomplete,entries)=make(RenderPurpose::Preview,red);
                return incomplete && entries==0
            }
            let mut ok=true;
            for (a,b) in [(RenderPurpose::Final,RenderPurpose::Preview),(RenderPurpose::Preview,RenderPurpose::Final),(RenderPurpose::Preview,RenderPurpose::Preview)] {
                RED_DONE.store(false,std::sync::atomic::Ordering::Release);
                std::thread::scope(|s| {
                    let first=std::thread::Builder::new().name("red".into()).spawn_scoped(s,||make(a,red)).unwrap();
                    let deadline=Instant::now()+Duration::from_secs(10);
                    while !RED_DONE.load(std::sync::atomic::Ordering::Acquire) {
                        assert!(Instant::now()<deadline && !first.is_finished(),"did not reach handoff");
                        std::thread::sleep(Duration::from_micros(100));
                    }
                    let (second,_,_)=make(b,green);
                    let (first,_,_)=first.join().unwrap();
                    ok &= first[0]>0.9 && second[1]>0.9;
                });
            }
            ok
        };
        let copied=draw("CopyRace");
        let cancelled=draw("CancelRace");
        println!("correct_pixels={copied} cancellation_not_cached={cancelled}");
        assert!(copied && cancelled);
    }
