mod takes_memory;
use std::time::Instant;
use bae_render::{testing, EffectParams, IRect};
use bae_model::Time;
#[test]
fn sample() {
    let w:i32=std::env::var("WIDTH").unwrap().parse().unwrap();
    let h=w*9/16;
    let gpu=bae_gpu::testing::shared_context().expect("need graphics backend");
    let installed=takes_memory::Installed::new(&[("BAE_AEX_RUNNERS","1")], &bae_plugin::Notices::default());
    let instance=installed.taking(1);
    let rect=IRect::new(0,0,w,h);
    let id=bae_render::effect::registry_id("BAE Takes Memory");
    let effect=installed.registries.effects.get(&id).unwrap();
    eprintln!("backend {:?}",gpu.adapter().get_info().device_type);
    let source: Vec<_>=(0..6).map(|f| {
        let color=[0.2+f as f32*0.1,0.4,0.6,1.];
        testing::upload(&gpu, rect,1.,&vec![color;(w*h) as usize]).unwrap().with_content_key(f as u64)
    }).collect();
    assert!(bae_aex::PROBE.set(source).is_ok());
    for f in 0..6 {
        let t=Time::from_seconds(f as f64/30.);
        let params=EffectParams {time:t,comp_time:t,..EffectParams::new(&instance)};
        let color=[0.2+f as f32*0.1,0.4,0.6,1.];
        let input=bae_aex::PROBE.get().unwrap()[f].clone();
        let now=Instant::now();
        let out=testing::render_effect(&gpu,&*effect,&params,&input,rect).unwrap();
        let render=now.elapsed().as_secs_f64()*1000.;
        let pixels=testing::read_pixels(&gpu,&out).unwrap();
        let full=now.elapsed().as_secs_f64()*1000.;
        let hal=gpu.device().get_internal_counters().hal;
        let alloc=gpu.device().generate_allocator_report().map(|r| r.total_allocated_bytes);
        eprintln!("frame={f} render={render:.3} readback={full:.3} gpu_alloc={alloc:?} gpu_texture={} gpu_buffer={}",hal.texture_memory.read(),hal.buffer_memory.read());
        assert_eq!(pixels.len(),(w*h) as usize);
        assert!(pixels.iter().all(|p| p.iter().zip(color).all(|(a,b)| (*a-b).abs()<0.01)));
        assert_eq!(installed.drew().len(),f+1);
    }
}
