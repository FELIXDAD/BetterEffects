
#[test]
fn thin_core_half_resolution() {
    use bae_render::{Renderer,RendererConfig,RenderRequest,RenderPurpose,RenderComp,RenderLayer,LayerContent,LayerCache,Resolution};
    let real = std::env::var_os("RUN_SABER").is_some();
    let (plugin, name) = if real { ("Saber", "VIDEOCOPILOT LightSaber") } else { ("TakesMemory", "BAE Takes Memory") };
    let installed = Installed::new(plugin).expect("missing test input, runner or adapter");
    let (effect, def) = installed.effect(name);
    let gpu = installed.gpu.clone();
    eprintln!("DEVICE {} EFFECT {}",gpu.summary(),def.match_name);
    let mut renderer=Renderer::with_config(gpu.clone(),RendererConfig{
        frame_cache_bytes:32<<20, ..Default::default()
    });
    renderer.set_layer_cache(Some(LayerCache::private(32<<20)));
    renderer.effects_mut().register(effect);
    let (width,height)=(1920,1080);
    let mut comp=RenderComp::new(PrimPath::new("/comp").unwrap(),width,height);
    let mut layer=RenderLayer::new(PrimPath::new("/comp/layers/solid").unwrap(),
        LayerContent::Solid{color:[0.,0.,0.,1.],width,height});
    layer.effects.push(instance(name,Vec::new()));
    comp.layers.push(layer);
    let mut missing:Vec<i64>=Vec::new();
    let cancel=std::env::var_os("CANCEL_ONE").is_some();
    let mut attempts=0;
    for res in [Resolution::Half,Resolution::Full,Resolution::Third] {

        let request=RenderRequest{purpose:RenderPurpose::Preview,resolution:res,..Default::default()};
        let mut frames=if res==Resolution::Half {(0i64..=120).collect::<Vec<_>>()} else {vec![0,1,59,60,61,119,120]};
        if cancel { frames=if res==Resolution::Half {vec![59,60,61,60]} else {vec![60]}; }
        if res!=Resolution::Half {frames.extend_from_slice(&missing);frames.sort();frames.dedup();}
        for f in frames {
            comp.time=comp.frame_rate.frame_to_time(f);
            comp.layers[0].time=comp.time;
            for attempt in 1..=3 {
                eprintln!("ASK {res:?} {f} {attempt}");
                let frame=renderer.render_frame(&comp,&request).unwrap();
                eprintln!("CACHE {res:?} {f} {}",frame.from_cache);
                if frame.incomplete {
                    attempts+=1;
                    eprintln!("INCOMPLETE {res:?} {f} {attempt} {:?}",frame.effect_failures);
                    if attempt<3 {continue;}
                }
                let [w,h]=frame.image.texel_size();
                assert_eq!([w,h],res.scaled_size(width,height));
                let pixels=testing::read_pixels(&gpu,&frame.image).unwrap();
                let mut n=0usize;
                let mut bounds=[w,h,0,0];
                let mut peak=0f32;
                for (idx,p) in pixels.iter().enumerate() {
                    let light=p[0].max(p[1]).max(p[2]);
                    peak=peak.max(light);
                    if light>0.5/255. {
                        n+=1;
                        let (x,y)=(idx as u32%w,idx as u32/w);
                        bounds=[bounds[0].min(x),bounds[1].min(y),bounds[2].max(x),bounds[3].max(y)];
                    }
                }
                eprintln!("FRAME {res:?} {f} {w} {h} {n} {peak} {bounds:?} {} {:?}",frame.incomplete,frame.effect_failures);
                let mut bad=n==0 || frame.incomplete || !frame.effect_failures.is_empty();
                if !real {
                    let x=(400+f as u32)/res.factor();
                    let line=if res==Resolution::Full {2} else {1};
                    bad |= bounds!=[x,0,x+line-1,h-1] || n!=(h*line) as usize;
                }
                if cancel && res!=Resolution::Half {assert!(!bad);} if bad {missing.push(f);}
                break;
            }
        }
    }
    eprintln!("SUMMARY incomplete_attempts={attempts} missing={missing:?}");
    if cancel && std::env::var_os("OLD_CONTROL").is_some() {
        assert_eq!(attempts,0);
        assert!(missing.contains(&60));
        assert!(missing.iter().all(|f| *f==60));
        return;
    }
    assert!(missing.is_empty());
    if cancel {assert_eq!(attempts,1);}
}
