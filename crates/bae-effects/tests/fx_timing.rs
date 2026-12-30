mod common;
use bae_effects::Standalone;
use bae_model::{FrameRate, Time, Value};
use bae_render::{EffectParams, IRect};
use common::*;

use std::time::Instant;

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

#[test]
fn cost() {
    use objc2_metal::MTLDevice;
    let gpu = context().unwrap();
    let mem = || {
        // SAFETY: this reads the allocation counter without retaining any handle.
        unsafe {
            gpu.with_hal_device::<bae_gpu::wgpu::hal::api::Metal, _>(|d| {
                d.raw_device().currentAllocatedSize() as u64
            })
        }
        .unwrap()
    };
    let (name, tier, values): (String, String, Vec<(u32, Value)>) =
        serde_json::from_str(&std::env::var("JOB").unwrap()).unwrap();
    let fx = builtin(&name);
    let inst = instance(&name, values.clone());
    let mut anim = values;
    anim.push((30, Value::Float(37.)));
    let rotated = instance(&name, anim);
    let effect = fx.effect();
    let rate = FrameRate::new(25, 1);
    let rect = IRect::from_size(3840, 2160);
    let input = pattern(rect).upload(&gpu, F16).with_content_key(918);
    let tiny = pattern(IRect::from_size(320, 180)).upload(&gpu, F16);
    gpu.wait_idle().unwrap();
    for (src, frame, measure) in [(&tiny, 35, false), (&input, 36, true), (&input, 37, true)] {
        let moving = frame == 37;
        if moving && name != "APC Vegas" {
            break;
        }
        let inst = if moving { &rotated } else { &inst };
        let suffix = if moving { ".moving" } else { "" };
        let time = rate.frame_to_time(frame);
        let p = EffectParams {
            time,
            comp_time: time,
            layer_out: Time::from_seconds(4.),
            layer_duration: Time::from_seconds(4.),
            frame_rate: rate,
            time_step: rate.frame_duration(),
            layer_bounds: src.rect,
            whole: true,
            ..EffectParams::new(inst)
        };
        let mut t = Standalone::new(gpu.clone(), F16);
        let layers = effect
            .layer_dependencies(&p)
            .into_iter()
            .map(|dep| (dep, src.clone()))
            .collect();
        t.set_effect_inputs(layers, vec![]);
        let before = mem();
        let start = Instant::now();
        let result = fx.render(&mut t, &p, src, src.rect).unwrap();
        let encoded = mem();
        t.finish().unwrap();
        let ms = start.elapsed().as_secs_f64() * 1000.;
        let end = mem();
        if measure {
            println!(
                "FRAME\t{name}\t{tier}{suffix}\t{ms:.6}\t{before}\t{encoded}\t{end}\t{}\t{}",
                t.allocations, t.texels
            );
            assert_eq!(result.texel_size(), [3840, 2160]);
            let raw = bae_gpu::transfer::read_texture(&gpu, &result.texture).unwrap();
            let path = std::env::var("RESULT").unwrap();
            std::fs::write(format!("{path}{suffix}"), raw.data).unwrap();
        }
    }
}
