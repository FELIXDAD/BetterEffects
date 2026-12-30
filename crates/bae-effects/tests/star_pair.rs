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
    let input = pattern(rect).upload(&gpu, F16);
    let f = Value::Float;
    let cases = [("CC PS Classic", vec![(3, f(3.)), (9, Value::Int(13))])];
    for (name, params) in cases {
        let fx = builtin(name);
        let inst = instance(name, params);
        let p = EffectParams {
            time: bae_model::Time::from_seconds(1.44),
            comp_time: bae_model::Time::from_seconds(1.44),
            frame_rate: bae_model::FrameRate::FPS_25,
            time_step: bae_model::Time::from_seconds(0.04),
            layer_out: bae_model::Time::from_seconds(4.0),
            layer_duration: bae_model::Time::from_seconds(4.0),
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
            .render(&mut target, &p, &input, IRect::from_size(320, 180))
            .unwrap();
        target.finish().unwrap();
        let mut last = None;
        let mut ms = [0.; 3];
        for dt in &mut ms {
            let start = Instant::now();
            let out = fx.render(&mut target, &p, &input, rect).unwrap();
            target.finish().unwrap();
            *dt = start.elapsed().as_secs_f64() * 1000.;
            last = Some(out);
        }
        println!("COST {name} {ms:?}");
        compare(&gpu, &last.unwrap(), "uhd");
    }
}

fn compare(gpu: &bae_gpu::GpuContext, image: &bae_render::GpuImage, name: &str) {
    let dir = std::path::PathBuf::from(std::env::var("STAR_SAVE_DIR").unwrap());
    let reference = dir.join(name);
    let tex = bae_gpu::transfer::read_texture(gpu, &image.texture).unwrap();
    let data: Vec<u8> = (0..tex.height)
        .flat_map(|i| tex.row(i).iter().copied().take(tex.width as usize * 8))
        .collect();
    if std::env::var_os("STAR_BASELINE").is_some() {
        std::fs::write(reference, data).unwrap();
    } else {
        let old = std::fs::read(reference).unwrap();
        assert_eq!(old.len(), data.len());
        let delta = old
            .chunks_exact(8)
            .zip(data.chunks_exact(8))
            .filter(|(a, b)| a != b)
            .count();
        println!("COMPARE {name} {delta}");
        assert_eq!(delta, 0);
    }
}
#[test]
fn star_cases() {
    let gpu = context().unwrap();
    let rect = IRect::from_size(481, 271);
    let input = test_image(rect).upload(&gpu, F16);
    let fx = builtin("CC PS Classic");
    let mut target = Standalone::new(gpu.clone(), F16);
    let mut cases = vec![vec![]];
    for (id, values) in [
        (1, [1.25, 2.5, 3.75]),
        (2, [5., 10., 15.]),
        (3, [1., 2., 3.]),
        (4, [1.25, 2.5, 3.75]),
        (5, [0.5, 1., 1.5]),
        (6, [25., 50., 75.]),
    ] {
        for v in values {
            cases.push(vec![(id, Value::Float(v))]);
        }
    }
    for id in [7, 8] {
        for color in [
            [0.25, 0.25, 0.25, 1.],
            [0.5, 0.3, 0.65, 1.],
            [0.75, 0.75, 0.75, 1.],
        ] {
            cases.push(vec![(id, Value::Color(color))]);
        }
    }
    for mode in (1..=18).filter(|m| *m != 11) {
        cases.push(vec![(9, Value::Int(mode))]);
    }
    for (v, b) in [(1.25, 10.), (2.5, 15.), (3.75, 5.)] {
        cases.push(vec![(1, Value::Float(v)), (2, Value::Float(b))]);
    }
    assert_eq!(cases.len(), 45);
    for (index, params) in cases.into_iter().enumerate() {
        let inst = instance("CC PS Classic", params);
        for sec in [0.48, 1.44] {
            let p = EffectParams {
                time: bae_model::Time::from_seconds(sec),
                frame_rate: bae_model::FrameRate::FPS_25,
                layer_bounds: rect,
                whole: true,
                ..EffectParams::new(&inst)
            };
            let out = fx.render(&mut target, &p, &input, rect).unwrap();
            target.finish().unwrap();
            compare(&gpu, &out, &format!("case-{index}-{sec}"));
        }
    }
}

fn pattern(rect: IRect) -> Pixels {
    Pixels::new(rect, |x, y| {
        let r = x * 255 / (rect.width() as i32 - 1);
        let g = y * 255 / (rect.height() as i32 - 1);
        let b = ((x / 48 + y / 48) & 1) * 128 + ((x * 13 + y * 71 + x * y) % 128);
        let a = ((x.min(rect.x1 - x - 1).min(y).min(rect.y1 - y - 1) - 48) * 4).clamp(0, 255);
        let alpha = a as f32 / 255.;
        [
            r as f32 / 255. * alpha,
            g as f32 / 255. * alpha,
            b as f32 / 255. * alpha,
            alpha,
        ]
    })
}
