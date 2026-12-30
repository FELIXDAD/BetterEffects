mod common;
use bae_effects::Standalone;
use bae_model::Value;
use bae_render::{EffectParams, IRect};
use common::*;
use std::time::Instant;

#[test]
fn same_frame() {
    let gpu = context().expect("GPU required");
    let rect = IRect::from_size(3840, 2160);
    let input = test_image(rect).upload(&gpu, F16);
    let f = Value::Float;
    let cases = [
        ("ADBE Channel Blur", vec![(1, f(63.5)), (2, f(95.25))]),
        ("ADBE Bilateral", vec![(3, Value::Bool(false))]),
        ("ADBE Smart Blur", vec![(1, f(50.05)), (2, f(75.025))]),
        ("ADBE BEZMESH", vec![(7, Value::Vec2([960., 540.]))]),
        ("ADBE Basic 3D", vec![(4, Value::Bool(true))]),
    ];
    for (name, params) in cases {
        let fx = builtin(name);
        let inst = instance(name, params);
        let p = EffectParams {
            layer_bounds: rect,
            whole: true,
            ..EffectParams::new(&inst)
        };
        let mut target = Standalone::new(gpu.clone(), F16);
        let _ = fx
            .render(&mut target, &p, &input, IRect::from_size(512, 512))
            .unwrap();
        target.finish().unwrap();
        let mut ms = [0.; 3];
        for dt in &mut ms {
            let start = Instant::now();
            let out = fx.render(&mut target, &p, &input, rect).unwrap();
            target.finish().unwrap();
            *dt = start.elapsed().as_secs_f64() * 1000.;
            assert_eq!(out.texel_size(), [3840, 2160]);
        }
        println!("COST {name} {ms:?}");
    }
}
