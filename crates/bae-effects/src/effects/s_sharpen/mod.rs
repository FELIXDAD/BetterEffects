//! Clean-room GPU stand-in for Sapphire `S_Sharpen`: an independent multi-scale
//! edge-preserving sharpening and fast separable unsharp-mask implementation
//! calibrated against the plug-in's public controls (`docs/effects/s-sharpen.md`
//! has the measurements).
//!
//! Modes handled by the plug-in alone (layer/path mattes, non-empty Mocha data,
//! `Show Mocha Only`, unrecognized menu choices, or unknown non-default
//! parameters) are checked in [`controls`]: an effect that uses any of them
//! falls back to the plug-in from its first frame to its last.

use std::sync::Arc;

use bae_gpu::wgpu;
use bae_model::{EffectDef, Value};
use bae_render::effect::ParameterKeys;
use bae_render::{
    Effect, EffectParams, EncodeContext, GpuImage, IRect, ImageAlpha, RenderEffect, RenderError,
    Store,
};

use crate::effects::image_grid;
use crate::gpu::{
    self, Binding, Kernel, KernelKey, KernelSource, Resource, Runtime, UniformWriter,
};
use crate::target::{EffectTarget, TargetEffect, in_texel_space};

mod controls;

use controls::{Control, Controls, OPACITY_NORMAL, QUALITY_BEST, QUALITY_FAST};

/// Built-in effect identifier for BAE's GPU `S_Sharpen` stand-in.
pub const ID: &str = "bae.effects/s-sharpen";

const WGSL: bae_gpu::Wgsl = crate::wgsl!("s_sharpen.wgsl");
const UNIFORM: u32 = 192;
const MAX_SMALL_HALO: i32 = 18;
const MAX_LOCAL_HALO: i32 = 29;
const DT_TILE_SMALL: u32 = 52;
const DT_TILE_MED: u32 = 44;
const FAST_MAX_HALO: i32 = 66;
const FAST_TILE: u32 = 256;
const INV_SQRT_15: f64 = 0.258_198_889_747_161_1;
const INV_SQRT_63: f64 = 0.125_988_157_669_742_42;
const SCALE_MULTS: [f64; 4] = [0.5, 1.0, 2.0, 4.0];

/// Sapphire `S_Sharpen` as BAE draws it: in the registry ([`ID`]) for no
/// plug-in, and for an installed one ([`Effect::stand_in`]) with its controls.
#[derive(Debug)]
pub struct SSharpen(Arc<Sharpen>);

#[derive(Debug)]
struct Sharpen {
    def: EffectDef,
    controls: Option<Controls>,
}

impl Default for SSharpen {
    fn default() -> Self {
        Self::with(None)
    }
}

impl SSharpen {
    fn with(controls: Option<Controls>) -> Self {
        let def = EffectDef {
            match_name: ID.to_owned(),
            name: "S_Sharpen".to_owned(),
            category: String::new(),
            plugin: None,
            params: Vec::new(),
            thread_safe: true,
            gpu: true,
        };
        Self(Arc::new(Sharpen { def, controls }))
    }

    /// Stand-in for an installed Sapphire `S_Sharpen` effect definition.
    pub fn of(plugin: &EffectDef) -> Option<Self> {
        Some(Self::with(Some(Controls::of(plugin)?)))
    }
}

#[derive(Clone, Copy, Debug)]
struct Look {
    quality: i64,
    amp: f64,
    edge_threshold: f64,
    small_detail_size: f64,
    scales: [f32; 4],
    width: f64,
    luma: f32,
    chroma: f32,
    red: f32,
    green: f32,
    blue: f32,
    opacity: i64,
    scale: f64,
    store: Store,
}

impl Look {
    fn split_yc(&self) -> bool {
        (self.luma - 1.0).abs() > 1e-6 || (self.chroma - 1.0).abs() > 1e-6
    }

    fn effective_sds(&self) -> f64 {
        (self.small_detail_size * self.scale).max(0.0)
    }

    fn fast_radii(&self) -> [i32; 3] {
        let total = (self.width * self.scale).max(0.0).round() as i32;
        let base = total / 3;
        let rem = total - 3 * base;
        [base, base + i32::from(rem >= 2), base + i32::from(rem >= 1)]
    }

    fn best_n2_halo(&self, sigma: f64) -> i32 {
        let r0 = 6.0 * sigma * INV_SQRT_15;
        let r1 = 3.0 * sigma * INV_SQRT_15;
        r0.ceil() as i32 + r1.ceil() as i32
    }

    fn best_scale_radii(&self, k: usize) -> [f64; 3] {
        let sigma = self.effective_sds() * SCALE_MULTS[k];
        [
            12.0 * sigma * INV_SQRT_63,
            6.0 * sigma * INV_SQRT_63,
            3.0 * sigma * INV_SQRT_63,
        ]
    }

    fn best_max_halo(&self) -> i32 {
        let r = self.best_scale_radii(3);
        r[0].ceil() as i32 + r[1].ceil() as i32 + r[2].ceil() as i32
    }

    fn is_rgb_identity(&self) -> bool {
        if self.quality == QUALITY_FAST {
            let [r0, r1, r2] = self.fast_radii();
            r0 + r1 + r2 <= 0 || self.amp.abs() < 1e-9
        } else {
            self.edge_threshold <= 0.0 || self.effective_sds() <= 0.0
        }
    }

    fn spatial_margin(&self) -> i32 {
        if self.is_rgb_identity() {
            return 0;
        }
        if self.quality == QUALITY_FAST {
            let [r0, r1, r2] = self.fast_radii();
            r0 + r1 + r2
        } else {
            let sds = self.effective_sds();
            let h_full3 = self.best_n2_halo(sds * SCALE_MULTS[3]);
            if h_full3 <= MAX_LOCAL_HALO {
                return h_full3;
            }
            let h_full1 = self.best_n2_halo(sds * SCALE_MULTS[1]);
            let h_half3 = self.best_n2_halo(sds * SCALE_MULTS[3] * 0.5);
            if h_full1 <= MAX_LOCAL_HALO && h_half3 <= MAX_LOCAL_HALO {
                return h_full1.max((h_half3 + 2) * 2);
            }
            self.best_max_halo()
        }
    }
}

impl Sharpen {
    fn look(&self, params: &EffectParams<'_>) -> Look {
        use Control as C;
        let controls = self.controls.as_ref();
        let value = |c| controls.and_then(|all| all.value(c, |id| params.value(id)));
        let number = |c, default: f64| match value(c) {
            Some(Value::Float(v)) => *v,
            Some(Value::Int(v)) => *v as f64,
            Some(Value::Bool(b)) => f64::from(u8::from(*b)),
            _ => default,
        };
        let choice = |c, default: i64| {
            controls
                .and_then(|all| all.choice(c, |id| params.value(id)))
                .unwrap_or(default)
        };

        Look {
            quality: choice(C::Quality, QUALITY_BEST),
            amp: number(C::SharpenAmp, 1.0),
            edge_threshold: number(C::EdgeThreshold, 0.15).max(0.0),
            small_detail_size: number(C::SmallDetailSize, 2.4).max(0.0),
            scales: [
                number(C::ScaleTiny, 3.0) as f32,
                number(C::ScaleSmall, 1.5) as f32,
                number(C::ScaleMedium, 1.0) as f32,
                number(C::ScaleLarge, 2.0) as f32,
            ],
            width: number(C::SharpenWidth, 26.88).max(0.0),
            luma: number(C::SharpenLuma, 1.0) as f32,
            chroma: number(C::SharpenChroma, 1.0) as f32,
            red: number(C::SharpenRed, 1.0) as f32,
            green: number(C::SharpenGreen, 1.0) as f32,
            blue: number(C::SharpenBlue, 1.0) as f32,
            opacity: choice(C::Opacity, OPACITY_NORMAL),
            scale: params.scale,
            store: params.store(),
        }
    }
}

struct Passes<'a> {
    rt: &'a Runtime,
    format: wgpu::TextureFormat,
}

impl Passes<'_> {
    fn kernel_spec(
        &self,
        entry: &'static str,
        workgroup: [u32; 3],
        bindings: Vec<(u32, Binding)>,
        split_yc: bool,
        small_tile: bool,
    ) -> Result<Arc<Kernel>, RenderError> {
        let key = KernelKey {
            owner: Arc::from(ID),
            entry: Arc::from(entry),
            variant: gpu::hash_key(&(self.format, split_yc, small_tile)),
        };
        self.rt.kernel(&key, || {
            let format = crate::blur::format_name(self.format)?;
            let (dt_tile, dt_stride) = if small_tile { (52, 88) } else { (44, 102) };
            let dt_slots = dt_stride * 4;
            Ok(KernelSource {
                label: "bae.effects.s_sharpen",
                wgsl: [crate::common::STORED, WGSL]
                    .concat()
                    .replace("WORKING_FORMAT", format)
                    .replace("SPLIT_YC_VAL", if split_yc { "true" } else { "false" })
                    .replace("DT_TILE_VAL", &dt_tile.to_string())
                    .replace("DT_STRIDE_VAL", &dt_stride.to_string())
                    .replace("DT_SLOTS_VAL", &dt_slots.to_string()),
                entry,
                bindings,
                workgroup,
            })
        })
    }

    fn kernel(
        &self,
        entry: &'static str,
        workgroup: [u32; 3],
        bindings: Vec<(u32, Binding)>,
    ) -> Result<Arc<Kernel>, RenderError> {
        self.kernel_spec(entry, workgroup, bindings, false, true)
    }

    fn opacity_only(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel(
            "opacity_only",
            [8, 8, 1],
            vec![
                (0, Binding::Uniform(UNIFORM)),
                (1, Binding::Texture),
                (10, Binding::Storage(self.format)),
            ],
        )
    }

    fn downsample_work_2x2(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel(
            "downsample_work_2x2",
            [8, 8, 1],
            vec![
                (0, Binding::Uniform(UNIFORM)),
                (1, Binding::Texture),
                (11, Binding::Storage(wgpu::TextureFormat::Rgba16Float)),
            ],
        )
    }

    fn dt_h_2(&self, split_yc: bool, small_tile: bool) -> Result<Arc<Kernel>, RenderError> {
        let f16 = wgpu::TextureFormat::Rgba16Float;
        let tw = if small_tile {
            DT_TILE_SMALL
        } else {
            DT_TILE_MED
        };
        self.kernel_spec(
            "dt_h_2",
            [tw, 4, 1],
            vec![
                (0, Binding::Uniform(UNIFORM)),
                (1, Binding::Texture),
                (6, Binding::Texture),
                (11, Binding::Storage(f16)),
                (12, Binding::Storage(f16)),
            ],
            split_yc,
            small_tile,
        )
    }

    fn dt_v_2(&self, split_yc: bool, small_tile: bool) -> Result<Arc<Kernel>, RenderError> {
        let f16 = wgpu::TextureFormat::Rgba16Float;
        let tw = if small_tile {
            DT_TILE_SMALL
        } else {
            DT_TILE_MED
        };
        self.kernel_spec(
            "dt_v_2",
            [4, tw, 1],
            vec![
                (0, Binding::Uniform(UNIFORM)),
                (1, Binding::Texture),
                (2, Binding::Texture),
                (3, Binding::Texture),
                (6, Binding::Texture),
                (11, Binding::Storage(f16)),
                (12, Binding::Storage(f16)),
            ],
            split_yc,
            small_tile,
        )
    }

    fn dt_v_2_combine(&self, split_yc: bool, small_tile: bool) -> Result<Arc<Kernel>, RenderError> {
        let tw = if small_tile {
            DT_TILE_SMALL
        } else {
            DT_TILE_MED
        };
        self.kernel_spec(
            "dt_v_2_combine",
            [4, tw, 1],
            vec![
                (0, Binding::Uniform(UNIFORM)),
                (1, Binding::Texture),
                (2, Binding::Texture),
                (3, Binding::Texture),
                (4, Binding::Texture),
                (5, Binding::Texture),
                (6, Binding::Texture),
                (10, Binding::Storage(self.format)),
            ],
            split_yc,
            small_tile,
        )
    }

    fn prep_work(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel(
            "prep_work",
            [8, 8, 1],
            vec![
                (0, Binding::Uniform(UNIFORM)),
                (1, Binding::Texture),
                (10, Binding::Storage(self.format)),
            ],
        )
    }

    fn dt_1d_general(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel(
            "dt_1d_general",
            [8, 8, 1],
            vec![
                (0, Binding::Uniform(UNIFORM)),
                (2, Binding::Texture),
                (3, Binding::Texture),
                (10, Binding::Storage(self.format)),
            ],
        )
    }

    fn dt_combine_general(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel(
            "dt_combine_general",
            [8, 8, 1],
            vec![
                (0, Binding::Uniform(UNIFORM)),
                (1, Binding::Texture),
                (2, Binding::Texture),
                (3, Binding::Texture),
                (4, Binding::Texture),
                (5, Binding::Texture),
                (6, Binding::Texture),
                (10, Binding::Storage(self.format)),
            ],
        )
    }

    fn fast_h_tiled(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel(
            "fast_h_tiled",
            [FAST_TILE, 1, 1],
            vec![
                (0, Binding::Uniform(UNIFORM)),
                (1, Binding::Texture),
                (10, Binding::Storage(self.format)),
            ],
        )
    }

    fn fast_v_combine_tiled(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel(
            "fast_v_combine_tiled",
            [1, FAST_TILE, 1],
            vec![
                (0, Binding::Uniform(UNIFORM)),
                (1, Binding::Texture),
                (2, Binding::Texture),
                (10, Binding::Storage(self.format)),
            ],
        )
    }

    fn prep_fast_rgb(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel(
            "prep_fast_rgb",
            [8, 8, 1],
            vec![
                (0, Binding::Uniform(UNIFORM)),
                (1, Binding::Texture),
                (10, Binding::Storage(self.format)),
            ],
        )
    }

    fn fast_box_1d(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel(
            "fast_box_1d",
            [8, 8, 1],
            vec![
                (0, Binding::Uniform(UNIFORM)),
                (2, Binding::Texture),
                (10, Binding::Storage(self.format)),
            ],
        )
    }

    fn fast_box_v_combine(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel(
            "fast_box_v_combine",
            [8, 8, 1],
            vec![
                (0, Binding::Uniform(UNIFORM)),
                (1, Binding::Texture),
                (2, Binding::Texture),
                (10, Binding::Storage(self.format)),
            ],
        )
    }
}

/// Compiles the `S_Sharpen` compute pipelines ahead of their first use.
#[allow(dead_code)] // Wired into project_warmup during integration.
pub(crate) fn prewarm(rt: &Runtime, format: wgpu::TextureFormat) -> Result<(), RenderError> {
    let passes = Passes { rt, format };
    passes.opacity_only()?;
    passes.downsample_work_2x2()?;
    for split_yc in [false, true] {
        for small_tile in [true, false] {
            passes.dt_h_2(split_yc, small_tile)?;
            passes.dt_v_2(split_yc, small_tile)?;
            passes.dt_v_2_combine(split_yc, small_tile)?;
        }
    }
    passes.prep_work()?;
    passes.dt_1d_general()?;
    passes.dt_combine_general()?;
    passes.fast_h_tiled()?;
    passes.fast_v_combine_tiled()?;
    passes.prep_fast_rgb()?;
    passes.fast_box_1d()?;
    passes.fast_box_v_combine()?;
    Ok(())
}

fn rect_xywh(r: IRect) -> [i32; 4] {
    [r.x0, r.y0, r.width() as i32, r.height() as i32]
}

fn rect_xyxy(r: IRect) -> [i32; 4] {
    [r.x0, r.y0, r.x1, r.y1]
}

fn inflate_xy(r: IRect, dx: i32, dy: i32, bounds: IRect) -> IRect {
    IRect::new(r.x0 - dx, r.y0 - dy, r.x1 + dx, r.y1 + dy).intersect(&bounds)
}

fn alpha_mode(alpha: ImageAlpha) -> u32 {
    match alpha {
        ImageAlpha::Premultiplied => 0,
        ImageAlpha::Straight => 1,
        ImageAlpha::Opaque => 2,
    }
}

fn base_uniform(
    dst: IRect,
    src: IRect,
    origin: [u32; 2],
    alpha: ImageAlpha,
    bounds: IRect,
    look: &Look,
) -> UniformWriter {
    let split = look.split_yc();
    let sds = look.effective_sds();
    let et = look.edge_threshold.max(1e-12);
    let ratios = [
        (sds * SCALE_MULTS[0] / et) as f32,
        (sds * SCALE_MULTS[1] / et) as f32,
        (sds * SCALE_MULTS[2] / et) as f32,
        (sds * SCALE_MULTS[3] / et) as f32,
    ];
    let chan = if look.quality == QUALITY_FAST {
        [look.red, look.green, look.blue, 0.0]
    } else if split {
        [look.chroma, look.chroma, look.chroma, look.luma]
    } else {
        [look.red, look.green, look.blue, 1.0]
    };

    let mut w = UniformWriter::with_size(UNIFORM as usize);
    w.i32s(0, &rect_xywh(dst))
        .i32s(16, &rect_xywh(src))
        .u32(32, origin[0])
        .u32(36, origin[1])
        .u32(40, alpha_mode(alpha))
        .u32(44, look.store as u32)
        .u32(48, look.opacity as u32)
        .u32(52, u32::from(split))
        .i32s(64, &rect_xyxy(bounds))
        .f32s(96, &ratios)
        .f32s(112, &[et as f32, look.amp as f32, look.luma, look.chroma])
        .f32s(128, &look.scales)
        .f32s(144, &chan);
    w
}

fn render_opacity_only(
    target: &mut dyn EffectTarget,
    rt: &Runtime,
    passes: &Passes<'_>,
    look: &Look,
    input: &GpuImage,
    out_rect: IRect,
) -> Result<GpuImage, RenderError> {
    let out = target.allocate(out_rect, 1.0)?;
    let w = base_uniform(
        out_rect,
        input.rect,
        input.origin,
        input.alpha,
        out_rect,
        look,
    );
    let offset = gpu::push_uniform(rt, &w);
    let k = passes.opacity_only()?;
    let g = rt.bind_group(
        &k,
        &[
            Resource::Uniform,
            Resource::View(&input.view),
            Resource::View(&out.view),
        ],
    );
    gpu::dispatch(target.compute_pass(), &k, &g, &[offset], out_rect.size());
    Ok(out)
}

fn render_best(
    target: &mut dyn EffectTarget,
    rt: &Runtime,
    passes: &Passes<'_>,
    look: &Look,
    layer_box: IRect,
    input: &GpuImage,
    out_rect: IRect,
) -> Result<GpuImage, RenderError> {
    let valid = layer_box.intersect(&input.rect);
    let sds = look.effective_sds();
    let et = look.edge_threshold.max(1e-12);
    let f16 = wgpu::TextureFormat::Rgba16Float;

    let sig0 = sds * SCALE_MULTS[0];
    let sig1 = sds * SCALE_MULTS[1];
    let sig2 = sds * SCALE_MULTS[2];
    let sig3 = sds * SCALE_MULTS[3];
    let h_full1 = look.best_n2_halo(sig1);
    let h_full3 = look.best_n2_halo(sig3);
    let h_half3 = look.best_n2_halo(sig3 * 0.5);

    let split_yc = look.split_yc();

    // Path A: all 4 bands fit in full-res small-tile 64x4 / 4x64 local tiles (halo <= 18).
    if h_full3 <= MAX_SMALL_HALO {
        let kh = passes.dt_h_2(split_yc, true)?;
        let kv = passes.dt_v_2(split_yc, true)?;
        let kvc = passes.dt_v_2_combine(split_yc, true)?;
        let kh34 = kh.clone();
        let kv34 = kv;
        let kh12 = kh;

        // Bands 2 & 3 (Medium + Large) full-res -> b3, b4
        let need_h34 = inflate_xy(out_rect, 0, h_full3, valid);
        let h2 = target.allocate_format(need_h34, 1.0, f16)?;
        let h3 = target.allocate_format(need_h34, 1.0, f16)?;
        let mut wh34 = base_uniform(need_h34, input.rect, input.origin, input.alpha, valid, look);
        wh34.u32(56, h_full3 as u32).u32(60, 0).f32s(
            96,
            &[
                sig2 as f32,
                (sig2 / et) as f32,
                sig3 as f32,
                (sig3 / et) as f32,
            ],
        );
        let off = gpu::push_uniform(rt, &wh34);
        let g = rt.bind_group(
            &kh34,
            &[
                Resource::Uniform,
                Resource::View(&input.view),
                Resource::View(&input.view),
                Resource::View(&h2.view),
                Resource::View(&h3.view),
            ],
        );
        gpu::dispatch(target.compute_pass(), &kh34, &g, &[off], need_h34.size());

        let b3 = target.allocate_format(out_rect, 1.0, f16)?;
        let b4 = target.allocate_format(out_rect, 1.0, f16)?;
        let mut wv34 = base_uniform(out_rect, input.rect, input.origin, input.alpha, valid, look);
        wv34.u32(56, h_full3 as u32)
            .u32(60, 0)
            .i32s(80, &rect_xywh(need_h34))
            .f32s(
                96,
                &[
                    sig2 as f32,
                    (sig2 / et) as f32,
                    sig3 as f32,
                    (sig3 / et) as f32,
                ],
            );
        let off = gpu::push_uniform(rt, &wv34);
        let g = rt.bind_group(
            &kv34,
            &[
                Resource::Uniform,
                Resource::View(&input.view),
                Resource::View(&h2.view),
                Resource::View(&h3.view),
                Resource::View(&input.view),
                Resource::View(&b3.view),
                Resource::View(&b4.view),
            ],
        );
        gpu::dispatch(target.compute_pass(), &kv34, &g, &[off], out_rect.size());

        // Bands 0 & 1 (Tiny + Small) full-res + fused combine -> out
        let need_h12 = inflate_xy(out_rect, 0, h_full1, valid);
        let h0 = target.allocate_format(need_h12, 1.0, f16)?;
        let h1 = target.allocate_format(need_h12, 1.0, f16)?;
        let mut wh12 = base_uniform(need_h12, input.rect, input.origin, input.alpha, valid, look);
        wh12.u32(56, h_full1 as u32).u32(60, 0).f32s(
            96,
            &[
                sig0 as f32,
                (sig0 / et) as f32,
                sig1 as f32,
                (sig1 / et) as f32,
            ],
        );
        let off = gpu::push_uniform(rt, &wh12);
        let g = rt.bind_group(
            &kh12,
            &[
                Resource::Uniform,
                Resource::View(&input.view),
                Resource::View(&input.view),
                Resource::View(&h0.view),
                Resource::View(&h1.view),
            ],
        );
        gpu::dispatch(target.compute_pass(), &kh12, &g, &[off], need_h12.size());

        let out = target.allocate(out_rect, 1.0)?;
        let mut wvc = base_uniform(out_rect, input.rect, input.origin, input.alpha, valid, look);
        wvc.u32(56, h_full1 as u32)
            .u32(60, 0)
            .i32s(80, &rect_xywh(need_h12))
            .f32s(
                96,
                &[
                    sig0 as f32,
                    (sig0 / et) as f32,
                    sig1 as f32,
                    (sig1 / et) as f32,
                ],
            );
        let off = gpu::push_uniform(rt, &wvc);
        let g = rt.bind_group(
            &kvc,
            &[
                Resource::Uniform,
                Resource::View(&input.view),
                Resource::View(&h0.view),
                Resource::View(&h1.view),
                Resource::View(&b3.view),
                Resource::View(&b4.view),
                Resource::View(&input.view),
                Resource::View(&out.view),
            ],
        );
        gpu::dispatch(target.compute_pass(), &kvc, &g, &[off], out_rect.size());
        return Ok(out);
    }

    // Path B: B_1 + B_2 full-res, B_3 + B_4 layer-anchored half-res + 4-tap JBU.
    if h_full1 <= MAX_LOCAL_HALO
        && h_half3 <= MAX_LOCAL_HALO
        && layer_box.width() >= 4
        && layer_box.height() >= 4
    {
        let full_hw = layer_box.width().div_ceil(2) as i32;
        let full_hh = layer_box.height().div_ceil(2) as i32;
        let full_half = IRect::new(0, 0, full_hw, full_hh);

        let lo_hx = ((out_rect.x0 - layer_box.x0).div_euclid(2) - 1).clamp(0, full_hw - 1);
        let lo_hy = ((out_rect.y0 - layer_box.y0).div_euclid(2) - 1).clamp(0, full_hh - 1);
        let hi_hx = ((out_rect.x1 - 1 - layer_box.x0).div_euclid(2) + 2).clamp(lo_hx + 1, full_hw);
        let hi_hy = ((out_rect.y1 - 1 - layer_box.y0).div_euclid(2) + 2).clamp(lo_hy + 1, full_hh);
        let need_b_half = IRect::new(lo_hx, lo_hy, hi_hx, hi_hy);
        let need_h_half = inflate_xy(need_b_half, 0, h_half3, full_half);
        let work_half_rect = inflate_xy(need_b_half, h_half3, h_half3, full_half);

        // Downsample layer-anchored 2x2 into work_half.
        let work_half = target.allocate_format(work_half_rect, 1.0, f16)?;
        let mut wd = base_uniform(
            work_half_rect,
            input.rect,
            input.origin,
            input.alpha,
            valid,
            look,
        );
        wd.i32s(
            176,
            &[
                layer_box.x0,
                layer_box.y0,
                work_half_rect.x0,
                work_half_rect.y0,
            ],
        );
        let off = gpu::push_uniform(rt, &wd);
        let kd = passes.downsample_work_2x2()?;
        let gd = rt.bind_group(
            &kd,
            &[
                Resource::Uniform,
                Resource::View(&input.view),
                Resource::View(&work_half.view),
            ],
        );
        gpu::dispatch(
            target.compute_pass(),
            &kd,
            &gd,
            &[off],
            work_half_rect.size(),
        );

        let small_half = h_half3 <= MAX_SMALL_HALO;
        let small_12 = h_full1 <= MAX_SMALL_HALO;
        let kh_half = passes.dt_h_2(split_yc, small_half)?;
        let kv_half = passes.dt_v_2(split_yc, small_half)?;
        let kh12 = passes.dt_h_2(split_yc, small_12)?;
        let kvc = passes.dt_v_2_combine(split_yc, small_12)?;

        let s2h = sig2 * 0.5;
        let s3h = sig3 * 0.5;

        // Half-res H for B_3 + B_4
        let h2_half = target.allocate_format(need_h_half, 1.0, f16)?;
        let h3_half = target.allocate_format(need_h_half, 1.0, f16)?;
        let mut wh34 = base_uniform(
            need_h_half,
            work_half_rect,
            [0, 0],
            ImageAlpha::Premultiplied,
            work_half_rect,
            look,
        );
        wh34.u32(56, h_half3 as u32).u32(60, 1).f32s(
            96,
            &[s2h as f32, (s2h / et) as f32, s3h as f32, (s3h / et) as f32],
        );
        let off = gpu::push_uniform(rt, &wh34);
        let g = rt.bind_group(
            &kh_half,
            &[
                Resource::Uniform,
                Resource::View(&work_half.view),
                Resource::View(&work_half.view),
                Resource::View(&h2_half.view),
                Resource::View(&h3_half.view),
            ],
        );
        gpu::dispatch(
            target.compute_pass(),
            &kh_half,
            &g,
            &[off],
            need_h_half.size(),
        );

        // Half-res V for B_3 + B_4
        let b3_half = target.allocate_format(need_b_half, 1.0, f16)?;
        let b4_half = target.allocate_format(need_b_half, 1.0, f16)?;
        let mut wv34 = base_uniform(
            need_b_half,
            work_half_rect,
            [0, 0],
            ImageAlpha::Premultiplied,
            work_half_rect,
            look,
        );
        wv34.u32(56, h_half3 as u32)
            .u32(60, 1)
            .i32s(80, &rect_xywh(need_h_half))
            .f32s(
                96,
                &[s2h as f32, (s2h / et) as f32, s3h as f32, (s3h / et) as f32],
            );
        let off = gpu::push_uniform(rt, &wv34);
        let g = rt.bind_group(
            &kv_half,
            &[
                Resource::Uniform,
                Resource::View(&work_half.view),
                Resource::View(&h2_half.view),
                Resource::View(&h3_half.view),
                Resource::View(&work_half.view),
                Resource::View(&b3_half.view),
                Resource::View(&b4_half.view),
            ],
        );
        gpu::dispatch(
            target.compute_pass(),
            &kv_half,
            &g,
            &[off],
            need_b_half.size(),
        );

        // Full-res H for B_1 + B_2
        let need_h12 = inflate_xy(out_rect, 0, h_full1, valid);
        let h0 = target.allocate_format(need_h12, 1.0, f16)?;
        let h1 = target.allocate_format(need_h12, 1.0, f16)?;
        let mut wh12 = base_uniform(need_h12, input.rect, input.origin, input.alpha, valid, look);
        wh12.u32(56, h_full1 as u32).u32(60, 0).f32s(
            96,
            &[
                sig0 as f32,
                (sig0 / et) as f32,
                sig1 as f32,
                (sig1 / et) as f32,
            ],
        );
        let off = gpu::push_uniform(rt, &wh12);
        let g = rt.bind_group(
            &kh12,
            &[
                Resource::Uniform,
                Resource::View(&input.view),
                Resource::View(&input.view),
                Resource::View(&h0.view),
                Resource::View(&h1.view),
            ],
        );
        gpu::dispatch(target.compute_pass(), &kh12, &g, &[off], need_h12.size());

        // Full-res V for B_1 + B_2 + 4-tap JBU upsample of B_3 + B_4 + combine -> out
        let out = target.allocate(out_rect, 1.0)?;
        let mut wvc = base_uniform(out_rect, input.rect, input.origin, input.alpha, valid, look);
        wvc.u32(56, h_full1 as u32)
            .u32(60, 1)
            .i32s(80, &rect_xywh(need_h12))
            .f32s(
                96,
                &[
                    sig0 as f32,
                    (sig0 / et) as f32,
                    sig1 as f32,
                    (sig1 / et) as f32,
                ],
            )
            .i32s(160, &rect_xywh(need_b_half))
            .i32s(
                176,
                &[
                    layer_box.x0,
                    layer_box.y0,
                    work_half_rect.x0,
                    work_half_rect.y0,
                ],
            );
        let off = gpu::push_uniform(rt, &wvc);
        let g = rt.bind_group(
            &kvc,
            &[
                Resource::Uniform,
                Resource::View(&input.view),
                Resource::View(&h0.view),
                Resource::View(&h1.view),
                Resource::View(&b3_half.view),
                Resource::View(&b4_half.view),
                Resource::View(&work_half.view),
                Resource::View(&out.view),
            ],
        );
        gpu::dispatch(target.compute_pass(), &kvc, &g, &[off], out_rect.size());
        return Ok(out);
    }

    // Path C: General arbitrary-radius exact N=3 HV -> HV -> HV per scale.
    let halo = look.best_max_halo();
    let work_rect = inflate_xy(out_rect, halo, halo, valid);
    let work = target.allocate(work_rect, 1.0)?;
    let wp = base_uniform(
        work_rect,
        input.rect,
        input.origin,
        input.alpha,
        valid,
        look,
    );
    let off_p = gpu::push_uniform(rt, &wp);
    let kp = passes.prep_work()?;
    let gp = rt.bind_group(
        &kp,
        &[
            Resource::Uniform,
            Resource::View(&input.view),
            Resource::View(&work.view),
        ],
    );
    gpu::dispatch(target.compute_pass(), &kp, &gp, &[off_p], work_rect.size());

    let k1d = passes.dt_1d_general()?;
    let sds = look.effective_sds();
    let et = look.edge_threshold.max(1e-12);
    let mut bands: Vec<GpuImage> = Vec::with_capacity(4);

    for (k, &mult) in SCALE_MULTS.iter().enumerate() {
        let ratio_k = (sds * mult / et) as f32;
        let r = look.best_scale_radii(k);
        let c0 = r[0].ceil() as i32;
        let c1 = r[1].ceil() as i32;
        let c2 = r[2].ceil() as i32;

        let steps = [
            (
                0u32,
                r[0] as f32,
                inflate_xy(out_rect, c1 + c2, c0 + c1 + c2, valid),
            ),
            (
                1u32,
                r[0] as f32,
                inflate_xy(out_rect, c1 + c2, c1 + c2, valid),
            ),
            (0u32, r[1] as f32, inflate_xy(out_rect, c2, c1 + c2, valid)),
            (1u32, r[1] as f32, inflate_xy(out_rect, c2, c2, valid)),
            (0u32, r[2] as f32, inflate_xy(out_rect, 0, c2, valid)),
            (1u32, r[2] as f32, out_rect),
        ];

        let mut cur = work.clone();
        for (axis, rad, dst_rect) in steps {
            let next = target.allocate(dst_rect, 1.0)?;
            let mut u1 = base_uniform(
                dst_rect,
                work_rect,
                [0, 0],
                ImageAlpha::Premultiplied,
                valid,
                look,
            );
            u1.u32(60, axis)
                .i32s(80, &rect_xywh(cur.rect))
                .f32s(96, &[ratio_k, rad, 0.0, 0.0]);
            let off = gpu::push_uniform(rt, &u1);
            let g = rt.bind_group(
                &k1d,
                &[
                    Resource::Uniform,
                    Resource::View(&work.view),
                    Resource::View(&cur.view),
                    Resource::View(&next.view),
                ],
            );
            gpu::dispatch(target.compute_pass(), &k1d, &g, &[off], dst_rect.size());
            cur = next;
        }
        bands.push(cur);
    }

    let out = target.allocate(out_rect, 1.0)?;
    let mut wc = base_uniform(out_rect, input.rect, input.origin, input.alpha, valid, look);
    wc.i32s(80, &rect_xywh(work_rect));
    let off_c = gpu::push_uniform(rt, &wc);
    let kc = passes.dt_combine_general()?;
    let gc = rt.bind_group(
        &kc,
        &[
            Resource::Uniform,
            Resource::View(&input.view),
            Resource::View(&bands[0].view),
            Resource::View(&bands[1].view),
            Resource::View(&bands[2].view),
            Resource::View(&bands[3].view),
            Resource::View(&work.view),
            Resource::View(&out.view),
        ],
    );
    gpu::dispatch(target.compute_pass(), &kc, &gc, &[off_c], out_rect.size());
    Ok(out)
}

fn render_fast(
    target: &mut dyn EffectTarget,
    rt: &Runtime,
    passes: &Passes<'_>,
    look: &Look,
    layer_box: IRect,
    input: &GpuImage,
    out_rect: IRect,
) -> Result<GpuImage, RenderError> {
    let [r0, r1, r2] = look.fast_radii();
    let total = r0 + r1 + r2;
    let can_tile = total <= FAST_MAX_HALO
        && layer_box.width() >= (2 * total) as u32
        && layer_box.height() >= (2 * total) as u32;

    if can_tile {
        let need_h = inflate_xy(out_rect, 0, total, layer_box);
        let h_img = target.allocate(need_h, 1.0)?;

        let mut wh = base_uniform(
            need_h,
            input.rect,
            input.origin,
            input.alpha,
            layer_box,
            look,
        );
        wh.i32s(80, &[r0, r1, r2, total]);
        let off_h = gpu::push_uniform(rt, &wh);
        let kh = passes.fast_h_tiled()?;
        let gh = rt.bind_group(
            &kh,
            &[
                Resource::Uniform,
                Resource::View(&input.view),
                Resource::View(&h_img.view),
            ],
        );
        gpu::dispatch(target.compute_pass(), &kh, &gh, &[off_h], need_h.size());

        let out = target.allocate(out_rect, 1.0)?;
        let mut wv = base_uniform(
            out_rect,
            input.rect,
            input.origin,
            input.alpha,
            layer_box,
            look,
        );
        wv.i32s(80, &rect_xywh(need_h))
            .f32s(96, &[r0 as f32, r1 as f32, r2 as f32, 0.0]);
        let off_v = gpu::push_uniform(rt, &wv);
        let kv = passes.fast_v_combine_tiled()?;
        let gv = rt.bind_group(
            &kv,
            &[
                Resource::Uniform,
                Resource::View(&input.view),
                Resource::View(&h_img.view),
                Resource::View(&out.view),
            ],
        );
        gpu::dispatch(target.compute_pass(), &kv, &gv, &[off_v], out_rect.size());
        return Ok(out);
    }

    // General separable path for large Sharpen Width or small layers.
    let full_x = layer_box.width() < (2 * total) as u32;
    let full_y = layer_box.height() < (2 * total) as u32;
    let step_rect = |dx: i32, dy: i32| -> IRect {
        let x0 = if full_x {
            layer_box.x0
        } else {
            (out_rect.x0 - dx).max(layer_box.x0)
        };
        let x1 = if full_x {
            layer_box.x1
        } else {
            (out_rect.x1 + dx).min(layer_box.x1)
        };
        let y0 = if full_y {
            layer_box.y0
        } else {
            (out_rect.y0 - dy).max(layer_box.y0)
        };
        let y1 = if full_y {
            layer_box.y1
        } else {
            (out_rect.y1 + dy).min(layer_box.y1)
        };
        IRect::new(x0, y0, x1, y1)
    };

    let prep_rect = step_rect(total, total);
    let mut cur = target.allocate(prep_rect, 1.0)?;
    let wp = base_uniform(
        prep_rect,
        input.rect,
        input.origin,
        input.alpha,
        layer_box,
        look,
    );
    let off_p = gpu::push_uniform(rt, &wp);
    let kp = passes.prep_fast_rgb()?;
    let gp = rt.bind_group(
        &kp,
        &[
            Resource::Uniform,
            Resource::View(&input.view),
            Resource::View(&cur.view),
        ],
    );
    gpu::dispatch(target.compute_pass(), &kp, &gp, &[off_p], prep_rect.size());

    let k1d = passes.fast_box_1d()?;
    let steps = [
        (0u32, r0, step_rect(r1 + r2, total)),
        (0u32, r1, step_rect(r2, total)),
        (0u32, r2, step_rect(0, total)),
        (1u32, r0, step_rect(0, r1 + r2)),
        (1u32, r1, step_rect(0, r2)),
    ];
    for (axis, rad, dst_rect) in steps {
        let next = target.allocate(dst_rect, 1.0)?;
        let mut u1 = base_uniform(
            dst_rect,
            input.rect,
            input.origin,
            input.alpha,
            layer_box,
            look,
        );
        u1.u32(56, rad as u32)
            .u32(60, axis)
            .i32s(80, &rect_xywh(cur.rect));
        let off = gpu::push_uniform(rt, &u1);
        let g = rt.bind_group(
            &k1d,
            &[
                Resource::Uniform,
                Resource::View(&cur.view),
                Resource::View(&next.view),
            ],
        );
        gpu::dispatch(target.compute_pass(), &k1d, &g, &[off], dst_rect.size());
        cur = next;
    }

    let out = target.allocate(out_rect, 1.0)?;
    let mut wc = base_uniform(
        out_rect,
        input.rect,
        input.origin,
        input.alpha,
        layer_box,
        look,
    );
    wc.u32(56, r2 as u32).i32s(80, &rect_xywh(cur.rect));
    let off_c = gpu::push_uniform(rt, &wc);
    let kc = passes.fast_box_v_combine()?;
    let gc = rt.bind_group(
        &kc,
        &[
            Resource::Uniform,
            Resource::View(&input.view),
            Resource::View(&cur.view),
            Resource::View(&out.view),
        ],
    );
    gpu::dispatch(target.compute_pass(), &kc, &gc, &[off_c], out_rect.size());
    Ok(out)
}

fn render_sharpen(
    target: &mut dyn EffectTarget,
    look: &Look,
    layer_box: IRect,
    input: &GpuImage,
    roi: IRect,
) -> Result<GpuImage, RenderError> {
    let out_rect = roi.intersect(&input.rect);
    if out_rect.is_empty() {
        return Ok(input.clone());
    }

    let rt = gpu::runtime(target.gpu());
    let passes = Passes {
        rt: &rt,
        format: target.format(),
    };

    if look.is_rgb_identity() {
        return render_opacity_only(target, &rt, &passes, look, input, out_rect);
    }

    if look.quality == QUALITY_FAST {
        render_fast(target, &rt, &passes, look, layer_box, input, out_rect)
    } else {
        render_best(target, &rt, &passes, look, layer_box, input, out_rect)
    }
}

impl TargetEffect for Sharpen {
    fn encode(
        &self,
        target: &mut dyn EffectTarget,
        params: &EffectParams<'_>,
        input: &GpuImage,
        output_roi: IRect,
    ) -> Result<GpuImage, RenderError> {
        let look = self.look(params);
        in_texel_space(target, params, input, output_roi, |target, input, roi| {
            let layer_box = if params.layer_bounds.is_empty() {
                input.rect
            } else {
                image_grid::layer_rect(params)
            };
            render_sharpen(target, &look, layer_box, input, roi)
        })
    }
}

impl Effect for Sharpen {
    fn def(&self) -> &EffectDef {
        &self.def
    }

    fn filters_transformed_vectors(&self, _instance: &RenderEffect) -> bool {
        true
    }

    fn keeps_opaque(&self, _instance: &RenderEffect) -> bool {
        true
    }

    fn premultiplies_input(&self, params: &EffectParams<'_>, input: &GpuImage) -> bool {
        crate::target::texel_aligned(params, input)
    }

    fn output_bounds(&self, _params: &EffectParams<'_>, input: IRect) -> IRect {
        input
    }

    fn input_roi(&self, params: &EffectParams<'_>, output_roi: IRect) -> IRect {
        if output_roi.is_empty() {
            return output_roi;
        }
        let look = self.look(params);
        let margin = look.spatial_margin();
        if margin <= 0 {
            return output_roi;
        }
        if look.quality == QUALITY_FAST && !params.layer_bounds.is_empty() {
            let layer_box = image_grid::layer_rect(params);
            let full_x = layer_box.width() < (2 * margin) as u32;
            let full_y = layer_box.height() < (2 * margin) as u32;
            if full_x || full_y {
                let x0 = if full_x {
                    layer_box.x0
                } else {
                    output_roi.x0 - margin
                };
                let x1 = if full_x {
                    layer_box.x1
                } else {
                    output_roi.x1 + margin
                };
                let y0 = if full_y {
                    layer_box.y0
                } else {
                    output_roi.y0 - margin
                };
                let y1 = if full_y {
                    layer_box.y1
                } else {
                    output_roi.y1 + margin
                };
                return IRect::new(x0, y0, x1, y1);
            }
        }
        output_roi.inflate(margin)
    }

    fn render(
        &self,
        ctx: &mut EncodeContext<'_>,
        params: &EffectParams<'_>,
        input: &GpuImage,
        output_roi: IRect,
    ) -> Result<GpuImage, RenderError> {
        self.encode(ctx, params, input, output_roi)
    }
}

impl Effect for SSharpen {
    fn def(&self) -> &EffectDef {
        &self.0.def
    }

    fn stand_in(&self, plugin: &EffectDef) -> Option<Arc<dyn Effect>> {
        Some(Arc::new(Self::of(plugin)?))
    }

    fn resolve_alias_by_keys(
        &self,
        instance: &RenderEffect,
        keys: &mut dyn FnMut(&[u32]) -> Vec<ParameterKeys>,
    ) -> Option<(Arc<dyn Effect>, RenderEffect)> {
        let controls = self.0.controls.as_ref()?;
        if !controls.draws(&instance.params, &keys(&controls.deciding)) {
            return None;
        }
        let ours = RenderEffect {
            effect: ID.to_owned(),
            ..instance.clone()
        };
        Some((self.0.clone(), ours))
    }

    fn render(
        &self,
        ctx: &mut EncodeContext<'_>,
        params: &EffectParams<'_>,
        input: &GpuImage,
        output_roi: IRect,
    ) -> Result<GpuImage, RenderError> {
        self.0.encode(ctx, params, input, output_roi)
    }
}

impl TargetEffect for SSharpen {
    fn encode(
        &self,
        target: &mut dyn EffectTarget,
        params: &EffectParams<'_>,
        input: &GpuImage,
        output_roi: IRect,
    ) -> Result<GpuImage, RenderError> {
        self.0.encode(target, params, input, output_roi)
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::*;
    use crate::target::Standalone;

    fn upload_rgba32f(gpu: &bae_gpu::GpuContext, w: u32, h: u32, rgba: &[f32]) -> wgpu::Texture {
        let mut bytes = Vec::with_capacity(rgba.len() * 4);
        for &f in rgba {
            bytes.extend_from_slice(&f.to_le_bytes());
        }
        let tex = gpu.device().create_texture(&wgpu::TextureDescriptor {
            label: Some("s_sharpen_test_in32"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        gpu.queue().write_texture(
            tex.as_image_copy(),
            &bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 16),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        tex
    }

    fn upload_rgba16f(gpu: &bae_gpu::GpuContext, w: u32, h: u32, rgba: &[f32]) -> wgpu::Texture {
        let mut bytes = Vec::with_capacity(rgba.len() * 2);
        for &f in rgba {
            bytes.extend_from_slice(&half::f16::from_f32(f).to_le_bytes());
        }
        let tex = gpu.device().create_texture(&wgpu::TextureDescriptor {
            label: Some("s_sharpen_test_in16"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        gpu.queue().write_texture(
            tex.as_image_copy(),
            &bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 8),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        tex
    }

    fn readback_rgba32f(gpu: &bae_gpu::GpuContext, img: &GpuImage) -> Vec<f32> {
        let [w, h] = img.texel_size();
        let bytes_per_row = (w * 16).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buf = gpu.device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("s_sharpen_test_readback32"),
            size: u64::from(bytes_per_row) * u64::from(h),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = gpu
            .device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &img.texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: img.origin[0],
                    y: img.origin[1],
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        gpu.queue().submit([enc.finish()]);
        let slice = buf.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        let _ = gpu.device().poll(wgpu::PollType::wait_indefinitely());
        rx.recv().unwrap().unwrap();
        let data = slice.get_mapped_range().unwrap();
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h as usize {
            let row =
                &data[y * bytes_per_row as usize..y * bytes_per_row as usize + w as usize * 16];
            for &chunk in row.as_chunks::<4>().0 {
                out.push(f32::from_le_bytes(chunk));
            }
        }
        drop(data);
        buf.unmap();
        out
    }

    fn readback_rgba16f(gpu: &bae_gpu::GpuContext, img: &GpuImage) -> Vec<f32> {
        let [w, h] = img.texel_size();
        let bytes_per_row = (w * 8).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buf = gpu.device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("s_sharpen_test_readback16"),
            size: u64::from(bytes_per_row) * u64::from(h),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = gpu
            .device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &img.texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: img.origin[0],
                    y: img.origin[1],
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        gpu.queue().submit([enc.finish()]);
        let slice = buf.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        let _ = gpu.device().poll(wgpu::PollType::wait_indefinitely());
        rx.recv().unwrap().unwrap();
        let data = slice.get_mapped_range().unwrap();
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h as usize {
            let row =
                &data[y * bytes_per_row as usize..y * bytes_per_row as usize + w as usize * 8];
            for &chunk in row.as_chunks::<2>().0 {
                out.push(half::f16::from_le_bytes(chunk).to_f32());
            }
        }
        drop(data);
        buf.unmap();
        out
    }

    fn render_effect(params: Vec<(u32, Value)>) -> RenderEffect {
        RenderEffect {
            path: "/comp/layers/l1/effects/e1".parse().unwrap(),
            effect: ID.into(),
            enabled: true,
            params,
        }
    }

    fn synthetic_plate(w: u32, h: u32) -> Vec<f32> {
        let mut rgba = vec![0.0f32; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                let base = if x < w / 2 { 0.25 } else { 0.72 };
                let wave = 0.08 * ((x as f32 * 0.19).sin() * (y as f32 * 0.13).cos());
                let a = if x > w - 20 { 0.5 } else { 1.0 };
                rgba[i] = (base + wave) * a;
                rgba[i + 1] = (base * 0.85 + 0.08 - wave * 0.5) * a;
                rgba[i + 2] = (0.9 - base * 0.7 + wave * 0.7) * a;
                rgba[i + 3] = a;
            }
        }
        rgba
    }

    #[test]
    fn stand_in_resolves_supported_and_rejects_unsupported() {
        let def = controls::tests::s_sharpen_plugin();
        let effect = SSharpen::of(&def).expect("stand-in");
        let path: bae_model::PrimPath = "/comp/layers/l1/effects/e1".parse().unwrap();

        let ok = RenderEffect {
            path: path.clone(),
            effect: "S_Sharpen".into(),
            enabled: true,
            params: vec![
                (1, Value::Int(1)),
                (50, Value::Float(0.25)),
                (51, Value::Float(26.88)),
                (52, Value::Int(2)),
                (100, Value::Float(1.19)),
                (101, Value::Float(1.24)),
                (105, Value::Float(0.14)),
                (106, Value::Float(6.0)),
                (107, Value::Float(1.78)),
                (108, Value::Float(2.06)),
                (109, Value::Float(1.63)),
                (110, Value::Float(1.67)),
                (200, Value::Bool(true)),
                (520, Value::Bytes(vec![0].into())),
            ],
        };
        let resolved = effect.resolve_alias_by_keys(&ok, &mut |_| Vec::new());
        assert_eq!(resolved.as_ref().map(|(_, r)| r.effect.as_str()), Some(ID));

        let with_matte = RenderEffect {
            path: path.clone(),
            effect: "S_Sharpen".into(),
            enabled: true,
            params: vec![(2, Value::PrimRef("/comp/layers/m1".parse().unwrap()))],
        };
        assert!(
            effect
                .resolve_alias_by_keys(&with_matte, &mut |_| Vec::new())
                .is_none()
        );

        let with_mocha = RenderEffect {
            path,
            effect: "S_Sharpen".into(),
            enabled: true,
            params: vec![(520, Value::Bytes(vec![1, 2, 3, 4].into()))],
        };
        assert!(
            effect
                .resolve_alias_by_keys(&with_mocha, &mut |_| Vec::new())
                .is_none()
        );
    }

    #[test]
    fn wgsl_compiles_for_half_and_float_formats() {
        let Ok(gpu) = bae_gpu::GpuContext::new_headless(Default::default()) else {
            return;
        };
        let rt = gpu::runtime(&gpu);
        prewarm(&rt, wgpu::TextureFormat::Rgba16Float).expect("prewarm rgba16f");
        prewarm(&rt, wgpu::TextureFormat::Rgba32Float).expect("prewarm rgba32f");
    }

    #[test]
    fn gpu_tiled_roi_matches_full_frame_across_all_paths() {
        let Ok(gpu) = bae_gpu::GpuContext::new_headless(Default::default()) else {
            return;
        };
        let def = controls::tests::s_sharpen_plugin();
        let effect = SSharpen::of(&def).expect("stand-in");

        let (w, h) = (192u32, 192u32);
        let rgba = synthetic_plate(w, h);
        let full_rect = IRect::from_size(w, h);
        let full_tex = upload_rgba32f(&gpu, w, h, &rgba);
        let full_input = Standalone::image(full_tex, full_rect, ImageAlpha::Premultiplied);
        let tile = IRect::new(41, 35, 139, 141);

        let configs: &[(&str, Vec<(u32, Value)>)] = &[
            (
                "best_tiled_rgb_full",
                vec![
                    (1, Value::Int(1)),
                    (50, Value::Float(1.0)),
                    (105, Value::Float(0.15)),
                    (106, Value::Float(1.5)),
                ],
            ),
            (
                "best_tiled_rgb_half",
                vec![
                    (1, Value::Int(1)),
                    (50, Value::Float(1.0)),
                    (105, Value::Float(0.15)),
                    (106, Value::Float(2.4)),
                ],
            ),
            (
                "best_tiled_yc_sds6",
                vec![
                    (1, Value::Int(1)),
                    (50, Value::Float(0.25)),
                    (100, Value::Float(1.19)),
                    (101, Value::Float(1.24)),
                    (105, Value::Float(0.14)),
                    (106, Value::Float(6.0)),
                    (107, Value::Float(1.78)),
                    (108, Value::Float(2.06)),
                    (109, Value::Float(1.63)),
                    (110, Value::Float(1.67)),
                ],
            ),
            (
                "best_general_large_sds",
                vec![
                    (1, Value::Int(1)),
                    (50, Value::Float(0.8)),
                    (100, Value::Float(1.2)),
                    (101, Value::Float(0.8)),
                    (105, Value::Float(0.25)),
                    (106, Value::Float(8.5)),
                ],
            ),
            (
                "fast_tiled_normal",
                vec![
                    (1, Value::Int(2)),
                    (50, Value::Float(0.6)),
                    (51, Value::Float(26.88)),
                    (100, Value::Float(1.19)),
                    (101, Value::Float(1.24)),
                    (102, Value::Float(1.18)),
                    (103, Value::Float(1.15)),
                    (104, Value::Float(1.21)),
                ],
            ),
            (
                "fast_general_large_width",
                vec![
                    (1, Value::Int(2)),
                    (50, Value::Float(0.7)),
                    (51, Value::Float(75.0)),
                    (52, Value::Int(3)),
                ],
            ),
        ];

        let mut target = Standalone::new(gpu.clone(), wgpu::TextureFormat::Rgba32Float);
        for (name, params_vec) in configs {
            let instance = render_effect(params_vec.clone());
            let mut params = EffectParams::new(&instance);
            params.layer_bounds = full_rect;
            params.float = true;

            let full_out = target
                .render(&effect, &params, &full_input, full_rect)
                .expect("full");
            target.finish().expect("finish full");
            let full_px = readback_rgba32f(&gpu, &full_out);

            // Case A: full input image, cropped output_roi.
            let tile_out = target
                .render(&effect, &params, &full_input, tile)
                .expect("tile");
            target.finish().expect("finish tile");
            let tile_px = readback_rgba32f(&gpu, &tile_out);

            // Case B: upstream input cropped strictly to `input_roi(tile)`.
            let req = effect.0.input_roi(&params, tile).intersect(&full_rect);
            let [rw, rh] = req.size();
            let mut crop_rgba = vec![0.0f32; (rw * rh * 4) as usize];
            for cy in 0..rh {
                for cx in 0..rw {
                    let sx = (req.x0 + cx as i32) as usize;
                    let sy = (req.y0 + cy as i32) as usize;
                    let si = (sy * w as usize + sx) * 4;
                    let di = ((cy * rw + cx) * 4) as usize;
                    crop_rgba[di..di + 4].copy_from_slice(&rgba[si..si + 4]);
                }
            }
            let crop_input = Standalone::image(
                upload_rgba32f(&gpu, rw, rh, &crop_rgba),
                req,
                ImageAlpha::Premultiplied,
            );
            let crop_out = target
                .render(&effect, &params, &crop_input, tile)
                .expect("crop tile");
            target.finish().expect("finish crop");
            let crop_px = readback_rgba32f(&gpu, &crop_out);

            let mut max_diff_a = 0.0f32;
            let mut max_diff_b = 0.0f32;
            for ty in 0..tile.height() {
                for tx in 0..tile.width() {
                    let fx = (tile.x0 + tx as i32) as usize;
                    let fy = (tile.y0 + ty as i32) as usize;
                    let fi = (fy * w as usize + fx) * 4;
                    let ti = ((ty * tile.width() + tx) * 4) as usize;
                    for c in 0..4 {
                        max_diff_a = max_diff_a.max((full_px[fi + c] - tile_px[ti + c]).abs());
                        max_diff_b = max_diff_b.max((full_px[fi + c] - crop_px[ti + c]).abs());
                    }
                }
            }
            assert!(
                max_diff_a < 1e-4 && max_diff_b < 1e-4,
                "{name}: ROI diverged from full frame: full_in={max_diff_a}, crop_in={max_diff_b}"
            );
        }
    }

    #[test]
    fn half_and_quarter_scale_keep_matching_spatial_filter() {
        let def = controls::tests::s_sharpen_plugin();
        let effect = SSharpen::of(&def).expect("stand-in");

        for (mode_name, q_val) in [("best", 1i64), ("fast", 2i64)] {
            let instance = render_effect(vec![
                (1, Value::Int(q_val)),
                (50, Value::Float(1.0)),
                (51, Value::Float(24.0)),
                (105, Value::Float(0.8)),
                (106, Value::Float(6.0)),
            ]);
            let mut p_full = EffectParams::new(&instance);
            p_full.layer_bounds = IRect::from_size(512, 512);
            p_full.scale = 1.0;

            let mut p_half = EffectParams::new(&instance);
            p_half.layer_bounds = IRect::from_size(512, 512);
            p_half.scale = 0.5;

            let mut p_quarter = EffectParams::new(&instance);
            p_quarter.layer_bounds = IRect::from_size(512, 512);
            p_quarter.scale = 0.25;

            let m_full = 100
                - effect
                    .0
                    .input_roi(&p_full, IRect::new(100, 100, 200, 200))
                    .x0;
            let m_half = 50 - effect.0.input_roi(&p_half, IRect::new(50, 50, 100, 100)).x0;
            let m_quarter = 25
                - effect
                    .0
                    .input_roi(&p_quarter, IRect::new(25, 25, 50, 50))
                    .x0;
            assert!(
                m_full > m_half && m_half > m_quarter && m_quarter > 0,
                "{mode_name}: expected shrinking margins: {m_full} > {m_half} > {m_quarter}"
            );

            let Ok(gpu) = bae_gpu::GpuContext::new_headless(Default::default()) else {
                continue;
            };
            let mut target = Standalone::new(gpu.clone(), wgpu::TextureFormat::Rgba32Float);
            let layer_rect = IRect::from_size(256, 256);
            for (scale, size) in [(0.5_f64, 128u32), (0.25_f64, 64u32)] {
                let mut rgba = vec![0.0f32; (size * size * 4) as usize];
                for y in 0..size {
                    for x in 0..size {
                        let i = ((y * size + x) * 4) as usize;
                        let v = if x < size / 2 { 0.3 } else { 0.7 };
                        rgba[i] = v;
                        rgba[i + 1] = v;
                        rgba[i + 2] = v;
                        rgba[i + 3] = 1.0;
                    }
                }
                let mut input = Standalone::image(
                    upload_rgba32f(&gpu, size, size, &rgba),
                    layer_rect,
                    ImageAlpha::Premultiplied,
                );
                input.pixel_scale = 1.0 / scale;
                let mut p = EffectParams::new(&instance);
                p.layer_bounds = layer_rect;
                p.scale = scale;
                p.float = true;
                let roi = IRect::from_size(size, size);
                let out = target.render(&effect, &p, &input, roi).expect("scaled");
                target.finish().expect("finish scaled");
                assert_eq!(out.texel_size(), [size, size]);
                assert_eq!(out.rect, layer_rect);
                let px = readback_rgba32f(&gpu, &out);
                let mid_r = px[((size / 2 * size + size / 2) * 4) as usize];
                let mid_l = px[((size / 2 * size + size / 2 - 1) * 4) as usize];
                assert!(
                    mid_r > 0.7 && mid_l < 0.3,
                    "{mode_name} scale={scale}: expected sharpening across step: L={mid_l} R={mid_r}"
                );
            }
        }
    }

    #[test]
    fn gpu_8bit_clamps_32bit_preserves_hdr_and_opacity_modes() {
        let Ok(gpu) = bae_gpu::GpuContext::new_headless(Default::default()) else {
            return;
        };
        let def = controls::tests::s_sharpen_plugin();
        let effect = SSharpen::of(&def).expect("stand-in");

        let (w, h) = (64u32, 64u32);
        let rect = IRect::from_size(w, h);
        let mut rgba = vec![0.0f32; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                let (r, g, b, a) = if y >= 48 && x >= 48 {
                    (1.6, 1.6, 1.6, 1.0)
                } else if x < 16 {
                    (0.2, 0.3, 0.4, 0.5)
                } else if x < 32 {
                    (0.0, 0.2, 0.8, 1.0)
                } else {
                    (1.0, 0.8, 0.2, 1.0)
                };
                rgba[i] = r;
                rgba[i + 1] = g;
                rgba[i + 2] = b;
                rgba[i + 3] = a;
            }
        }
        let inp32 = Standalone::image(
            upload_rgba32f(&gpu, w, h, &rgba),
            rect,
            ImageAlpha::Premultiplied,
        );
        let rgba_u8: Vec<f32> = rgba.iter().map(|v| v.clamp(0.0, 1.0)).collect();
        let inp16 = Standalone::image(
            upload_rgba16f(&gpu, w, h, &rgba_u8),
            rect,
            ImageAlpha::Premultiplied,
        );

        let strong = render_effect(vec![
            (1, Value::Int(1)),
            (50, Value::Float(2.0)),
            (105, Value::Float(0.5)),
            (106, Value::Float(3.0)),
        ]);

        // 32f preserves HDR > 1.0 and negative undershoot < 0.0.
        let mut t32 = Standalone::new(gpu.clone(), wgpu::TextureFormat::Rgba32Float);
        let mut p32 = EffectParams::new(&strong);
        p32.layer_bounds = rect;
        p32.float = true;
        let out32 = t32.render(&effect, &p32, &inp32, rect).expect("32f");
        t32.finish().expect("finish 32f");
        let px32 = readback_rgba32f(&gpu, &out32);
        let min_r = px32
            .iter()
            .step_by(4)
            .copied()
            .fold(f32::INFINITY, f32::min);
        let max_r = px32
            .iter()
            .step_by(4)
            .copied()
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(min_r < -0.05, "32f should keep undershoot, got {min_r}");
        assert!(max_r > 1.5, "32f should keep HDR overshoot, got {max_r}");

        // 8u clamps strictly to [0, a].
        let mut t16 = Standalone::new(gpu.clone(), wgpu::TextureFormat::Rgba16Float);
        let mut p8 = EffectParams::new(&strong);
        p8.layer_bounds = rect;
        p8.float = false;
        p8.whole = true;
        let out8 = t16.render(&effect, &p8, &inp16, rect).expect("8u");
        t16.finish().expect("finish 8u");
        let px8 = readback_rgba16f(&gpu, &out8);
        for chunk in px8.as_chunks::<4>().0 {
            assert!(
                chunk[0] >= 0.0 && chunk[0] <= chunk[3] + 1e-3,
                "8u must stay in [0, a], got {:?}",
                chunk
            );
        }

        // Opacity = All Opaque with ET = 0 unpremultiplies and sets alpha = 1.0.
        let all_opaque = render_effect(vec![
            (1, Value::Int(1)),
            (52, Value::Int(1)),
            (105, Value::Float(0.0)),
        ]);
        let mut po = EffectParams::new(&all_opaque);
        po.layer_bounds = rect;
        po.float = true;
        let out_o = t32.render(&effect, &po, &inp32, rect).expect("all_opaque");
        t32.finish().expect("finish all_opaque");
        let px_o = readback_rgba32f(&gpu, &out_o);
        let semi_i = ((10 * w + 4) * 4) as usize;
        assert!((px_o[semi_i] - 0.4).abs() < 1e-5);
        assert!((px_o[semi_i + 3] - 1.0).abs() < 1e-5);
    }

    fn load_f32_bin(path: &Path) -> Vec<f32> {
        let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        assert_eq!(bytes.len() % 4, 0);
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| f32::from_le_bytes(*c))
            .collect()
    }

    fn quantize_8u_premul(rgba: &[f32]) -> Vec<f32> {
        let mut out = vec![0.0f32; rgba.len()];
        for (src, dst) in rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(out.as_chunks_mut::<4>().0)
        {
            let a = src[3].clamp(0.0, 1.0);
            let a8 = (a * 255.0).round() / 255.0;
            if a > 1e-6 {
                for c in 0..3 {
                    let s = (src[c] / a).clamp(0.0, 1.0);
                    let s8 = (s * 255.0).round() / 255.0;
                    dst[c] = s8 * a8;
                }
            }
            dst[3] = a8;
        }
        out
    }

    fn write_comparison_png(path: &Path, w: u32, h: u32, ref_px: &[f32], gpu_px: &[f32]) {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let out_w = w * 3;
        let mut rgb = vec![0u8; (out_w * h * 3) as usize];
        let to_u8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        for y in 0..h {
            for x in 0..w {
                let si = ((y * w + x) * 4) as usize;
                // Left: Reference, Center: GPU, Right: 10x amplified absolute diff.
                let r_ref = [ref_px[si], ref_px[si + 1], ref_px[si + 2]];
                let r_gpu = [gpu_px[si], gpu_px[si + 1], gpu_px[si + 2]];
                let diff = [
                    (r_ref[0] - r_gpu[0]).abs() * 10.0,
                    (r_ref[1] - r_gpu[1]).abs() * 10.0,
                    (r_ref[2] - r_gpu[2]).abs() * 10.0,
                ];
                let panels = [r_ref, r_gpu, diff];
                for (p, col) in panels.iter().enumerate() {
                    let dx = p as u32 * w + x;
                    let di = ((y * out_w + dx) * 3) as usize;
                    rgb[di] = to_u8(col[0]);
                    rgb[di + 1] = to_u8(col[1]);
                    rgb[di + 2] = to_u8(col[2]);
                }
            }
        }
        let file = std::fs::File::create(path).expect("create comparison png");
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), out_w, h);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("png header");
        writer.write_image_data(&rgb).expect("png data");
    }

    fn parse_case_params(
        overrides: &serde_json::Map<String, serde_json::Value>,
    ) -> Vec<(u32, Value)> {
        let mut params = Vec::new();
        for (k, v) in overrides {
            let id: u32 = k
                .split(':')
                .next()
                .expect("param key id")
                .parse()
                .expect("u32 id");
            let val = if let Some(b) = v.as_bool() {
                Value::Bool(b)
            } else if id == 1 || id == 52 {
                Value::Int(
                    v.as_i64()
                        .unwrap_or_else(|| v.as_f64().unwrap().round() as i64),
                )
            } else {
                Value::Float(v.as_f64().unwrap())
            };
            params.push((id, val));
        }
        params
    }

    #[test]
    fn accuracy_against_captured_references() {
        let Ok(ref_dir_str) = std::env::var("BAE_S_SHARPEN_REF_DIR") else {
            return;
        };
        let ref_dir = PathBuf::from(ref_dir_str);
        let supp_dir = std::env::var("BAE_S_SHARPEN_SUPP_DIR")
            .ok()
            .map(PathBuf::from);
        let vis_dir = std::env::var("BAE_S_SHARPEN_VIS_DIR")
            .ok()
            .map(PathBuf::from);

        let gpu = bae_gpu::GpuContext::new_headless(Default::default()).expect("gpu");
        let def = controls::tests::s_sharpen_plugin();
        let effect = SSharpen::of(&def).expect("stand-in");

        let mut t16 = Standalone::new(gpu.clone(), wgpu::TextureFormat::Rgba16Float);
        let mut t32 = Standalone::new(gpu.clone(), wgpu::TextureFormat::Rgba32Float);

        let mut plate_cache_32: std::collections::HashMap<String, GpuImage> = Default::default();
        let mut plate_cache_8: std::collections::HashMap<String, GpuImage> = Default::default();

        let vis_patterns: &[&str] = &[
            "exact_photo_8u",
            "exact_photo_32f",
            "exact_step_32f",
            "default_photo_8u",
            "default_photo_32f",
            "thresh_050_step_32f",
            "quality_fast_",
            "opacity_all_opaque_photo_32f",
            "op_premult_photo_32f",
            "amp20_step_32f",
        ];

        let mut packs = vec![("main", ref_dir.clone())];
        if let Some(sd) = supp_dir {
            packs.push(("supp", sd));
        }

        let mut worst_8u = (String::new(), 0.0f64, 0.0f64);
        let mut worst_32f = (String::new(), 0.0f64, 0.0f64);
        let mut sum_8u = 0.0f64;
        let mut cnt_8u = 0usize;
        let mut sum_32f = 0.0f64;
        let mut cnt_32f = 0usize;

        for (pack_name, pack_dir) in packs {
            let manifest_text = std::fs::read_to_string(pack_dir.join("manifest.json"))
                .expect("read manifest.json");
            let manifest: serde_json::Value =
                serde_json::from_str(&manifest_text).expect("parse manifest.json");
            let cases = manifest["cases"].as_array().expect("cases array");
            println!("\n=== Pack: {pack_name} ({} cases) ===", cases.len());
            for case in cases {
                let id = case["id"].as_str().expect("id");
                let plate = case["plate"].as_str().expect("plate");
                let depth = case["depth"].as_str().expect("depth");
                let w = case["width"].as_u64().expect("w") as u32;
                let h = case["height"].as_u64().expect("h") as u32;
                let rect = IRect::from_size(w, h);
                let overrides = case["params_override"].as_object().expect("overrides");
                let params_vec = parse_case_params(overrides);

                let ref_bin = pack_dir.join(case["bin_file"].as_str().expect("bin_file"));
                let ref_px = load_f32_bin(&ref_bin);

                let input_img = if depth == "8u" {
                    plate_cache_8
                        .entry(plate.to_owned())
                        .or_insert_with(|| {
                            let raw =
                                load_f32_bin(&ref_dir.join("inputs").join(format!("{plate}.bin")));
                            let q8 = quantize_8u_premul(&raw);
                            Standalone::image(
                                upload_rgba16f(&gpu, w, h, &q8),
                                rect,
                                ImageAlpha::Premultiplied,
                            )
                        })
                        .clone()
                } else {
                    plate_cache_32
                        .entry(plate.to_owned())
                        .or_insert_with(|| {
                            let raw =
                                load_f32_bin(&ref_dir.join("inputs").join(format!("{plate}.bin")));
                            Standalone::image(
                                upload_rgba32f(&gpu, w, h, &raw),
                                rect,
                                ImageAlpha::Premultiplied,
                            )
                        })
                        .clone()
                };

                let instance = render_effect(params_vec);
                let mut params = EffectParams::new(&instance);
                params.layer_bounds = rect;
                let gpu_px = if depth == "8u" {
                    params.float = false;
                    params.whole = true;
                    let out = t16.render(&effect, &params, &input_img, rect).expect("8u");
                    t16.finish().expect("finish 8u");
                    readback_rgba16f(&gpu, &out)
                } else {
                    params.float = true;
                    let out = t32.render(&effect, &params, &input_img, rect).expect("32f");
                    t32.finish().expect("finish 32f");
                    readback_rgba32f(&gpu, &out)
                };

                assert_eq!(gpu_px.len(), ref_px.len());
                let mut sum_err = 0.0f64;
                let mut max_err = 0.0f64;
                for (&a, &b) in gpu_px.iter().zip(&ref_px) {
                    let e = f64::from((a - b).abs()) * 255.0;
                    sum_err += e;
                    if e > max_err {
                        max_err = e;
                    }
                }
                let mean_err = sum_err / gpu_px.len() as f64;
                println!("  {id:<36} {depth:<3} mean={mean_err:7.4}/255  max={max_err:7.3}/255");

                if depth == "8u" {
                    sum_8u += mean_err;
                    cnt_8u += 1;
                    if mean_err > worst_8u.1 {
                        worst_8u = (id.to_owned(), mean_err, max_err);
                    }
                } else {
                    sum_32f += mean_err;
                    cnt_32f += 1;
                    if mean_err > worst_32f.1 {
                        worst_32f = (id.to_owned(), mean_err, max_err);
                    }
                }

                if let Some(ref vd) = vis_dir
                    && vis_patterns.iter().any(|p| id.contains(p))
                {
                    write_comparison_png(&vd.join(format!("{id}_cmp.png")), w, h, &ref_px, &gpu_px);
                }

                assert!(
                    mean_err <= 3.0,
                    "case {id} ({depth}) exceeded 3/255: mean={mean_err:.4}/255, max={max_err:.3}/255"
                );
            }
        }

        if cnt_8u > 0 {
            println!(
                "\nSUMMARY 8u ({cnt_8u} cases): avg_mean={:.4}/255, worst={} ({:.4}/255, max={:.3}/255)",
                sum_8u / cnt_8u as f64,
                worst_8u.0,
                worst_8u.1,
                worst_8u.2
            );
        }
        if cnt_32f > 0 {
            println!(
                "SUMMARY 32f ({cnt_32f} cases): avg_mean={:.4}/255, worst={} ({:.4}/255, max={:.3}/255)",
                sum_32f / cnt_32f as f64,
                worst_32f.0,
                worst_32f.1,
                worst_32f.2
            );
        }
    }

    #[test]
    fn bench_4k_standalone() {
        if std::env::var("BAE_S_SHARPEN_BENCH_4K").as_deref() != Ok("1") {
            return;
        }
        let desc = bae_gpu::GpuContextDescriptor {
            validation: false,
            ..Default::default()
        }
        .with_env();
        let gpu = bae_gpu::GpuContext::new_headless(desc).expect("gpu");
        let def = controls::tests::s_sharpen_plugin();
        let effect = SSharpen::of(&def).expect("stand-in");

        let presets: &[(&str, Vec<(u32, Value)>)] = &[
            (
                "best_sds6_yc",
                vec![
                    (1, Value::Int(1)),
                    (50, Value::Float(0.25)),
                    (100, Value::Float(1.19)),
                    (101, Value::Float(1.24)),
                    (105, Value::Float(0.14)),
                    (106, Value::Float(6.0)),
                    (107, Value::Float(1.78)),
                    (108, Value::Float(2.06)),
                    (109, Value::Float(1.63)),
                    (110, Value::Float(1.67)),
                ],
            ),
            (
                "best_default_sds24",
                vec![
                    (1, Value::Int(1)),
                    (50, Value::Float(1.0)),
                    (105, Value::Float(0.15)),
                    (106, Value::Float(2.4)),
                ],
            ),
            (
                "fast_w27_yc",
                vec![
                    (1, Value::Int(2)),
                    (50, Value::Float(0.25)),
                    (51, Value::Float(26.88)),
                    (100, Value::Float(1.19)),
                    (101, Value::Float(1.24)),
                ],
            ),
        ];

        for (res_label, w, h) in [("4K", 3840u32, 2160u32), ("1080p", 1920u32, 1080u32)] {
            let rect = IRect::from_size(w, h);
            let rgba = synthetic_plate(w, h);
            let inp16 = Standalone::image(
                upload_rgba16f(&gpu, w, h, &rgba),
                rect,
                ImageAlpha::Premultiplied,
            );
            let inp32 = Standalone::image(
                upload_rgba32f(&gpu, w, h, &rgba),
                rect,
                ImageAlpha::Premultiplied,
            );

            for (fmt_label, fmt, inp, is_float) in [
                ("16f", wgpu::TextureFormat::Rgba16Float, &inp16, false),
                ("32f", wgpu::TextureFormat::Rgba32Float, &inp32, true),
            ] {
                let mut target = Standalone::new(gpu.clone(), fmt);
                for (name, params_vec) in presets {
                    let instance = render_effect(params_vec.clone());
                    let mut params = EffectParams::new(&instance);
                    params.layer_bounds = rect;
                    params.float = is_float;
                    params.whole = !is_float;

                    for _ in 0..3 {
                        let _ = target.render(&effect, &params, inp, rect).expect("warmup");
                        target.finish().expect("finish warmup");
                    }

                    let iters = 20usize;
                    let t0 = std::time::Instant::now();
                    for _ in 0..iters {
                        let _ = target.render(&effect, &params, inp, rect).expect("bench");
                        target.submit();
                    }
                    gpu.wait_idle().expect("wait idle");
                    let pipelined_ms = t0.elapsed().as_secs_f64() * 1000.0 / iters as f64;

                    let mut sync_times = Vec::with_capacity(10);
                    for _ in 0..10 {
                        let ts = std::time::Instant::now();
                        let _ = target.render(&effect, &params, inp, rect).expect("sync");
                        target.finish().expect("finish sync");
                        sync_times.push(ts.elapsed().as_secs_f64() * 1000.0);
                    }
                    sync_times.sort_by(|a, b| a.total_cmp(b));
                    let med_sync = sync_times[sync_times.len() / 2];
                    println!(
                        "{res_label:<5} {fmt_label} {name:<20}: pipelined={pipelined_ms:6.2} ms/f, sync_median={med_sync:6.2} ms/f"
                    );
                }
            }
        }
    }
}
