//! Multi-band edge-preserving guided-filter sharpening BAE draws for BCC+ Magic Sharp
//! (`BCC_MAGICSHARP`) where it is installed: an independent clean-room GPU implementation
//! calibrated against the plug-in's public controls (`docs/effects/magic-sharp.md` has
//! the measurements).
//!
//! Modes handled by the plug-in alone (PixelChooser / Mocha masks, Compare Mode, Range
//! Preview, non-premultiplied processing, non-default Mocha data, or unknown non-default
//! parameters) are checked in [`controls`]: an effect that uses any of them falls back
//! to the plug-in from its first frame to its last.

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

use controls::{Control, Controls};

/// Built-in effect identifier for BAE's GPU Magic Sharp stand-in.
pub use bae_render::effect::MAGIC_SHARP_ID as ID;

const WGSL: bae_gpu::Wgsl = crate::wgsl!("magic_sharp.wgsl");
const UNIFORM: u32 = 256;
const MAX_TILED_TAPS: i32 = 3;
const REF_HEIGHT: f64 = 1080.0;

/// BCC+ Magic Sharp as BAE draws it: in the registry ([`ID`]) for no plug-in,
/// and for an installed one ([`Effect::stand_in`]) with its controls.
#[derive(Debug)]
pub struct MagicSharp(Arc<Sharpen>);

#[derive(Debug)]
struct Sharpen {
    def: EffectDef,
    controls: Option<Controls>,
}

impl Default for MagicSharp {
    fn default() -> Self {
        Self::with(None)
    }
}

impl MagicSharp {
    fn with(controls: Option<Controls>) -> Self {
        let def = EffectDef {
            match_name: ID.to_owned(),
            name: "Magic Sharp".to_owned(),
            category: String::new(),
            plugin: None,
            params: Vec::new(),
            thread_safe: true,
            gpu: true,
        };
        Self(Arc::new(Sharpen { def, controls }))
    }

    /// Stand-in for an installed BCC+ Magic Sharp effect definition.
    pub fn of(plugin: &EffectDef) -> Option<Self> {
        Some(Self::with(Some(Controls::of(plugin)?)))
    }
}

#[derive(Clone, Copy, Debug)]
struct BandSpec {
    mult: f64,
    weight: f32,
}

#[derive(Clone, Copy, Debug)]
struct Look {
    amount: f64,
    threshold: f64,
    radius: f64,
    edge_sensitivity: f64,
    bands: [Option<BandSpec>; 4],
    luma: f32,
    chroma: f32,
    red: f32,
    green: f32,
    blue: f32,
    range_on: bool,
    shadow_th: f32,
    mid_lo_th: f32,
    mid_hi_th: f32,
    high_th: f32,
    shadow_g: f32,
    mid_g: f32,
    high_g: f32,
    mix_original: f64,
    store: Store,
}

impl Look {
    fn active_bands(&self) -> Vec<BandSpec> {
        self.bands.into_iter().flatten().collect()
    }

    fn is_identity(&self) -> bool {
        if self.amount <= 0.0 || self.radius <= 0.0 || self.mix_original >= 100.0 {
            return true;
        }
        let bands = self.active_bands();
        bands.is_empty() || bands.iter().all(|b| b.weight == 0.0)
    }

    fn eps(&self) -> f32 {
        (0.0001 + 0.001 * (100.0 - self.edge_sensitivity.clamp(0.0, 100.0))) as f32
    }
}

#[derive(Clone, Copy, Debug)]
struct BandGeometry {
    stride: i32,
    taps: i32,
    norm: f32,
    outer_w: f32,
    weight: f32,
    full_sub: IRect,
    need_ab: IRect,
    need_moments: IRect,
}

fn plan_band(spec: BandSpec, radius: f64, layer_box: IRect, roi: IRect) -> BandGeometry {
    let ref_h = f64::from(layer_box.height().max(1));
    let r_px = (radius * spec.mult * (ref_h / REF_HEIGHT)).max(0.0);
    let stride = (r_px.floor() as i32).clamp(1, 4);
    let r_sub = r_px / f64::from(stride);
    let ri = r_sub.floor() as i32;
    let frac = (r_sub - f64::from(ri)).max(0.0);
    let taps = ri + i32::from(frac > 1e-6);
    let norm = (1.0 / (2.0 * f64::from(ri) + 1.0 + 2.0 * frac)) as f32;
    let outer_w = if frac > 1e-6 {
        (frac * f64::from(norm)) as f32
    } else {
        norm
    };

    let full_sw = layer_box.width().max(1).div_ceil(stride as u32) as i32;
    let full_sh = layer_box.height().max(1).div_ceil(stride as u32) as i32;
    let full_sub = IRect::new(0, 0, full_sw, full_sh);

    let lo_x = (roi.x0 - layer_box.x0)
        .div_euclid(stride)
        .clamp(0, full_sw - 1);
    let lo_y = (roi.y0 - layer_box.y0)
        .div_euclid(stride)
        .clamp(0, full_sh - 1);
    let hi_x = ((roi.x1 - 1 - layer_box.x0).div_euclid(stride) + 2).clamp(lo_x + 1, full_sw);
    let hi_y = ((roi.y1 - 1 - layer_box.y0).div_euclid(stride) + 2).clamp(lo_y + 1, full_sh);
    let need_ab = IRect::new(lo_x, lo_y, hi_x, hi_y);
    let need_moments = need_ab.inflate(taps).intersect(&full_sub);

    BandGeometry {
        stride,
        taps,
        norm,
        outer_w,
        weight: spec.weight,
        full_sub,
        need_ab,
        need_moments,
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
        let flag = |c, default: bool| match value(c) {
            Some(Value::Bool(b)) => *b,
            Some(Value::Int(v)) => *v != 0,
            Some(Value::Float(v)) => v.abs() > 1e-6,
            _ => default,
        };

        let band = |pass_c, pass_def, gain_c, gain_def, mult| {
            flag(pass_c, pass_def).then(|| BandSpec {
                mult,
                weight: (number(gain_c, gain_def).max(0.0) / 100.0) as f32,
            })
        };

        Look {
            amount: number(C::SharpenAmount, 30.0).max(0.0),
            threshold: number(C::SharpenThreshold, 0.9).max(0.0),
            radius: number(C::SharpenRadius, 1.6).max(0.0),
            edge_sensitivity: number(C::EdgeSensitivity, 95.0).clamp(0.0, 100.0),
            bands: [
                band(C::FinePass, true, C::FineSharpen, 250.0, 1.0),
                band(C::SmallPass, false, C::SmallSharpen, 50.0, 2.0),
                band(C::MediumPass, false, C::MediumSharpen, 100.0, 4.0),
                band(C::CoarsePass, false, C::CoarseSharpen, 100.0, 8.0),
            ],
            luma: (number(C::Luma, 100.0) / 100.0) as f32,
            chroma: (number(C::Chroma, 100.0) / 100.0) as f32,
            red: (number(C::Red, 100.0) / 100.0) as f32,
            green: (number(C::Green, 100.0) / 100.0) as f32,
            blue: (number(C::Blue, 100.0) / 100.0) as f32,
            range_on: flag(C::RangeOn, false),
            shadow_th: (number(C::ShadowThreshold, 12.0) / 100.0) as f32,
            mid_lo_th: (number(C::MidtoneLowThreshold, 36.0) / 100.0) as f32,
            mid_hi_th: (number(C::MidtoneHighThreshold, 64.0) / 100.0) as f32,
            high_th: (number(C::HighlightThreshold, 88.0) / 100.0) as f32,
            shadow_g: (number(C::Shadow, 100.0) / 100.0) as f32,
            mid_g: (number(C::Midtone, 100.0) / 100.0) as f32,
            high_g: (number(C::Highlight, 100.0) / 100.0) as f32,
            mix_original: number(C::MixWithOriginal, 0.0).clamp(0.0, 100.0),
            store: params.store(),
        }
    }
}

struct Passes<'a> {
    rt: &'a Runtime,
    format: wgpu::TextureFormat,
}

impl Passes<'_> {
    fn kernel(
        &self,
        entry: &'static str,
        workgroup: [u32; 3],
        bindings: Vec<(u32, Binding)>,
        format_dependent: bool,
    ) -> Result<Arc<Kernel>, RenderError> {
        let variant_fmt = if format_dependent {
            self.format
        } else {
            wgpu::TextureFormat::Rgba32Float
        };
        let key = KernelKey {
            owner: Arc::from(ID),
            entry: Arc::from(entry),
            variant: gpu::format_key(variant_fmt),
        };
        self.rt.kernel(&key, || {
            let format = crate::blur::format_name(variant_fmt)?;
            Ok(KernelSource {
                label: "bae.effects.magic_sharp",
                wgsl: [crate::common::STORED, WGSL]
                    .concat()
                    .replace("WORKING_FORMAT", format),
                entry,
                bindings,
                workgroup,
            })
        })
    }

    fn guided_ab_tiled(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel(
            "guided_ab_tiled",
            [16, 8, 1],
            vec![
                (0, Binding::Uniform(UNIFORM)),
                (1, Binding::Texture),
                (10, Binding::Storage(wgpu::TextureFormat::Rgba32Float)),
                (11, Binding::Storage(wgpu::TextureFormat::Rgba32Float)),
            ],
            false,
        )
    }

    fn guided_mean_ab_tiled(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel(
            "guided_mean_ab_tiled",
            [16, 8, 1],
            vec![
                (0, Binding::Uniform(UNIFORM)),
                (2, Binding::Texture),
                (3, Binding::Texture),
                (10, Binding::Storage(wgpu::TextureFormat::Rgba32Float)),
                (11, Binding::Storage(wgpu::TextureFormat::Rgba32Float)),
            ],
            false,
        )
    }

    fn box_h_moments(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel(
            "box_h_moments",
            [8, 8, 1],
            vec![
                (0, Binding::Uniform(UNIFORM)),
                (1, Binding::Texture),
                (10, Binding::Storage(wgpu::TextureFormat::Rgba32Float)),
                (11, Binding::Storage(wgpu::TextureFormat::Rgba32Float)),
            ],
            false,
        )
    }

    fn box_v_ab(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel(
            "box_v_ab",
            [8, 8, 1],
            vec![
                (0, Binding::Uniform(UNIFORM)),
                (2, Binding::Texture),
                (3, Binding::Texture),
                (10, Binding::Storage(wgpu::TextureFormat::Rgba32Float)),
                (11, Binding::Storage(wgpu::TextureFormat::Rgba32Float)),
            ],
            false,
        )
    }

    fn box_h_ab(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel(
            "box_h_ab",
            [8, 8, 1],
            vec![
                (0, Binding::Uniform(UNIFORM)),
                (2, Binding::Texture),
                (3, Binding::Texture),
                (10, Binding::Storage(wgpu::TextureFormat::Rgba32Float)),
                (11, Binding::Storage(wgpu::TextureFormat::Rgba32Float)),
            ],
            false,
        )
    }

    fn box_v_mean_ab(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel(
            "box_v_mean_ab",
            [8, 8, 1],
            vec![
                (0, Binding::Uniform(UNIFORM)),
                (2, Binding::Texture),
                (3, Binding::Texture),
                (10, Binding::Storage(wgpu::TextureFormat::Rgba32Float)),
                (11, Binding::Storage(wgpu::TextureFormat::Rgba32Float)),
            ],
            false,
        )
    }

    fn compose(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel(
            "compose",
            [8, 8, 1],
            vec![
                (0, Binding::Uniform(UNIFORM)),
                (1, Binding::Texture),
                (2, Binding::Texture),
                (3, Binding::Texture),
                (4, Binding::Texture),
                (5, Binding::Texture),
                (6, Binding::Texture),
                (7, Binding::Texture),
                (8, Binding::Texture),
                (9, Binding::Texture),
                (12, Binding::Storage(self.format)),
            ],
            true,
        )
    }
}

/// Compiles the Magic Sharp compute pipelines ahead of their first use.
#[allow(dead_code)] // Wired into project_warmup during integration.
pub(crate) fn prewarm(rt: &Runtime, format: wgpu::TextureFormat) -> Result<(), RenderError> {
    let passes = Passes { rt, format };
    passes.guided_ab_tiled()?;
    passes.guided_mean_ab_tiled()?;
    passes.box_h_moments()?;
    passes.box_v_ab()?;
    passes.box_h_ab()?;
    passes.box_v_mean_ab()?;
    passes.compose()?;
    Ok(())
}

fn rect4(r: IRect) -> [i32; 4] {
    [r.x0, r.y0, r.width() as i32, r.height() as i32]
}

fn alpha_mode(alpha: ImageAlpha) -> u32 {
    match alpha {
        ImageAlpha::Premultiplied => 0,
        ImageAlpha::Straight => 1,
        ImageAlpha::Opaque => 2,
    }
}

fn write_guided_uniform(
    dst: IRect,
    src: IRect,
    origin: [u32; 2],
    alpha: ImageAlpha,
    anchor: [i32; 2],
    geom: &BandGeometry,
    eps: f32,
) -> UniformWriter {
    let mut w = UniformWriter::with_size(UNIFORM as usize);
    w.i32s(0, &rect4(dst))
        .i32s(16, &rect4(src))
        .u32(32, origin[0])
        .u32(36, origin[1])
        .u32(40, alpha_mode(alpha))
        .u32(44, Store::All as u32)
        .i32s(
            48,
            &[
                anchor[0],
                anchor[1],
                geom.full_sub.width() as i32,
                geom.full_sub.height() as i32,
            ],
        )
        .i32s(64, &[geom.stride, geom.taps, 0, 0])
        .f32s(80, &[geom.norm, geom.outer_w, eps, 0.0]);
    w
}

fn encode_band(
    target: &mut dyn EffectTarget,
    rt: &Runtime,
    passes: &Passes<'_>,
    input: &GpuImage,
    anchor: [i32; 2],
    geom: &BandGeometry,
    eps: f32,
) -> Result<(GpuImage, GpuImage), RenderError> {
    let f32_fmt = wgpu::TextureFormat::Rgba32Float;
    let ab_a = target.allocate_format(geom.need_moments, 1.0, f32_fmt)?;
    let ab_b = target.allocate_format(geom.need_moments, 1.0, f32_fmt)?;
    let mean_a = target.allocate_format(geom.need_ab, 1.0, f32_fmt)?;
    let mean_b = target.allocate_format(geom.need_ab, 1.0, f32_fmt)?;

    if geom.taps <= MAX_TILED_TAPS {
        let u1 = write_guided_uniform(
            geom.need_moments,
            input.rect,
            input.origin,
            input.alpha,
            anchor,
            geom,
            eps,
        );
        let off1 = gpu::push_uniform(rt, &u1);
        let k1 = passes.guided_ab_tiled()?;
        let g1 = rt.bind_group(
            &k1,
            &[
                Resource::Uniform,
                Resource::View(&input.view),
                Resource::View(&ab_a.view),
                Resource::View(&ab_b.view),
            ],
        );
        gpu::dispatch(
            target.compute_pass(),
            &k1,
            &g1,
            &[off1],
            geom.need_moments.size(),
        );

        let u2 = write_guided_uniform(
            geom.need_ab,
            geom.need_moments,
            [0, 0],
            ImageAlpha::Premultiplied,
            anchor,
            geom,
            eps,
        );
        let off2 = gpu::push_uniform(rt, &u2);
        let k2 = passes.guided_mean_ab_tiled()?;
        let g2 = rt.bind_group(
            &k2,
            &[
                Resource::Uniform,
                Resource::View(&ab_a.view),
                Resource::View(&ab_b.view),
                Resource::View(&mean_a.view),
                Resource::View(&mean_b.view),
            ],
        );
        gpu::dispatch(
            target.compute_pass(),
            &k2,
            &g2,
            &[off2],
            geom.need_ab.size(),
        );
    } else {
        let need_h = IRect::new(
            geom.need_moments.x0,
            (geom.need_moments.y0 - geom.taps).max(geom.full_sub.y0),
            geom.need_moments.x1,
            (geom.need_moments.y1 + geom.taps).min(geom.full_sub.y1),
        );
        let tmp_i = target.allocate_format(need_h, 1.0, f32_fmt)?;
        let tmp_ii = target.allocate_format(need_h, 1.0, f32_fmt)?;

        let u_hm = write_guided_uniform(
            need_h,
            input.rect,
            input.origin,
            input.alpha,
            anchor,
            geom,
            eps,
        );
        let off_hm = gpu::push_uniform(rt, &u_hm);
        let k_hm = passes.box_h_moments()?;
        let g_hm = rt.bind_group(
            &k_hm,
            &[
                Resource::Uniform,
                Resource::View(&input.view),
                Resource::View(&tmp_i.view),
                Resource::View(&tmp_ii.view),
            ],
        );
        gpu::dispatch(
            target.compute_pass(),
            &k_hm,
            &g_hm,
            &[off_hm],
            need_h.size(),
        );

        let u_vab = write_guided_uniform(
            geom.need_moments,
            need_h,
            [0, 0],
            ImageAlpha::Premultiplied,
            anchor,
            geom,
            eps,
        );
        let off_vab = gpu::push_uniform(rt, &u_vab);
        let k_vab = passes.box_v_ab()?;
        let g_vab = rt.bind_group(
            &k_vab,
            &[
                Resource::Uniform,
                Resource::View(&tmp_i.view),
                Resource::View(&tmp_ii.view),
                Resource::View(&ab_a.view),
                Resource::View(&ab_b.view),
            ],
        );
        gpu::dispatch(
            target.compute_pass(),
            &k_vab,
            &g_vab,
            &[off_vab],
            geom.need_moments.size(),
        );

        let need_ab_h = IRect::new(
            geom.need_ab.x0,
            (geom.need_ab.y0 - geom.taps).max(geom.full_sub.y0),
            geom.need_ab.x1,
            (geom.need_ab.y1 + geom.taps).min(geom.full_sub.y1),
        );
        let tmp_a = target.allocate_format(need_ab_h, 1.0, f32_fmt)?;
        let tmp_b = target.allocate_format(need_ab_h, 1.0, f32_fmt)?;

        let u_hab = write_guided_uniform(
            need_ab_h,
            geom.need_moments,
            [0, 0],
            ImageAlpha::Premultiplied,
            anchor,
            geom,
            eps,
        );
        let off_hab = gpu::push_uniform(rt, &u_hab);
        let k_hab = passes.box_h_ab()?;
        let g_hab = rt.bind_group(
            &k_hab,
            &[
                Resource::Uniform,
                Resource::View(&ab_a.view),
                Resource::View(&ab_b.view),
                Resource::View(&tmp_a.view),
                Resource::View(&tmp_b.view),
            ],
        );
        gpu::dispatch(
            target.compute_pass(),
            &k_hab,
            &g_hab,
            &[off_hab],
            need_ab_h.size(),
        );

        let u_vm = write_guided_uniform(
            geom.need_ab,
            need_ab_h,
            [0, 0],
            ImageAlpha::Premultiplied,
            anchor,
            geom,
            eps,
        );
        let off_vm = gpu::push_uniform(rt, &u_vm);
        let k_vm = passes.box_v_mean_ab()?;
        let g_vm = rt.bind_group(
            &k_vm,
            &[
                Resource::Uniform,
                Resource::View(&tmp_a.view),
                Resource::View(&tmp_b.view),
                Resource::View(&mean_a.view),
                Resource::View(&mean_b.view),
            ],
        );
        gpu::dispatch(
            target.compute_pass(),
            &k_vm,
            &g_vm,
            &[off_vm],
            geom.need_ab.size(),
        );
    }

    Ok((mean_a, mean_b))
}

fn render_sharpen(
    target: &mut dyn EffectTarget,
    look: &Look,
    layer_box: IRect,
    input: &GpuImage,
    roi: IRect,
) -> Result<GpuImage, RenderError> {
    let out_rect = roi.intersect(&input.rect);
    if out_rect.is_empty() || look.is_identity() {
        return Ok(input.clone());
    }

    let rt = gpu::runtime(target.gpu());
    let passes = Passes {
        rt: &rt,
        format: target.format(),
    };
    let eps = look.eps();
    let anchor = [layer_box.x0, layer_box.y0];

    let specs = look.active_bands();
    let mut geoms = Vec::with_capacity(specs.len());
    let mut band_imgs: Vec<(GpuImage, GpuImage)> = Vec::with_capacity(specs.len());
    for spec in specs {
        let geom = plan_band(spec, look.radius, layer_box, out_rect);
        let pair = encode_band(target, &rt, &passes, input, anchor, &geom, eps)?;
        geoms.push(geom);
        band_imgs.push(pair);
    }

    let out = target.allocate(out_rect, 1.0)?;

    let mut band_rects = [[0i32; 4]; 4];
    let mut band_strides = [1i32; 4];
    let mut band_weights = [0.0f32; 4];
    for (i, g) in geoms.iter().enumerate() {
        band_rects[i] = rect4(g.need_ab);
        band_strides[i] = g.stride;
        band_weights[i] = g.weight;
    }

    let mut w = UniformWriter::with_size(UNIFORM as usize);
    w.i32s(0, &rect4(out_rect))
        .i32s(16, &rect4(input.rect))
        .u32(32, input.origin[0])
        .u32(36, input.origin[1])
        .u32(40, alpha_mode(input.alpha))
        .u32(44, look.store as u32)
        .i32s(
            48,
            &[
                anchor[0],
                anchor[1],
                geoms.len() as i32,
                i32::from(look.range_on),
            ],
        )
        .i32s(96, &band_rects[0])
        .i32s(112, &band_rects[1])
        .i32s(128, &band_rects[2])
        .i32s(144, &band_rects[3])
        .i32s(160, &band_strides)
        .f32s(176, &band_weights)
        .f32s(
            192,
            &[
                (2.0 * look.amount / 100.0) as f32,
                (look.threshold / 100.0) as f32,
                (1.0 - look.mix_original / 100.0) as f32,
                look.luma,
            ],
        )
        .f32s(208, &[look.chroma, look.red, look.green, look.blue])
        .f32s(
            224,
            &[look.shadow_th, look.mid_lo_th, look.mid_hi_th, look.high_th],
        )
        .f32s(240, &[look.shadow_g, look.mid_g, look.high_g, 0.0]);
    let offset = gpu::push_uniform(&rt, &w);

    let view_pair = |idx: usize| -> (&wgpu::TextureView, &wgpu::TextureView) {
        band_imgs
            .get(idx)
            .map_or((&input.view, &input.view), |(a, b)| (&a.view, &b.view))
    };
    let (a0, b0) = view_pair(0);
    let (a1, b1) = view_pair(1);
    let (a2, b2) = view_pair(2);
    let (a3, b3) = view_pair(3);

    let compose = passes.compose()?;
    let group = rt.bind_group(
        &compose,
        &[
            Resource::Uniform,
            Resource::View(&input.view),
            Resource::View(a0),
            Resource::View(b0),
            Resource::View(a1),
            Resource::View(b1),
            Resource::View(a2),
            Resource::View(b2),
            Resource::View(a3),
            Resource::View(b3),
            Resource::View(&out.view),
        ],
    );
    gpu::dispatch(
        target.compute_pass(),
        &compose,
        &group,
        &[offset],
        out_rect.size(),
    );
    Ok(out)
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
        if look.is_identity() {
            return output_roi;
        }
        let ref_h = if !params.layer_bounds.is_empty() {
            f64::from(image_grid::layer_rect(params).height().max(1))
        } else {
            f64::from(output_roi.height().max(1))
        };
        let mut margin = 0i32;
        for spec in look.active_bands() {
            let r_px = (look.radius * spec.mult * (ref_h / REF_HEIGHT)).max(0.0);
            let stride = (r_px.floor() as i32).clamp(1, 4);
            let r_sub = r_px / f64::from(stride);
            let taps = r_sub.floor() as i32 + i32::from(r_sub.fract() > 1e-6);
            // Two box passes at `stride` + 1-tap bilinear interpolation footprint.
            margin = margin.max((2 * taps + 2) * stride);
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

impl Effect for MagicSharp {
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

impl TargetEffect for MagicSharp {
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
    use super::*;
    use crate::target::Standalone;

    fn upload_rgba32f(gpu: &bae_gpu::GpuContext, w: u32, h: u32, rgba: &[f32]) -> wgpu::Texture {
        let mut bytes = Vec::with_capacity(rgba.len() * 4);
        for &f in rgba {
            bytes.extend_from_slice(&f.to_le_bytes());
        }
        let tex = gpu.device().create_texture(&wgpu::TextureDescriptor {
            label: Some("magic_sharp_test_in"),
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

    fn readback_rgba32f(gpu: &bae_gpu::GpuContext, img: &GpuImage) -> Vec<f32> {
        let [w, h] = img.texel_size();
        let bytes_per_row = (w * 16).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buf = gpu.device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("magic_sharp_test_readback"),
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

    fn render_effect(params: Vec<(u32, Value)>) -> RenderEffect {
        RenderEffect {
            path: "/comp/layers/l1/effects/e1".parse().unwrap(),
            effect: ID.into(),
            enabled: true,
            params,
        }
    }

    #[test]
    fn stand_in_resolves_supported_and_rejects_unsupported() {
        let def = controls::tests::magic_sharp_plugin();
        let effect = MagicSharp::of(&def).expect("stand-in");
        let path: bae_model::PrimPath = "/comp/layers/l1/effects/e1".parse().unwrap();

        let ok = RenderEffect {
            path: path.clone(),
            effect: "BCC_MAGICSHARP".into(),
            enabled: true,
            params: vec![
                (1000, Value::Float(100.0)),
                (1001, Value::Float(2.0)),
                (1002, Value::Float(1.5)),
                (1003, Value::Float(97.3)),
                (1006, Value::Float(230.0)),
                (1007, Value::Bool(true)),
                (1008, Value::Float(100.0)),
                // Stale .aep FX-Editor IDs outside plugin.params must be ignored:
                (27, Value::Int(0)),
                (240, Value::Int(1)),
                (369, Value::Int(0)),
            ],
        };
        let resolved = effect.resolve_alias_by_keys(&ok, &mut |_| Vec::new());
        assert_eq!(resolved.as_ref().map(|(_, r)| r.effect.as_str()), Some(ID));

        let pixel_chooser_on = RenderEffect {
            path: path.clone(),
            effect: "BCC_MAGICSHARP".into(),
            enabled: true,
            params: vec![(102, Value::Int(2))],
        };
        assert!(
            effect
                .resolve_alias_by_keys(&pixel_chooser_on, &mut |_| Vec::new())
                .is_none()
        );

        let compare_on = RenderEffect {
            path,
            effect: "BCC_MAGICSHARP".into(),
            enabled: true,
            params: vec![(9001, Value::Int(2))],
        };
        assert!(
            effect
                .resolve_alias_by_keys(&compare_on, &mut |_| Vec::new())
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
    fn gpu_tiled_roi_matches_full_frame_and_preserves_alpha() {
        let Ok(gpu) = bae_gpu::GpuContext::new_headless(Default::default()) else {
            return;
        };
        let def = controls::tests::magic_sharp_plugin();
        let effect = MagicSharp::of(&def).expect("stand-in");

        let (w, h) = (128u32, 128u32);
        let mut rgba = vec![0.0f32; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                let v = if x < 64 { 0.25 } else { 0.75 };
                let a = if x > 110 { 0.5 } else { 1.0 };
                rgba[i] = v * a;
                rgba[i + 1] = (v * 0.8 + 0.1) * a;
                rgba[i + 2] = (1.0 - v) * a;
                rgba[i + 3] = a;
            }
        }
        let tex = upload_rgba32f(&gpu, w, h, &rgba);
        let full_rect = IRect::from_size(w, h);
        let input = Standalone::image(tex, full_rect, ImageAlpha::Premultiplied);

        // Include Coarse Pass with large radius to exercise BOTH tiled and separable paths.
        let instance = render_effect(vec![
            (1000, Value::Float(100.0)),
            (1001, Value::Float(1.0)),
            (1002, Value::Float(5.0)),
            (1003, Value::Float(85.0)),
            (1005, Value::Bool(true)),
            (1006, Value::Float(150.0)),
            (1007, Value::Bool(true)),
            (1008, Value::Float(100.0)),
            (1011, Value::Bool(true)),
            (1012, Value::Float(80.0)),
        ]);
        let mut params = EffectParams::new(&instance);
        params.layer_bounds = full_rect;
        params.float = true;

        let mut target = Standalone::new(gpu.clone(), wgpu::TextureFormat::Rgba32Float);
        let full_out = target
            .render(&effect, &params, &input, full_rect)
            .expect("full render");
        target.finish().expect("finish full");
        let full_px = readback_rgba32f(&gpu, &full_out);

        let tile = IRect::new(33, 27, 97, 99);
        let tile_out = target
            .render(&effect, &params, &input, tile)
            .expect("tile render");
        target.finish().expect("finish tile");
        let tile_px = readback_rgba32f(&gpu, &tile_out);

        let mut max_diff = 0.0f32;
        for ty in 0..tile.height() {
            for tx in 0..tile.width() {
                let fx = (tile.x0 + tx as i32) as usize;
                let fy = (tile.y0 + ty as i32) as usize;
                let fi = (fy * w as usize + fx) * 4;
                let ti = ((ty * tile.width() + tx) * 4) as usize;
                for c in 0..4 {
                    max_diff = max_diff.max((full_px[fi + c] - tile_px[ti + c]).abs());
                }
                // Alpha is preserved identically.
                assert!((full_px[fi + 3] - rgba[fi + 3]).abs() < 1e-6);
            }
        }
        assert!(
            max_diff < 1e-5,
            "tiled ROI diverged from full-frame render: max_diff={max_diff}"
        );
    }

    #[test]
    fn half_and_quarter_scale_keep_matching_spatial_filter() {
        let def = controls::tests::magic_sharp_plugin();
        let effect = MagicSharp::of(&def).expect("stand-in");
        let instance = render_effect(vec![
            (1000, Value::Float(100.0)),
            (1002, Value::Float(1.5)),
            (1005, Value::Bool(true)),
            (1007, Value::Bool(true)),
        ]);
        let mut p_full = EffectParams::new(&instance);
        p_full.layer_bounds = IRect::from_size(1080, 1080);
        p_full.scale = 1.0;

        let mut p_half = EffectParams::new(&instance);
        p_half.layer_bounds = IRect::from_size(1080, 1080);
        p_half.scale = 0.5;

        let mut p_quarter = EffectParams::new(&instance);
        p_quarter.layer_bounds = IRect::from_size(1080, 1080);
        p_quarter.scale = 0.25;

        let roi_full = effect.0.input_roi(&p_full, IRect::new(100, 100, 200, 200));
        let roi_half = effect.0.input_roi(&p_half, IRect::new(50, 50, 100, 100));
        let roi_quarter = effect.0.input_roi(&p_quarter, IRect::new(25, 25, 50, 50));

        let m_full = 100 - roi_full.x0;
        let m_half = 50 - roi_half.x0;
        let m_quarter = 25 - roi_quarter.x0;
        assert!(m_full >= m_half && m_half >= m_quarter && m_quarter > 0);

        // Verify half/quarter resolution execute cleanly on GPU in BAE's pixel_scale contract.
        let Ok(gpu) = bae_gpu::GpuContext::new_headless(Default::default()) else {
            return;
        };
        let mut target = Standalone::new(gpu.clone(), wgpu::TextureFormat::Rgba32Float);
        let layer_rect = IRect::from_size(128, 128);
        for (scale, size) in [(0.5_f64, 64u32), (0.25_f64, 32u32)] {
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
                "expected sharpening at scale={scale}: mid_l={mid_l}, mid_r={mid_r}"
            );
        }
    }

    #[test]
    fn gpu_8bit_clamps_and_32bit_preserves_hdr_undershoot_and_tuning() {
        let Ok(gpu) = bae_gpu::GpuContext::new_headless(Default::default()) else {
            return;
        };
        let def = controls::tests::magic_sharp_plugin();
        let effect = MagicSharp::of(&def).expect("stand-in");

        let (w, h) = (64u32, 64u32);
        let rect = IRect::from_size(w, h);
        // High-contrast step (0.0 -> 1.0 on R, 0.2 -> 0.8 on G/B) + HDR 1.5 block.
        let mut rgba = vec![0.0f32; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                let (r, g, b) = if y >= 48 && x >= 48 {
                    (1.5, 1.5, 1.5)
                } else if x < 32 {
                    (0.0, 0.2, 0.8)
                } else {
                    (1.0, 0.8, 0.2)
                };
                rgba[i] = r;
                rgba[i + 1] = g;
                rgba[i + 2] = b;
                rgba[i + 3] = 1.0;
            }
        }
        let inp32 = Standalone::image(
            upload_rgba32f(&gpu, w, h, &rgba),
            rect,
            ImageAlpha::Premultiplied,
        );
        let rgba_clamped: Vec<f32> = rgba.iter().map(|v| v.clamp(0.0, 1.0)).collect();
        let inp16 = Standalone::image(
            upload_rgba16f(&gpu, w, h, &rgba_clamped),
            rect,
            ImageAlpha::Premultiplied,
        );

        let strong = render_effect(vec![
            (1000, Value::Float(100.0)),
            (1001, Value::Float(0.0)),
            (1002, Value::Float(3.0)),
            (1003, Value::Float(0.0)),
            (1005, Value::Bool(true)),
            (1006, Value::Float(250.0)),
        ]);

        // 32f preserves HDR > 1.0 and edge negative undershoot < 0.0.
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
        assert!(
            min_r < -0.05,
            "32f should preserve negative undershoot, got {min_r}"
        );
        assert!(
            max_r > 1.5,
            "32f should preserve HDR overshoot, got {max_r}"
        );

        // 8u clamps strictly to [0, 1].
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
                chunk[0] >= 0.0 && chunk[0] <= 1.0,
                "8u must stay in [0, 1], got {}",
                chunk[0]
            );
        }

        // Mix with Original = 100% acts as identity.
        let mix100 = render_effect(vec![(1000, Value::Float(100.0)), (16, Value::Float(100.0))]);
        let mut pm = EffectParams::new(&mix100);
        pm.layer_bounds = rect;
        pm.float = true;
        let out_id = t32.render(&effect, &pm, &inp32, rect).expect("mix100");
        t32.finish().expect("finish mix100");
        let px_id = readback_rgba32f(&gpu, &out_id);
        let max_id = px_id
            .iter()
            .zip(&rgba)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(
            max_id < 1e-6,
            "Mix 100% must be identity, max_diff={max_id}"
        );

        // Luma=100, Chroma=0 applies identical delta to R, G, B.
        let luma_only = render_effect(vec![
            (1000, Value::Float(100.0)),
            (1001, Value::Float(0.0)),
            (1002, Value::Float(2.0)),
            (1003, Value::Float(0.0)),
            (1015, Value::Float(100.0)),
            (1016, Value::Float(0.0)),
        ]);
        let mut pl = EffectParams::new(&luma_only);
        pl.layer_bounds = rect;
        pl.float = true;
        let out_l = t32.render(&effect, &pl, &inp32, rect).expect("luma");
        t32.finish().expect("finish luma");
        let px_l = readback_rgba32f(&gpu, &out_l);
        let idx = ((20 * w + 32) * 4) as usize;
        let dr = px_l[idx] - rgba[idx];
        let dg = px_l[idx + 1] - rgba[idx + 1];
        let db = px_l[idx + 2] - rgba[idx + 2];
        assert!((dr - dg).abs() < 1e-5 && (dg - db).abs() < 1e-5);
    }

    fn upload_rgba16f(gpu: &bae_gpu::GpuContext, w: u32, h: u32, rgba: &[f32]) -> wgpu::Texture {
        let mut bytes = Vec::with_capacity(rgba.len() * 2);
        for &f in rgba {
            bytes.extend_from_slice(&half::f16::from_f32(f).to_le_bytes());
        }
        let tex = gpu.device().create_texture(&wgpu::TextureDescriptor {
            label: Some("magic_sharp_test_in16"),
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

    fn readback_rgba16f(gpu: &bae_gpu::GpuContext, img: &GpuImage) -> Vec<f32> {
        let [w, h] = img.rect.size();
        let bytes_per_row = (w * 8).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buf = gpu.device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("magic_sharp_test_readback16"),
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
}
