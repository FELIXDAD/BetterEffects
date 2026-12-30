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
        ("ADBE Lightning 2", vec![(20, Value::Bool(true))]),
        ("ADBE AIF Perlin Noise 3D", vec![(26, Value::Int(11))]),
        (
            "ADBE AudSpect",
            vec![(14, Value::Color([0.25, 0.25, 0.25, 1.]))],
        ),
        (
            "ADBE Paint Bucket",
            vec![(2, Value::Vec2([1920., 1080.])), (3, f(191.25))],
        ),
        (
            "ADBE Magnify",
            vec![
                (1, Value::Vec2([1920., 1080.])),
                (2, f(500.)),
                (12, Value::Int(12)),
            ],
        ),
        ("ADBE Solid Composite", vec![(4, Value::Int(11))]),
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
        let layers = fx
            .effect()
            .layer_dependencies(&p)
            .into_iter()
            .map(|dep| (dep, input.clone()))
            .collect();
        target.set_effect_inputs(layers, vec![]);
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
