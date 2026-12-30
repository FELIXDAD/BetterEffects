
#[test]
fn wave_crest_speed() {
    let gpu = context().unwrap();
    println!("Backend {:?}, device type {:?}",gpu.adapter_info().backend,gpu.adapter_info().device_type);
    let rect = IRect::from_size(3840, 2160);
    let source = test_image(rect).upload(&gpu, F16);
    let inst = instance("ADBE Wave Warp", vec![(5, Value::Float(0.75))]);
    let params = EffectParams {
        time: bae_model::Time::from_seconds(0.4),
        layer_bounds: rect,
        whole: true,
        float: false,
        ..EffectParams::new(&inst)
    };
    let mut target=bae_effects::Standalone::new(gpu.clone(), F16);
    let effect = builtin("ADBE Wave Warp");
    let _warm = effect.render(&mut target,&params,&source,IRect::from_size(512,512)).unwrap();
    target.finish().unwrap();
    let mut ms = [0.;3];
    for dt in &mut ms {
        let start=std::time::Instant::now();
        let image = effect.render(&mut target,&params,&source,rect).unwrap();
        target.finish().unwrap();
        *dt=start.elapsed().as_secs_f64()*1000.;
        drop(image);
    }
    println!("COST {ms:?}");
}
