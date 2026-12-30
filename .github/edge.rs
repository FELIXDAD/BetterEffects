
#[test]
fn wave_crest_preserves_quarter_pixel_edge_coverage() {
    let Some(gpu) = context() else { return };
    let rect = IRect::from_size(64, 32);
    let source = Pixels::new(rect, |_, _| [1.; 4]).upload(&gpu, F32);
    let inst = instance("ADBE Wave Warp", vec![(5, Value::Float(0.75))]);
    let params = EffectParams {
        time: bae_model::Time::from_seconds(0.4),
        float: false,
        ..EffectParams::new(&inst)
    };
    let mut target = bae_effects::Standalone::new(gpu.clone(), F32);
    let out = builtin("ADBE Wave Warp")
        .render(&mut target, &params, &source, rect)
        .unwrap();
    target.finish().unwrap();
    // At x=3 the two horizontal sample positions move by 19 and 20
    // half-pixels. Only one of the four taps still hits the bottom row.
    let pixels = Pixels::download(&gpu, &out);
    assert!((pixels.get(3, 22)[3] - 0.25).abs() <= 1. / 255.);
}
