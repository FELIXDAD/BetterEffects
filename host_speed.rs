//! Not for dev: what the plug-in host costs the CPU. `start`: our packages loaded, as every start does. `shaders`: their
//! shaders read and their loops looked at. `frame`: a frame of 480 of their effects recorded.
use bae_gpu::wgpu;
use bae_model::PrimPath;
use bae_plugin::declarative::create_image;
use bae_plugin::host::{EffectRegistries, PluginDir, PluginHost, Scope};
use bae_plugin::{DeclarativeEffect, DirSource, Package};
use bae_render::{Effect, EffectParams, GpuImage, IRect, RenderEffect, RenderError};
use std::{path::Path, sync::Arc, time::Instant};

fn say(what: &str, mut ms: Vec<f64>) {
    ms.sort_by(f64::total_cmp);
    println!("{what} {:.6} {:.6}", ms[ms.len() / 2], ms[ms.len() / 10]);
}

fn main() {
    let part = std::env::args().nth(1).unwrap_or_default();
    let rounds: usize = std::env::args().nth(2).map_or(300, |n| n.parse().unwrap());
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let (market, own) = (
        root.join("../../plugins/market"),
        root.join("../bae-effects/packages"),
    );
    if part == "start" {
        let mut ms = Vec::new();
        let mut count = 0;
        for _ in 0..rounds {
            let began = Instant::now();
            let mut regs = EffectRegistries::default();
            let mut host = PluginHost::new();
            let dirs = [
                PluginDir::new(&market, Scope::BuiltIn),
                PluginDir::new(&own, Scope::BuiltIn),
            ];
            count = host.load_dirs(&dirs, &mut regs).0.len();
            ms.push(began.elapsed().as_secs_f64() * 1e3);
        }
        assert!(count >= 10, "{count}");
        eprintln!("{count} packages");
        return say("start", ms);
    }
    let mut effects: Vec<Arc<DeclarativeEffect>> = Vec::new();
    for entry in std::fs::read_dir(&market).unwrap() {
        if let Ok(package) = Package::load_builtin(&DirSource::new(entry.unwrap().path())) {
            effects.extend(DeclarativeEffect::from_package(&package));
        }
    }
    eprintln!("{} effects", effects.len());
    if part == "shaders" {
        let mut ms = Vec::new();
        for _ in 0..rounds {
            let began = Instant::now();
            for effect in &effects {
                std::hint::black_box(effect.check_loops());
            }
            ms.push(began.elapsed().as_secs_f64() * 1e3);
        }
        return say("shaders", ms);
    }
    let gpu = bae_gpu::testing::shared_context().expect("a card");
    let format = wgpu::TextureFormat::Rgba16Float;
    let rect = IRect::from_size(16, 16);
    let input = create_image(&gpu, rect, 1.0, format).unwrap();
    let instances: Vec<_> = (0..480)
        .map(|i| {
            let def = effects[i % effects.len()].def();
            let params = def
                .params
                .iter()
                .filter_map(|p| Some((p.id, p.default.clone()?)));
            RenderEffect {
                path: PrimPath::new("/comps/main/layers/a/effects/fx").unwrap(),
                effect: def.match_name.clone(),
                enabled: true,
                params: params.collect(),
            }
        })
        .collect();
    let mut kept: Vec<GpuImage> = Vec::new();
    let mut ms = Vec::new();
    for _ in 0..rounds + 20 {
        let began = Instant::now();
        let mut encoder = gpu.device().create_command_encoder(&Default::default());
        for (i, instance) in instances.iter().enumerate() {
            // (Pictures of an effect are never two at a time the same one.)
            let mut at = 0;
            let mut allocate =
                |rect: IRect, s: f64, f: wgpu::TextureFormat, _| -> Result<GpuImage, RenderError> {
                    let fits = |k: &GpuImage| k.rect == rect && k.texture.format() == f;
                    while at < kept.len() && !fits(&kept[at]) {
                        at += 1;
                    }
                    if at == kept.len() {
                        kept.push(create_image(&gpu, rect, s, f)?);
                    }
                    at += 1;
                    Ok(kept[at - 1].clone())
                };
            effects[i % effects.len()]
                .render_with(
                    &gpu,
                    &mut encoder,
                    format,
                    &mut allocate,
                    &EffectParams::new(instance),
                    &input,
                    rect,
                )
                .unwrap();
        }
        let commands = encoder.finish();
        gpu.flush_writes();
        ms.push(began.elapsed().as_secs_f64() * 1e3);
        gpu.queue().submit([commands]);
        gpu.device()
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
    }
    say("frame", ms.split_off(20));
}
