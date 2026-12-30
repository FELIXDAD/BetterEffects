mod common;
use bae_effects::{Standalone, builtins};
use bae_model::{FrameRate, Time, Value};
use bae_render::{EffectParams, IRect};
use common::*;
use std::io::Write;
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
fn inventory() {
    let v: Vec<_> = builtins()
        .iter()
        .map(|b| {
            serde_json::json!({
                "def":b.registered_def(),"zh":b.info.name_zh,"obsolete":b.info.obsolete,
                "preset":bae_effects::is_preset_control(&b.info.match_name),
            })
        })
        .collect();
    std::fs::write("catalog.json", serde_json::to_vec(&v).unwrap()).unwrap();
}

#[test]
fn survey() {
    let jobs: Vec<(String, String, Vec<(u32, Value)>)> =
        serde_json::from_slice(&std::fs::read(std::env::var("JOBS").unwrap()).unwrap()).unwrap();
    let gpu = context().expect("GPU required");
    println!(
        "Backend {:?}, device type {:?}",
        gpu.adapter_info().backend,
        gpu.adapter_info().device_type
    );
    let rect = IRect::from_size(3840, 2160);
    let small = IRect::from_size(320, 180);
    let input = pattern(rect).upload(&gpu, F16);
    let tiny = pattern(small).upload(&gpu, F16);
    let rate = FrameRate::new(25, 1);
    gpu.wait_idle().unwrap();
    for (name, tier, values) in jobs {
        println!("BEGIN\t{name}\t{tier}");
        std::io::stdout().flush().unwrap();
        let Some(fx) = bae_effects::get(&name) else {
            println!("MISSING\t{name}\t{tier}");
            continue;
        };
        let inst = instance(&name, values);
        let effect = fx.effect();
        for (src, frame, measure) in [(&tiny, 35, false), (&input, 36, true)] {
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
                ..EffectParams::new(&inst)
            };
            let mut t = Standalone::new(gpu.clone(), F16);
            let layers: Vec<_> = effect
                .layer_dependencies(&p)
                .into_iter()
                .map(|dep| (dep, src.clone()))
                .collect();
            let count = layers.len();
            t.set_effect_inputs(layers, vec![]);
            let start = Instant::now();
            let result = fx.render(&mut t, &p, src, src.rect);
            t.finish().unwrap();
            let ms = start.elapsed().as_secs_f64() * 1000.;
            match result {
                Ok(img) if measure => println!(
                    "ROW\t{name}\t{tier}\t{ms:.6}\t{}\t{}\t{count}\t{:?}",
                    t.allocations,
                    t.texels,
                    img.texel_size()
                ),
                Ok(_) => {}
                Err(e) => println!("ERR\t{name}\t{tier}\t{measure}\t{e}"),
            }
            std::io::stdout().flush().unwrap();
        }
    }
}
