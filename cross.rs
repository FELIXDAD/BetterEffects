
/// The next render on a second renderer can start between recording a
/// precomp's last read and submitting it. Losing the shared cache entry
/// then must not make its owner's texture available to draw another image.
#[test]
fn shared_precomp_survives_eviction_before_submit() {
    use crate::LayerCache;
    use std::sync::mpsc::{sync_channel,SyncSender};
    struct Switch(EffectDef, SyncSender<()>);
    impl Effect for Switch {
        fn def(&self) -> &EffectDef { &self.0 }
        fn render(&self, _: &mut EncodeContext<'_>, _: &EffectParams<'_>, input: &GpuImage, _: IRect) -> Result<GpuImage,RenderError> {
            self.1.send(()).unwrap();
            self.1.send(()).unwrap();
            Ok(input.clone())
        }
    }
    let Some(gpu)=bae_gpu::testing::shared_context() else { return };
    let cache=LayerCache::private(4<<20);
    let viewer=||{
        let mut r=Renderer::with_config(gpu.clone(),RendererConfig{frame_cache_bytes:0,..Default::default()});
        r.set_layer_cache(Some(cache.clone())); r
    };
    let picture=|color, x|{
        let mut inner=RenderComp::new(p("/comps/inner"),60,50);
        inner.layers=vec![
            solid("dot",[0.0,1.0,0.0,1.0],[8,8],[0.0,0.0],BlendMode::Normal),
            solid("tile",color,[60,50],[0.0,0.0],BlendMode::Normal)
        ];
        let mut l=RenderLayer::new(p("/comps/main/layers/pre"),LayerContent::Comp(Arc::new(inner)));
        l.transform=DAffine2::from_translation(DVec2::new(x,10.0));
        l
    };
    let red=[1.0,0.0,0.0,1.0];
    let request=RenderRequest::default();
    let mut reader=viewer();
    let (to_owner,from_reader)=sync_channel(0);
    reader.effects_mut().register(Arc::new(Switch(EffectDef {
        match_name:"test.switch".into(), name:"Switch".into(), category:String::new(),
        plugin:None, params:Vec::new(),thread_safe:true,gpu:true,
    },to_owner)));
    let mut adjust=RenderLayer::new(p("/comps/main/layers/adjust"),LayerContent::None);
    adjust.adjustment=true;
    adjust.effects.push(RenderEffect{path:p("/comps/main/layers/adjust/effects/fx"),effect:"test.switch".into(),enabled:true,params:Vec::new()});
    let scene=comp(vec![picture(red,80.0),adjust]);
    let (ready,start)=sync_channel(0);
    let output=std::thread::scope(|s| {
        let cache=cache.clone();
        s.spawn(move || {
            let mut owner=viewer();
            owner.render_frame(&comp(vec![picture(red,10.0)]),&request).unwrap();
            ready.send(()).unwrap();
            from_reader.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
            assert!(cache.stats().hits>0,"reader must borrow the precomp");
            cache.clear();
            owner.render_frame(&comp(vec![picture([0.0,0.0,1.0,1.0],10.0)]),&request).unwrap();
            from_reader.recv().unwrap();
        });
        start.recv().unwrap();
        reader.render_frame(&scene,&request).unwrap()
    });
    let pixels=crate::testing::read_pixels(&gpu,&output.image).unwrap();
    let center=pixels[35*160+110];
    assert!(center[0]>0.75 && center[2]<0.25,"borrowed red precomp became {center:?}");
}
