#![allow(unused_imports)]
use std::sync::Arc;

use bae_gpu::{GpuContext, wgpu};
use bae_model::{BezierPath, EffectDef, FrameRate, PrimPath, Time, Value};
use bae_render::fixture::{SceneBuilder, ellipse_path, rect_path};
use bae_render::mask::feather_sigma;
use bae_render::{
    AnimEvaluator, CompEvaluator, Effect, EffectParams, EncodeContext, GpuImage, IRect,
    LayerContent, MaskMode, OutputAlpha, RenderComp, RenderEffect, RenderError, RenderLayer,
    RenderMask, RenderRequest, Renderer, Resolution, TrackMatte, TrackMatteMode,
};
use glam::{DAffine2, DVec2};

fn gpu() -> Option<Arc<GpuContext>> {
    bae_gpu::testing::shared_context()
}

fn p(s: &str) -> PrimPath {
    PrimPath::new(s).unwrap()
}

/// A white solid of `size` with its top-left corner at `at`.
fn solid(name: &str, size: [u32; 2], at: [f64; 2]) -> RenderLayer {
    let mut l = RenderLayer::new(
        p(&format!("/comps/main/layers/{name}")),
        LayerContent::Solid {
            color: [1.0, 1.0, 1.0, 1.0],
            width: size[0],
            height: size[1],
        },
    );
    l.transform = DAffine2::from_translation(DVec2::new(at[0], at[1]));
    l
}

fn mask(mode: MaskMode, shape: BezierPath) -> RenderMask {
    RenderMask {
        path: p("/comps/main/layers/l/masks/m"),
        shape,
        mode,
        inverted: false,
        opacity: 1.0,
        feather: [0.0, 0.0],
        expansion: 0.0,
        linear_falloff: false,
        motion: Vec::new(),
    }
}

const MODES: [MaskMode; 6] = [
    MaskMode::Add,
    MaskMode::Subtract,
    MaskMode::Intersect,
    MaskMode::Lighten,
    MaskMode::Darken,
    MaskMode::Difference,
];
fn uncached(gpu: &Arc<GpuContext>) -> Renderer {
    Renderer::with_config(
        gpu.clone(),
        bae_render::RendererConfig {
            frame_cache_bytes: 0,
            layer_cache: false,
            ..Default::default()
        },
    )
}

/// Renders `comp` and reads the working image back bit for bit.
fn texels(r: &mut Renderer, comp: &RenderComp) -> (Vec<[u32; 4]>, bae_render::FrameStats) {
    let frame = r.render_frame(comp, &RenderRequest::default()).unwrap();
    let pixels = bae_render::testing::read_pixels(r.gpu(), &frame.image).unwrap();
    (
        pixels.iter().map(|p| p.map(f32::to_bits)).collect(),
        frame.stats,
    )
}

/// Twelve layers, each with a feathered ellipse mask (every other one also a
/// rectangle in another mode), moved by `offset`.
fn masked_layers(offset: [f64; 2]) -> RenderComp {
    let mut comp = RenderComp::new(p("/comps/main"), 260, 200);
    comp.layers = (0..12)
        .map(|i| {
            let x = f64::from(i % 4) * 60.0 + offset[0];
            let y = f64::from(i / 4) * 60.0 + offset[1];
            let mut l = solid(&format!("l{i}"), [60, 60], [x, y]);
            let mut a = mask(MaskMode::Add, ellipse_path(5.0, 8.0, 55.0, 52.0));
            a.feather = [f64::from(i) as f32 * 3.0 + 2.0, 6.0];
            a.expansion = if i % 3 == 2 { -4.0 } else { 0.0 };
            l.masks.push(a);
            if i % 2 == 0 {
                let mut b = mask(MODES[i as usize % 6], rect_path(20.0, 20.0, 40.0, 40.0));
                b.opacity = 0.7;
                l.masks.push(b);
            }
            l
        })
        .collect();
    comp
}

use bae_render::testing::with_frame_budget;
use std::hint::black_box;
use std::io::Write;
use std::time::Instant;
fn main() {
    let device = gpu().expect("GPU required to measure masks");
    let dump = std::env::args().nth(1).is_some();
    let mut out = std::io::stdout().lock();
    let scenes = [0.0, 1.0, 2.0, 3.0].map(|extra| {
        let mut comp = masked_layers([3.5, 1.25]);
        for layer in &mut comp.layers {
            layer.masks[0].expansion += extra;
        }
        comp
    });
    let count = if cfg!(debug_assertions) { 2 } else { 24 };
    for split in [false, true] {
        let mut r = uncached(&device);
        let mut frame = |i: usize| {
            let draw = || texels(&mut r, &scenes[i % scenes.len()]);
            let (pixels, stats) = if split {
                with_frame_budget(0, draw)
            } else {
                let mut draw = draw;
                draw()
            };
            assert_eq!(stats.mask_bytes_kept == 0, split);
            assert!(stats.masks_drawn > 0);
            black_box(pixels)
        };
        for i in 0..4 {
            let pixels = frame(i);
            if dump {
                for p in pixels {
                    for channel in p {
                        out.write_all(&channel.to_le_bytes()).unwrap();
                    }
                }
            }
        }
        if dump {
            continue;
        }
        let t = Instant::now();
        for i in 0..count {
            frame(i);
        }
        let name = if split { "parts" } else { "whole" };
        writeln!(out, "{name} {}", t.elapsed().as_nanos() / count as u128).unwrap();
    }
}
