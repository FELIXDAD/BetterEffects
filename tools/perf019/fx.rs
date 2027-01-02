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
fn gpu_pair() {
    let gpu = context().expect("required GPU");
    let rate = FrameRate::new(25,1);
    let version = std::env::var("LABEL").unwrap();
    let dir = std::path::PathBuf::from(std::env::var_os("RUNNER_TEMP").unwrap());
    println!("ADAPTER {:?}",gpu.adapter_info());
    let (w,h) = if cfg!(target_os="macos") { (3840,2160) } else { (1280,720) };
    let warm = pattern(IRect::from_size(320,180)).upload(&gpu,F16);
    let input = pattern(IRect::from_size(w,h)).upload(&gpu,F16).with_content_key(918);
    let white = Pixels::new(IRect::from_size(w,h), |_,_| [1.;4]).upload(&gpu,F16);
    let mut total_diff = 0;
    for (id, name, args) in [
        ("key","ADBE KeyCleaner",vec![]),
        ("matte","ADBE RefineMatte",vec![]),
        ("vegas","APC Vegas",vec![]),
        ("blur","Mettle SkyBox Blur",vec![(2,Value::Float(25.))]),
        ("glow","Mettle SkyBox Glow",vec![]),
        ("full","Mettle SkyBox Glow",vec![]),
    ] {
        let fx=builtin(name);
        let effect=fx.effect();
        let image=if id=="full" {&white} else {&input};
        for frame in 0..=3 {
            let src=if frame==0 {&warm} else {image};
            let mut values=args.clone();
            if id=="vegas" { values.push((30,Value::Float(37.*frame as f64))); }
            let inst=instance(name, values);
            let time=rate.frame_to_time(frame);
            let p=EffectParams {time,comp_time:time,layer_out:Time::from_seconds(4.),
              layer_duration:Time::from_seconds(4.),frame_rate:rate,time_step:rate.frame_duration(),
              layer_bounds:src.rect,whole:true,..EffectParams::new(&inst)};
            let mut t=Standalone::new(gpu.clone(),F16);
            t.set_effect_inputs(effect.layer_dependencies(&p).into_iter().map(|d|(d,src.clone())).collect(),vec![]);
            gpu.wait_idle().unwrap();
            let start=Instant::now();
            let out=fx.render(&mut t,&p,src,src.rect).unwrap();
            t.finish().unwrap();
            let ms=start.elapsed().as_secs_f64()*1000.;
            if frame==0 {continue;}
            let raw=bae_gpu::transfer::read_texture(&gpu,&out.texture).unwrap().data;
            let file=dir.join(format!("fx-{id}-{frame}.raw"));
            let mut diff=0;
            if version=="base" { std::fs::write(&file,&raw).unwrap(); }
            else {
                let reference=std::fs::read(&file).unwrap();
                assert_eq!(reference.len(),raw.len());
                diff=reference.chunks_exact(8).zip(raw.chunks_exact(8)).filter(|(a,b)|a!=b).count();
                total_diff+=diff;
            }
            println!("FX {id} {w} {h} {frame} {ms:.4} {} {} {diff}",t.allocations,raw.len());
        }
    }
    assert_eq!(total_diff,0);
}
