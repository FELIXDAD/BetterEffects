mod common;
use bae_effects::Standalone;
use bae_model::Value;
use bae_render::{EffectParams, IRect};
use common::*;
use std::time::Instant;

#[test]
fn matrix() {
    let gpu = context().unwrap();
    let dir = std::env::var("MATRIX").unwrap();
    let dest = std::env::var("OUTPUT").unwrap();
    let group = std::env::var("GROUP").unwrap();
    let (name, cases): (String, Vec<Vec<(u32, Value)>>) =
        serde_json::from_slice(&std::fs::read(format!("{dir}/{group}.json")).unwrap()).unwrap();
    let pixels = std::fs::read(format!("{dir}/{group}.rgba")).unwrap();
    let fx = builtin(&name);
    let rect = IRect::from_size(640, 360);
    let source = Pixels::new(rect, |x, y| {
        let index = ((x + y * 640) * 4) as usize;
        let a = pixels[index + 3] as f32 / 255.;
        [
            pixels[index] as f32 * a / 255.,
            pixels[index + 1] as f32 * a / 255.,
            pixels[index + 2] as f32 * a / 255.,
            a,
        ]
    })
    .upload(&gpu, F16);
    let mut target = Standalone::new(gpu.clone(), F16);
    for (j, values) in cases.into_iter().enumerate() {
        let inst = instance(&name, values);
        let params = EffectParams {
            layer_bounds: rect,
            whole: true,
            float: false,
            sixteen_bpc: false,
            ..EffectParams::new(&inst)
        };
        let out = fx.render(&mut target, &params, &source, rect).unwrap();
        target.finish().unwrap();
        let data = Pixels::download(&gpu, &out);
        let bytes: Vec<u8> = data
            .data
            .as_flattened()
            .iter()
            .map(|x| (x * 255.).round().clamp(0., 255.) as u8)
            .collect();
        std::fs::write(format!("{dest}/{j}.rgba"), bytes).unwrap();
    }
}
#[test]
fn speed() {
    let gpu = context().unwrap();
    let rect = IRect::from_size(3840, 2160);
    let source = test_image(rect).upload(&gpu, F16);
    for (name, values) in [
        ("ADBE Fractal", vec![]),
        ("ADBE Noise Alpha2", vec![(3, Value::Int(3))]),
        ("Mettle SkyBox Project 2D", vec![]),
        ("Mettle SkyBox Color Gradients", vec![(2, Value::Int(2))]),
        ("Mettle SkyBox Fractal Noise", vec![(23, Value::Int(22))]),
    ] {
        let fx = builtin(name);
        let inst = instance(name, values);
        let params = EffectParams {
            layer_bounds: rect,
            whole: true,
            float: false,
            sixteen_bpc: false,
            ..EffectParams::new(&inst)
        };
        let mut target = Standalone::new(gpu.clone(), F16);
        let _ = fx
            .render(&mut target, &params, &source, IRect::from_size(512, 512))
            .unwrap();
        target.finish().unwrap();
        let mut ms = [0.; 3];
        for dt in &mut ms {
            let begin = Instant::now();
            let out = fx.render(&mut target, &params, &source, rect).unwrap();
            target.finish().unwrap();
            *dt = begin.elapsed().as_secs_f64() * 1000.;
            drop(out);
        }
        println!("COST {name} {ms:?}");
    }
}
