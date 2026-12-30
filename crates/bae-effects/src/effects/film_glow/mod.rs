//! Threshold/boost/desat extraction, pyramid separable 2-box tent blur, and
//! composite BAE draws for BCC+ Film Glow (`BCC_FILMGLOW`) where it is installed:
//! an independent clean-room GPU implementation calibrated against the plug-in's
//! public controls (`docs/effects/film-glow.md` has the measurements).
//!
//! Modes handled by the plug-in alone (PixelChooser / Mocha masks, Compare Mode,
//! Beat Reactor, Allow Resizing, RGB Independent Glows, Secondary Glow, Glow Matte
//! Layer, non-black Threshold Color, non-default Desaturation / Boost Alpha, non-zero
//! Glow from Alpha / Glow Under Source, unsupported Edge/Blend/View choices,
//! non-premultiplied processing, modified Mocha data, or unknown non-default
//! parameters) are checked in [`controls`]: an effect that uses any of them falls
//! back to the plug-in from its first frame to its last.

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

use controls::{
    BLEND_SCREEN, Control, Controls, EDGE_REFLECT, VIEW_GLOW, VIEW_OUTPUT, VIEW_THRESHOLD,
    VIEW_THRESHOLD_BOOST_DESAT,
};

/// Built-in effect identifier for BAE's GPU Film Glow stand-in.
pub const ID: &str = "bae.effects/film-glow";

const WGSL: bae_gpu::Wgsl = crate::wgsl!("film_glow.wgsl");
const UNIFORM: u32 = 320;
const REF_HEIGHT_512: f64 = 512.0;
const BOX_RADIUS_PER_UNIT_512: f64 = 0.717;
const MAX_DIRECT_BOX_RADIUS: f64 = 18.0;
const MAX_TAPS: i32 = 44;

// Calibrated below-threshold channel-deficit scale (normalized to Intensity = 100).
const FG_W: f64 = 0.733830;
const FG_PW: f64 = 1.844609;

/// BCC+ Film Glow as BAE draws it: in the registry ([`ID`]) for no plug-in,
/// and for an installed one ([`Effect::stand_in`]) with its controls.
#[derive(Debug)]
pub struct FilmGlow(Arc<Glow>);

#[derive(Debug)]
struct Glow {
    def: EffectDef,
    controls: Option<Controls>,
}

impl Default for FilmGlow {
    fn default() -> Self {
        Self::with(None)
    }
}

impl FilmGlow {
    fn with(controls: Option<Controls>) -> Self {
        let def = EffectDef {
            match_name: ID.to_owned(),
            name: "Film Glow".to_owned(),
            category: String::new(),
            plugin: None,
            params: Vec::new(),
            thread_safe: true,
            gpu: true,
        };
        Self(Arc::new(Glow { def, controls }))
    }

    /// Stand-in for an installed BCC+ Film Glow effect definition.
    pub fn of(plugin: &EffectDef) -> Option<Self> {
        Some(Self::with(Some(Controls::of(plugin)?)))
    }
}

#[derive(Clone, Copy, Debug)]
struct Look {
    view: i64,
    intensity: f64,
    color: [f64; 3],
    radius: f64,
    radius_x: f64,
    radius_y: f64,
    threshold: f64,
    edge_mode: i64,
    blend_mode: i64,
    mix_original: f64,
    store: Store,
}

impl Look {
    fn is_identity(&self) -> bool {
        if self.mix_original >= 100.0 {
            return true;
        }
        self.view == VIEW_OUTPUT && self.intensity <= 0.0
    }

    fn needs_blur(&self) -> bool {
        (self.view == VIEW_OUTPUT || self.view == VIEW_GLOW) && self.radius > 1e-6
    }

    fn box_radii(&self, ref_h: f64) -> (f64, f64) {
        if !self.needs_blur() {
            return (0.0, 0.0);
        }
        let base = BOX_RADIUS_PER_UNIT_512 * self.radius * (ref_h / REF_HEIGHT_512);
        let rx = (base * (self.radius_x / 100.0)).max(0.0);
        let ry = (base * (self.radius_y / 100.0)).max(0.0);
        (rx, ry)
    }

    fn d_scale(&self) -> f32 {
        let th = (self.threshold / 100.0).clamp(0.0, 1.0);
        if th > 1e-6 {
            (FG_W * th.powf(FG_PW)) as f32
        } else {
            0.0
        }
    }

    fn gain_rgb(&self) -> [f32; 4] {
        let scale = self.intensity / 100.0;
        [
            (self.color[0] * scale) as f32,
            (self.color[1] * scale) as f32,
            (self.color[2] * scale) as f32,
            0.0,
        ]
    }
}

impl Glow {
    fn look(&self, params: &EffectParams<'_>) -> Look {
        use Control as C;
        let controls = self.controls.as_ref();
        let value = |c| controls.and_then(|all| all.value(c, |id| params.value(id)));
        let choice = |c, default| {
            controls
                .and_then(|all| all.choice(c, |id| params.value(id)))
                .unwrap_or(default)
        };
        let number = |c, default: f64| match value(c) {
            Some(Value::Float(v)) => *v,
            Some(Value::Int(v)) => *v as f64,
            Some(Value::Bool(b)) => f64::from(u8::from(*b)),
            _ => default,
        };
        let color = match value(C::Color) {
            Some(Value::Color([r, g, b, _])) => [*r, *g, *b],
            _ => [1.0, 1.0, 1.0],
        };

        Look {
            view: choice(C::View, VIEW_OUTPUT),
            intensity: number(C::Intensity, 62.0).max(0.0),
            color,
            radius: number(C::Radius, 30.0).max(0.0),
            radius_x: number(C::RadiusX, 100.0).max(0.0),
            radius_y: number(C::RadiusY, 100.0).max(0.0),
            threshold: number(C::Threshold, 37.0).clamp(0.0, 100.0),
            edge_mode: choice(C::EdgeMode, EDGE_REFLECT),
            blend_mode: choice(C::BlendMode, BLEND_SCREEN),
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
    ) -> Result<Arc<Kernel>, RenderError> {
        let key = KernelKey {
            owner: Arc::from(ID),
            entry: Arc::from(entry),
            variant: gpu::format_key(self.format),
        };
        self.rt.kernel(&key, || {
            let format = crate::blur::format_name(self.format)?;
            Ok(KernelSource {
                label: "bae.effects.film_glow",
                wgsl: [crate::common::STORED, WGSL]
                    .concat()
                    .replace("WORKING_FORMAT", format),
                entry,
                bindings,
                workgroup,
            })
        })
    }

    fn extract_glow_down(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel(
            "extract_glow_down",
            [8, 8, 1],
            vec![
                (0, Binding::Uniform(UNIFORM)),
                (1, Binding::Texture),
                (3, Binding::Storage(self.format)),
            ],
        )
    }

    fn downsample(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel(
            "downsample",
            [8, 8, 1],
            vec![
                (0, Binding::Uniform(UNIFORM)),
                (1, Binding::Texture),
                (3, Binding::Storage(self.format)),
            ],
        )
    }

    fn conv_h(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel(
            "conv_h",
            [128, 1, 1],
            vec![
                (0, Binding::Uniform(UNIFORM)),
                (1, Binding::Texture),
                (3, Binding::Storage(self.format)),
            ],
        )
    }

    fn conv_v(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel(
            "conv_v",
            [8, 16, 1],
            vec![
                (0, Binding::Uniform(UNIFORM)),
                (1, Binding::Texture),
                (3, Binding::Storage(self.format)),
            ],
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
                (3, Binding::Storage(self.format)),
            ],
        )
    }
}

/// Compiles the Film Glow compute pipelines ahead of their first use.
#[allow(dead_code)] // Wired into project_warmup during integration.
pub(crate) fn prewarm(rt: &Runtime, format: wgpu::TextureFormat) -> Result<(), RenderError> {
    let passes = Passes { rt, format };
    passes.extract_glow_down()?;
    passes.downsample()?;
    passes.conv_h()?;
    passes.conv_v()?;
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

fn choose_factor(r_box: f64) -> i32 {
    let mut f = 1i32;
    while r_box / f64::from(f) > MAX_DIRECT_BOX_RADIUS && f < 64 {
        f *= 2;
    }
    f
}

/// Builds symmetric 1D tent weights (`box(W_c) * box(W_c)`) for offsets `0..=radius`.
fn tent_weights(r_box: f64, factor: i32) -> (i32, [f32; 48]) {
    let mut out = [0.0f32; 48];
    if r_box <= 1e-6 {
        out[0] = 1.0;
        return (0, out);
    }
    let w_full = 2.0 * r_box + 1.0;
    let w_c = if factor <= 1 {
        w_full
    } else {
        let ratio = w_full / f64::from(factor);
        (ratio * ratio - 1.0).max(1.0).sqrt()
    };
    let r_c = ((w_c - 1.0) * 0.5).max(0.0);
    let ri = r_c.floor() as i32;
    let frac = r_c - f64::from(ri);
    let half_taps = (ri + i32::from(frac > 1e-9)).clamp(0, MAX_TAPS / 2);
    if half_taps == 0 {
        out[0] = 1.0;
        return (0, out);
    }

    let len = (2 * half_taps + 1) as usize;
    let mut box_w = vec![0.0f64; len];
    let mut sum = 0.0f64;
    for k in -half_taps..=half_taps {
        let wt = if k.abs() == half_taps && frac > 1e-9 {
            frac
        } else {
            1.0
        };
        box_w[(k + half_taps) as usize] = wt;
        sum += wt;
    }
    for wt in &mut box_w {
        *wt /= sum;
    }

    let radius = (2 * half_taps).min(MAX_TAPS);
    let mut tent = vec![0.0f64; (radius + 1) as usize];
    for a in -half_taps..=half_taps {
        let wa = box_w[(a + half_taps) as usize];
        for b in -half_taps..=half_taps {
            let d = (a + b).abs();
            if d <= radius {
                let factor_sym = if d == 0 { 1.0 } else { 0.5 };
                tent[d as usize] += wa * box_w[(b + half_taps) as usize] * factor_sym;
            }
        }
    }
    let norm = tent[0] + 2.0 * tent[1..].iter().sum::<f64>();
    for (i, &w) in tent.iter().enumerate() {
        out[i] = (w / norm) as f32;
    }
    (radius, out)
}

/// Expands 1D interval `[lo, hi)` by `radius` inside `[0, limit)` taking `edge_mode`
/// (including `Reflect` mirror folds near boundaries) into account.
fn expand_axis_for_edge(lo: i32, hi: i32, radius: i32, limit: i32, edge_mode: i64) -> (i32, i32) {
    if limit <= 0 {
        return (0, 0);
    }
    let mut a = (lo - radius).max(0);
    let mut b = (hi + radius).min(limit);
    if edge_mode == EDGE_REFLECT && radius > 0 {
        if radius >= limit - 1 {
            return (0, limit);
        }
        if lo < radius {
            let reflected_hi = (radius - lo + 1).min(limit);
            b = b.max(reflected_hi);
        }
        if hi + radius > limit {
            let reflected_lo = (2 * limit - 1 - hi - radius).max(0);
            a = a.min(reflected_lo);
        }
    }
    if a >= b {
        let clamped = lo.clamp(0, limit - 1);
        (clamped, clamped + 1)
    } else {
        (a, b)
    }
}

fn non_empty_intersect(a: IRect, b: IRect) -> IRect {
    let r = a.intersect(&b);
    if !r.is_empty() {
        return r;
    }
    let x = a.x0.clamp(b.x0, b.x1 - 1);
    let y = a.y0.clamp(b.y0, b.y1 - 1);
    IRect::new(x, y, x + 1, y + 1)
}

struct PyramidStage {
    sx: i32,
    sy: i32,
    prev_limit: (i32, i32),
    dst_rect: IRect,
}

struct PyramidPlan {
    fx: i32,
    fy: i32,
    rx: i32,
    ry: i32,
    wx: [f32; 48],
    wy: [f32; 48],
    coarse_limit: (i32, i32),
    stages: Vec<PyramidStage>,
    read_full_rel: IRect,
    after_h_rect: IRect,
    out_level_rect: IRect,
}

fn plan_pyramid(
    layer_box: IRect,
    out_rect: IRect,
    r_box_x: f64,
    r_box_y: f64,
    edge_mode: i64,
) -> PyramidPlan {
    let layer_w = layer_box.width().max(1) as i32;
    let layer_h = layer_box.height().max(1) as i32;
    let fx = choose_factor(r_box_x);
    let fy = choose_factor(r_box_y);
    let (rx, wx) = tent_weights(r_box_x, fx);
    let (ry, wy) = tent_weights(r_box_y, fy);

    let coarse_w = (layer_w + fx - 1) / fx;
    let coarse_h = (layer_h + fy - 1) / fy;
    let coarse_valid = IRect::new(0, 0, coarse_w, coarse_h);

    let rel_dst = IRect::new(
        out_rect.x0 - layer_box.x0,
        out_rect.y0 - layer_box.y0,
        out_rect.x1 - layer_box.x0,
        out_rect.y1 - layer_box.y0,
    );
    let coarse_span = |lo: i32, hi: i32, f: i32| -> (i32, i32) {
        if f <= 1 {
            (lo, hi)
        } else {
            let u0 = ((f64::from(lo) + 0.5) / f64::from(f) - 0.5).floor() as i32;
            let u1 = ((f64::from(hi - 1) + 0.5) / f64::from(f) - 0.5).floor() as i32 + 2;
            (u0, u1)
        }
    };
    let (ox0, ox1) = coarse_span(rel_dst.x0, rel_dst.x1, fx);
    let (oy0, oy1) = coarse_span(rel_dst.y0, rel_dst.y1, fy);
    let out_level_rect = non_empty_intersect(IRect::new(ox0, oy0, ox1, oy1), coarse_valid);

    let (hy0, hy1) = expand_axis_for_edge(
        out_level_rect.y0,
        out_level_rect.y1,
        ry,
        coarse_h,
        edge_mode,
    );
    let after_h_rect = IRect::new(out_level_rect.x0, hy0, out_level_rect.x1, hy1);

    let (nx0, nx1) =
        expand_axis_for_edge(after_h_rect.x0, after_h_rect.x1, rx, coarse_w, edge_mode);
    let need_coarse = IRect::new(nx0, after_h_rect.y0, nx1, after_h_rect.y1);

    let mut steps = Vec::new();
    let (mut cx, mut cy) = (1i32, 1i32);
    while cx < fx || cy < fy {
        let sx = if cx < fx { 2 } else { 1 };
        let sy = if cy < fy { 2 } else { 1 };
        let prev_w = (layer_w + cx - 1) / cx;
        let prev_h = (layer_h + cy - 1) / cy;
        cx *= sx;
        cy *= sy;
        steps.push((sx, sy, prev_w, prev_h));
    }

    let mut stage_rects = vec![IRect::EMPTY; steps.len()];
    let mut cur = need_coarse;
    for i in (0..steps.len()).rev() {
        stage_rects[i] = cur;
        let (sx, sy, prev_w, prev_h) = steps[i];
        let prev_valid = IRect::new(0, 0, prev_w, prev_h);
        let (px0, px1) = expand_axis_for_edge(cur.x0 * sx, cur.x1 * sx, 0, prev_w, edge_mode);
        let (py0, py1) = expand_axis_for_edge(cur.y0 * sy, cur.y1 * sy, 0, prev_h, edge_mode);
        // When `cur.x1 * sx > prev_w` under Reflect mode, the final 2x block folds back into
        // `prev_w - 2`; include up to 1 reflected border texel to stay exact.
        let px0 = if edge_mode == EDGE_REFLECT && cur.x1 * sx > prev_w {
            px0.min((2 * prev_w - 1 - cur.x1 * sx).max(0))
        } else {
            px0
        };
        let py0 = if edge_mode == EDGE_REFLECT && cur.y1 * sy > prev_h {
            py0.min((2 * prev_h - 1 - cur.y1 * sy).max(0))
        } else {
            py0
        };
        cur = non_empty_intersect(IRect::new(px0, py0, px1, py1), prev_valid);
    }

    let stages = steps
        .into_iter()
        .zip(stage_rects)
        .map(|((sx, sy, prev_w, prev_h), dst_rect)| PyramidStage {
            sx,
            sy,
            prev_limit: (prev_w, prev_h),
            dst_rect,
        })
        .collect();

    PyramidPlan {
        fx,
        fy,
        rx,
        ry,
        wx,
        wy,
        coarse_limit: (coarse_w, coarse_h),
        stages,
        read_full_rel: cur,
        after_h_rect,
        out_level_rect,
    }
}

fn blur_margin_axis(r_box: f64) -> i32 {
    if r_box <= 1e-6 {
        return 0;
    }
    let f = choose_factor(r_box);
    let (r, _) = tent_weights(r_box, f);
    if f <= 1 { r } else { (r + 3) * f }
}

fn write_conv_uniform(
    dst: IRect,
    src: IRect,
    radius: i32,
    edge_mode: i64,
    coarse_limit: (i32, i32),
    weights: &[f32; 48],
) -> UniformWriter {
    let mut w = UniformWriter::with_size(UNIFORM as usize);
    w.i32s(0, &rect4(dst))
        .i32s(16, &rect4(src))
        .i32s(
            48,
            &[radius, edge_mode as i32, coarse_limit.0, coarse_limit.1],
        )
        .f32s(128, weights);
    w
}

fn render_film_glow(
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
    let th = (look.threshold / 100.0).clamp(0.0, 1.0) as f32;
    let mix_orig = (look.mix_original / 100.0).clamp(0.0, 1.0) as f32;
    let d_scale = look.d_scale();
    let gain_rgb = look.gain_rgb();

    // Unblurred debug views or zero-radius glow run in a single compose pass.
    let ref_h = f64::from(layer_box.height().max(1));
    let (r_box_x, r_box_y) = look.box_radii(ref_h);
    let direct_single_pass = look.view == VIEW_THRESHOLD
        || look.view == VIEW_THRESHOLD_BOOST_DESAT
        || (r_box_x <= 1e-6 && r_box_y <= 1e-6);

    if direct_single_pass {
        let out = target.allocate(out_rect, 1.0)?;
        let mut w = UniformWriter::with_size(UNIFORM as usize);
        w.i32s(0, &rect4(out_rect))
            .i32s(16, &rect4(input.rect))
            .u32(32, input.origin[0])
            .u32(36, input.origin[1])
            .u32(40, alpha_mode(input.alpha))
            .u32(44, look.store as u32)
            .i32s(48, &[layer_box.x0, layer_box.y0, 1, 1])
            .i32s(64, &rect4(IRect::from_size(1, 1)))
            .i32s(80, &[0, 0, look.view as i32, look.blend_mode as i32])
            .f32s(96, &[th, mix_orig, d_scale, 0.0])
            .f32s(112, &gain_rgb);
        let off = gpu::push_uniform(&rt, &w);
        let k = passes.compose()?;
        let grp = rt.bind_group(
            &k,
            &[
                Resource::Uniform,
                Resource::View(&input.view),
                Resource::View(&input.view),
                Resource::View(&out.view),
            ],
        );
        gpu::dispatch(target.compute_pass(), &k, &grp, &[off], out_rect.size());
        return Ok(out);
    }

    // Blurred Output / Glow path: extract Boost+Desat (fused with first 2x downsample when fx/fy > 1),
    // finish downsample pyramid, run separable H/V tent convolution, then compose at full resolution.
    let plan = plan_pyramid(layer_box, out_rect, r_box_x, r_box_y, look.edge_mode);
    let layer_w = layer_box.width().max(1) as i32;
    let layer_h = layer_box.height().max(1) as i32;

    let (sx, sy, first_rect, start_stage) = if let Some(stage) = plan.stages.first() {
        (stage.sx, stage.sy, stage.dst_rect, 1usize)
    } else {
        (1, 1, plan.read_full_rel, 0usize)
    };
    let mut cur_img = target.allocate(first_rect, 1.0)?;
    let mut cur_rect = first_rect;

    {
        let mut w_ext = UniformWriter::with_size(UNIFORM as usize);
        w_ext
            .i32s(0, &rect4(first_rect))
            .i32s(16, &rect4(input.rect))
            .u32(32, input.origin[0])
            .u32(36, input.origin[1])
            .u32(40, alpha_mode(input.alpha))
            .u32(44, Store::All as u32)
            .i32s(48, &[layer_box.x0, layer_box.y0, sx, sy])
            .i32s(64, &[layer_w, layer_h, look.edge_mode as i32, 0])
            .f32s(96, &[th, mix_orig, d_scale, 0.0])
            .f32s(112, &gain_rgb);
        let off = gpu::push_uniform(&rt, &w_ext);
        let k = passes.extract_glow_down()?;
        let grp = rt.bind_group(
            &k,
            &[
                Resource::Uniform,
                Resource::View(&input.view),
                Resource::View(&cur_img.view),
            ],
        );
        gpu::dispatch(target.compute_pass(), &k, &grp, &[off], first_rect.size());
    }

    if start_stage < plan.stages.len() {
        let down_k = passes.downsample()?;
        for stage in &plan.stages[start_stage..] {
            let next = target.allocate(stage.dst_rect, 1.0)?;
            let mut w = UniformWriter::with_size(UNIFORM as usize);
            w.i32s(0, &rect4(stage.dst_rect))
                .i32s(16, &rect4(cur_rect))
                .i32s(
                    48,
                    &[stage.sx, stage.sy, stage.prev_limit.0, stage.prev_limit.1],
                )
                .i32s(80, &[look.edge_mode as i32, 0, 0, 0]);
            let off = gpu::push_uniform(&rt, &w);
            let grp = rt.bind_group(
                &down_k,
                &[
                    Resource::Uniform,
                    Resource::View(&cur_img.view),
                    Resource::View(&next.view),
                ],
            );
            gpu::dispatch(
                target.compute_pass(),
                &down_k,
                &grp,
                &[off],
                stage.dst_rect.size(),
            );
            cur_img = next;
            cur_rect = stage.dst_rect;
        }
    }

    if plan.rx > 0 {
        let h_img = target.allocate(plan.after_h_rect, 1.0)?;
        let u = write_conv_uniform(
            plan.after_h_rect,
            cur_rect,
            plan.rx,
            look.edge_mode,
            plan.coarse_limit,
            &plan.wx,
        );
        let off = gpu::push_uniform(&rt, &u);
        let k = passes.conv_h()?;
        let grp = rt.bind_group(
            &k,
            &[
                Resource::Uniform,
                Resource::View(&cur_img.view),
                Resource::View(&h_img.view),
            ],
        );
        gpu::dispatch(
            target.compute_pass(),
            &k,
            &grp,
            &[off],
            plan.after_h_rect.size(),
        );
        cur_img = h_img;
        cur_rect = plan.after_h_rect;
    }

    if plan.ry > 0 {
        let v_img = target.allocate(plan.out_level_rect, 1.0)?;
        let u = write_conv_uniform(
            plan.out_level_rect,
            cur_rect,
            plan.ry,
            look.edge_mode,
            plan.coarse_limit,
            &plan.wy,
        );
        let off = gpu::push_uniform(&rt, &u);
        let k = passes.conv_v()?;
        let grp = rt.bind_group(
            &k,
            &[
                Resource::Uniform,
                Resource::View(&cur_img.view),
                Resource::View(&v_img.view),
            ],
        );
        let [w_px, h_px] = plan.out_level_rect.size();
        let pass = target.compute_pass();
        pass.set_pipeline(&k.pipeline);
        pass.set_bind_group(0, &grp, &[off]);
        pass.dispatch_workgroups(w_px.div_ceil(8), h_px.div_ceil(32), 1);
        cur_img = v_img;
        cur_rect = plan.out_level_rect;
    }

    let out = target.allocate(out_rect, 1.0)?;
    let mut w_cmp = UniformWriter::with_size(UNIFORM as usize);
    w_cmp
        .i32s(0, &rect4(out_rect))
        .i32s(16, &rect4(input.rect))
        .u32(32, input.origin[0])
        .u32(36, input.origin[1])
        .u32(40, alpha_mode(input.alpha))
        .u32(44, look.store as u32)
        .i32s(48, &[layer_box.x0, layer_box.y0, 1, 1])
        .i32s(64, &rect4(cur_rect))
        .i32s(
            80,
            &[plan.fx, plan.fy, look.view as i32, look.blend_mode as i32],
        )
        .f32s(96, &[th, mix_orig, d_scale, 0.0])
        .f32s(112, &gain_rgb);
    let off_cmp = gpu::push_uniform(&rt, &w_cmp);
    let k_cmp = passes.compose()?;
    let grp_cmp = rt.bind_group(
        &k_cmp,
        &[
            Resource::Uniform,
            Resource::View(&input.view),
            Resource::View(&cur_img.view),
            Resource::View(&out.view),
        ],
    );
    gpu::dispatch(
        target.compute_pass(),
        &k_cmp,
        &grp_cmp,
        &[off_cmp],
        out_rect.size(),
    );
    Ok(out)
}

impl TargetEffect for Glow {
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
            render_film_glow(target, &look, layer_box, input, roi)
        })
    }
}

impl Effect for Glow {
    fn def(&self) -> &EffectDef {
        &self.def
    }

    fn filters_transformed_vectors(&self, _instance: &RenderEffect) -> bool {
        true
    }

    fn keeps_opaque(&self, instance: &RenderEffect) -> bool {
        let Some(controls) = self.controls.as_ref() else {
            return true;
        };
        let lookup = |id| {
            instance
                .params
                .iter()
                .find(|(k, _)| *k == id)
                .map(|(_, v)| v)
        };
        controls.choice(Control::View, lookup) != Some(VIEW_GLOW)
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
        if look.is_identity() || !look.needs_blur() {
            return output_roi;
        }
        let layer_box = if !params.layer_bounds.is_empty() {
            params.layer_bounds
        } else {
            output_roi
        };
        let ref_h = f64::from(layer_box.height().max(1));
        let (r_box_x, r_box_y) = look.box_radii(ref_h);
        let mx = blur_margin_axis(r_box_x);
        let my = blur_margin_axis(r_box_y);
        let (x0, x1) = expand_axis_for_edge(
            output_roi.x0 - layer_box.x0,
            output_roi.x1 - layer_box.x0,
            mx,
            layer_box.width().max(1) as i32,
            look.edge_mode,
        );
        let (y0, y1) = expand_axis_for_edge(
            output_roi.y0 - layer_box.y0,
            output_roi.y1 - layer_box.y0,
            my,
            layer_box.height().max(1) as i32,
            look.edge_mode,
        );
        IRect::new(
            (output_roi.x0 - mx).min(layer_box.x0 + x0),
            (output_roi.y0 - my).min(layer_box.y0 + y0),
            (output_roi.x1 + mx).max(layer_box.x0 + x1),
            (output_roi.y1 + my).max(layer_box.y0 + y1),
        )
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

impl Effect for FilmGlow {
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

    fn filters_transformed_vectors(&self, instance: &RenderEffect) -> bool {
        self.0.filters_transformed_vectors(instance)
    }

    fn keeps_opaque(&self, instance: &RenderEffect) -> bool {
        self.0.keeps_opaque(instance)
    }

    fn premultiplies_input(&self, params: &EffectParams<'_>, input: &GpuImage) -> bool {
        self.0.premultiplies_input(params, input)
    }

    fn output_bounds(&self, params: &EffectParams<'_>, input: IRect) -> IRect {
        self.0.output_bounds(params, input)
    }

    fn input_roi(&self, params: &EffectParams<'_>, output_roi: IRect) -> IRect {
        self.0.input_roi(params, output_roi)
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

impl TargetEffect for FilmGlow {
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
    use std::path::Path;
    use std::time::Instant;

    use super::*;
    use crate::effects::film_glow::controls::{BLEND_ADD, EDGE_REPEAT, EDGE_TRANSPARENT};
    use crate::target::Standalone;

    fn upload_rgba32f(gpu: &bae_gpu::GpuContext, w: u32, h: u32, rgba: &[f32]) -> wgpu::Texture {
        let mut bytes = Vec::with_capacity(rgba.len() * 4);
        for &f in rgba {
            bytes.extend_from_slice(&f.to_le_bytes());
        }
        let tex = gpu.device().create_texture(&wgpu::TextureDescriptor {
            label: Some("film_glow_test_in32"),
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

    fn readback_rgba(
        gpu: &bae_gpu::GpuContext,
        img: &GpuImage,
        format: wgpu::TextureFormat,
    ) -> Vec<f32> {
        let [w, h] = img.texel_size();
        let bpp = match format {
            wgpu::TextureFormat::Rgba16Float => 8u32,
            wgpu::TextureFormat::Rgba32Float => 16u32,
            _ => unreachable!(),
        };
        let bytes_per_row = (w * bpp).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buf = gpu.device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("film_glow_test_readback"),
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
        let mut out = Vec::with_capacity((w as usize) * (h as usize) * 4);
        for y in 0..h as usize {
            let row_start = y * bytes_per_row as usize;
            match format {
                wgpu::TextureFormat::Rgba32Float => {
                    let row = &data[row_start..row_start + w as usize * 16];
                    for &chunk in row.as_chunks::<4>().0 {
                        out.push(f32::from_le_bytes(chunk));
                    }
                }
                wgpu::TextureFormat::Rgba16Float => {
                    let row = &data[row_start..row_start + w as usize * 8];
                    for &chunk in row.as_chunks::<2>().0 {
                        out.push(half::f16::from_le_bytes(chunk).to_f32());
                    }
                }
                _ => unreachable!(),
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

    #[allow(clippy::too_many_arguments)]
    fn run_gpu(
        gpu: &Arc<bae_gpu::GpuContext>,
        effect: &FilmGlow,
        rgba: &[f32],
        w: u32,
        h: u32,
        scale: f64,
        values: &[(u32, Value)],
        format: wgpu::TextureFormat,
        float_depth: bool,
        roi: IRect,
    ) -> Vec<f32> {
        let tex = upload_rgba32f(gpu, w, h, rgba);
        let full_layer = IRect::from_size(
            (f64::from(w) / scale).round() as u32,
            (f64::from(h) / scale).round() as u32,
        );
        let mut input = Standalone::image(tex, full_layer, ImageAlpha::Premultiplied);
        input.pixel_scale = 1.0 / scale;
        let instance = render_effect(values.to_vec());
        let mut params = EffectParams::new(&instance);
        params.layer_bounds = full_layer;
        params.scale = scale;
        params.float = float_depth;
        let mut target = Standalone::new(gpu.clone(), format);
        let out = target
            .render(effect, &params, &input, roi)
            .expect("encode film_glow");
        target.finish().expect("finish film_glow");
        readback_rgba(gpu, &out, format)
    }

    fn make_smooth_scene(w: u32, h: u32) -> Vec<f32> {
        let mut out = vec![0.0f32; (w as usize) * (h as usize) * 4];
        for y in 0..h {
            let ny = (y as f32 + 0.5) / h as f32;
            for x in 0..w {
                let nx = (x as f32 + 0.5) / w as f32;
                let dx = (nx - 0.32) / 0.16;
                let dy = (ny - 0.38) / 0.16;
                let spot = (-2.2 * (dx * dx + dy * dy)).exp();
                let dx2 = (nx - 0.72) / 0.10;
                let dy2 = (ny - 0.68) / 0.10;
                let spot2 = (-3.0 * (dx2 * dx2 + dy2 * dy2)).exp();
                let r = (0.15 + 0.45 * nx + 0.70 * spot + 0.50 * spot2).min(1.0);
                let g = (0.10 + 0.35 * ny + 0.62 * spot + 0.42 * spot2).min(1.0);
                let b = (0.08 + 0.25 * (1.0 - nx) + 0.48 * spot + 0.35 * spot2).min(1.0);
                let a = if nx > 0.90 {
                    ((1.0 - nx) / 0.10).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                let i = (y as usize * w as usize + x as usize) * 4;
                out[i] = r * a;
                out[i + 1] = g * a;
                out[i + 2] = b * a;
                out[i + 3] = a;
            }
        }
        out
    }

    #[test]
    fn stand_in_resolves_bikeriders_and_rejects_unsupported() {
        let def = controls::tests::bcc_film_glow();
        let effect = FilmGlow::of(&def).expect("stand-in");
        let path: bae_model::PrimPath = "/comp/layers/l1/effects/e1".parse().unwrap();

        let ok = RenderEffect {
            path: path.clone(),
            effect: "BCC_FILMGLOW".into(),
            enabled: true,
            params: vec![
                (1002, Value::Float(15.0)),
                (1003, Value::Color([0.9137, 0.6856, 0.5081, 1.0])),
                (1004, Value::Float(36.0)),
                (1008, Value::Float(27.0)),
                // Inactive PixelChooser / Beat Reactor points + stale FX-Editor IDs
                (121, Value::Vec2([1080.0, 1080.0])),
                (8064, Value::Vec2([10.8, 10.8])),
                (27, Value::Int(0)),
                (240, Value::Int(1)),
                (8076, Value::Int(0)),
            ],
        };
        let resolved = effect.resolve_alias_by_keys(&ok, &mut |_| Vec::new());
        assert_eq!(resolved.as_ref().map(|(_, r)| r.effect.as_str()), Some(ID));

        let bad = RenderEffect {
            path,
            effect: "BCC_FILMGLOW".into(),
            enabled: true,
            params: vec![(1031, Value::Bool(true))],
        };
        assert!(
            effect
                .resolve_alias_by_keys(&bad, &mut |_| Vec::new())
                .is_none()
        );
    }

    #[test]
    fn wgsl_compiles_for_half_and_float_formats() {
        let Ok(gpu) = bae_gpu::GpuContext::new_headless(Default::default()) else {
            return;
        };
        let rt = gpu::runtime(&gpu);
        prewarm(&rt, wgpu::TextureFormat::Rgba16Float).expect("prewarm 16f");
        prewarm(&rt, wgpu::TextureFormat::Rgba32Float).expect("prewarm 32f");
    }

    #[test]
    fn gpu_tiled_roi_matches_full_frame() {
        let Ok(gpu) = bae_gpu::GpuContext::new_headless(Default::default()) else {
            return;
        };
        let plugin = controls::tests::bcc_film_glow();
        let effect = FilmGlow::of(&plugin).expect("stand-in");
        let (w, h) = (256u32, 256u32);
        let scene = make_smooth_scene(w, h);
        let full_roi = IRect::from_size(w, h);

        for edge_mode in [EDGE_TRANSPARENT, EDGE_REPEAT, EDGE_REFLECT] {
            let vals = vec![
                (1002, Value::Float(35.0)),
                (1003, Value::Color([0.9137, 0.6856, 0.5081, 1.0])),
                (1004, Value::Float(40.0)),
                (1008, Value::Float(27.0)),
                (1012, Value::Int(edge_mode)),
            ];
            let full = run_gpu(
                &gpu,
                &effect,
                &scene,
                w,
                h,
                1.0,
                &vals,
                wgpu::TextureFormat::Rgba32Float,
                true,
                full_roi,
            );
            for tile in [
                IRect::new(0, 0, 96, 96),
                IRect::new(160, 0, 256, 96),
                IRect::new(64, 80, 192, 176),
                IRect::new(160, 160, 256, 256),
            ] {
                let got = run_gpu(
                    &gpu,
                    &effect,
                    &scene,
                    w,
                    h,
                    1.0,
                    &vals,
                    wgpu::TextureFormat::Rgba32Float,
                    true,
                    tile,
                );
                let tw = tile.width() as usize;
                let th = tile.height() as usize;
                let mut max_diff = 0.0f32;
                for y in 0..th {
                    for x in 0..tw {
                        let gx = (tile.x0 as usize) + x;
                        let gy = (tile.y0 as usize) + y;
                        for c in 0..4 {
                            let a = got[(y * tw + x) * 4 + c];
                            let b = full[(gy * w as usize + gx) * 4 + c];
                            max_diff = max_diff.max((a - b).abs());
                        }
                    }
                }
                assert!(
                    max_diff < 1e-4,
                    "edge_mode={edge_mode} tile={tile:?} max_diff={max_diff}"
                );
            }
        }
    }

    #[test]
    fn half_and_quarter_scale_consistency() {
        let Ok(gpu) = bae_gpu::GpuContext::new_headless(Default::default()) else {
            return;
        };
        let plugin = controls::tests::bcc_film_glow();
        let effect = FilmGlow::of(&plugin).expect("stand-in");
        let vals = vec![
            (1002, Value::Float(15.0)),
            (1003, Value::Color([0.9137, 0.6856, 0.5081, 1.0])),
            (1004, Value::Float(36.0)),
            (1008, Value::Float(27.0)),
            (1012, Value::Int(EDGE_REFLECT)),
            (1029, Value::Int(BLEND_SCREEN)),
        ];

        let full = run_gpu(
            &gpu,
            &effect,
            &make_smooth_scene(512, 512),
            512,
            512,
            1.0,
            &vals,
            wgpu::TextureFormat::Rgba32Float,
            true,
            IRect::from_size(512, 512),
        );

        for (scale, dim, factor) in [(0.5, 256u32, 2usize), (0.25, 128u32, 4usize)] {
            let scaled = run_gpu(
                &gpu,
                &effect,
                &make_smooth_scene(dim, dim),
                dim,
                dim,
                scale,
                &vals,
                wgpu::TextureFormat::Rgba32Float,
                true,
                IRect::from_size(512, 512),
            );
            let mut sum_err = 0.0f64;
            let mut count = 0usize;
            for y in 0..dim as usize {
                for x in 0..dim as usize {
                    let mut avg = [0.0f64; 4];
                    for dy in 0..factor {
                        for dx in 0..factor {
                            let fi = ((y * factor + dy) * 512 + (x * factor + dx)) * 4;
                            for c in 0..4 {
                                avg[c] += f64::from(full[fi + c]) / (factor * factor) as f64;
                            }
                        }
                    }
                    let si = (y * dim as usize + x) * 4;
                    for c in 0..4 {
                        sum_err += (f64::from(scaled[si + c]) - avg[c]).abs();
                        count += 1;
                    }
                }
            }
            let mean_255 = (sum_err / count as f64) * 255.0;
            assert!(
                mean_255 < 1.0,
                "scale={scale} mean diff vs downsampled full = {mean_255:.3}/255"
            );
        }
    }

    #[test]
    fn gpu_8bit_clamps_and_32bit_preserves_hdr() {
        let Ok(gpu) = bae_gpu::GpuContext::new_headless(Default::default()) else {
            return;
        };
        let plugin = controls::tests::bcc_film_glow();
        let effect = FilmGlow::of(&plugin).expect("stand-in");
        let (w, h) = (64u32, 64u32);
        let mut hdr = vec![0.0f32; (w * h * 4) as usize];
        for i in 0..(w * h) as usize {
            hdr[i * 4] = 1.8;
            hdr[i * 4 + 1] = 1.4;
            hdr[i * 4 + 2] = 1.1;
            hdr[i * 4 + 3] = 1.0;
        }
        let vals = vec![
            (1002, Value::Float(40.0)),
            (1004, Value::Float(10.0)),
            (1008, Value::Float(37.0)),
            (1029, Value::Int(BLEND_ADD)),
        ];
        let out8 = run_gpu(
            &gpu,
            &effect,
            &hdr,
            w,
            h,
            1.0,
            &vals,
            wgpu::TextureFormat::Rgba16Float,
            false,
            IRect::from_size(w, h),
        );
        let out32 = run_gpu(
            &gpu,
            &effect,
            &hdr,
            w,
            h,
            1.0,
            &vals,
            wgpu::TextureFormat::Rgba32Float,
            true,
            IRect::from_size(w, h),
        );
        let c = ((h / 2) * w + (w / 2)) as usize * 4;
        assert!(out8[c] <= 1.001 && out8[c + 1] <= 1.001 && out8[c + 2] <= 1.001);
        assert!(
            out32[c] > 4.0 && out32[c + 1] > 5.0 && out32[c + 2] > 5.0,
            "expected HDR boost in 32f, got {:?}",
            &out32[c..c + 4]
        );

        for id_vals in [
            vec![(1002, Value::Float(0.0))],
            vec![(1002, Value::Float(62.0)), (16, Value::Float(100.0))],
        ] {
            let out_id = run_gpu(
                &gpu,
                &effect,
                &hdr,
                w,
                h,
                1.0,
                &id_vals,
                wgpu::TextureFormat::Rgba32Float,
                true,
                IRect::from_size(w, h),
            );
            assert!((out_id[c] - 1.8).abs() < 1e-5);
        }
    }

    fn load_f32_bin(path: &Path) -> Vec<f32> {
        let bytes = std::fs::read(path).expect("read ref bin");
        assert_eq!(bytes.len() % 4, 0);
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&c| f32::from_le_bytes(c))
            .collect()
    }

    #[test]
    fn reference_pack_accuracy() {
        let Ok(ref_dir) = std::env::var("BAE_FILM_GLOW_REF_DIR") else {
            return;
        };
        let root = Path::new(&ref_dir);
        let manifest_str =
            std::fs::read_to_string(root.join("manifest.json")).expect("read manifest.json");
        let manifest: serde_json::Value =
            serde_json::from_str(&manifest_str).expect("parse manifest.json");

        let spots_raw = load_f32_bin(&root.join("inputs/spots.bin"));
        let photo_raw = load_f32_bin(&root.join("inputs/photo_like.bin"));
        let quant8 = |src: &[f32]| -> Vec<f32> {
            src.iter()
                .map(|&v| (v.clamp(0.0, 1.0) * 255.0).round() / 255.0)
                .collect()
        };
        let spots_8u = quant8(&spots_raw);
        let photo_8u = quant8(&photo_raw);

        let gpu = bae_gpu::GpuContext::new_headless(Default::default()).expect("gpu context");
        let plugin = controls::tests::bcc_film_glow();
        let effect = FilmGlow::of(&plugin).expect("stand-in");
        let dump_dir = std::env::var("BAE_FILM_GLOW_DUMP_DIR").ok();
        if let Some(d) = &dump_dir {
            std::fs::create_dir_all(d).expect("create dump dir");
        }

        let cases = manifest["cases"].as_array().expect("cases array");
        let mut worst_8u = 0.0f64;
        let mut worst_32f = 0.0f64;
        let mut sum_8u = 0.0f64;
        let mut n_8u = 0usize;
        let mut sum_32f = 0.0f64;
        let mut n_32f = 0usize;

        println!("\n=== Film Glow GPU Reference Accuracy (28 cases) ===");
        for case in cases {
            let id = case["id"].as_str().unwrap();
            let plate = case["plate"].as_str().unwrap();
            let depth_str = case["depth"].as_str().unwrap();
            let is_8u = depth_str == "8u";
            let w = case["width"].as_u64().unwrap() as u32;
            let h = case["height"].as_u64().unwrap() as u32;

            let mut values: Vec<(u32, Value)> = Vec::new();
            if let Some(ov) = case["params_override"].as_object() {
                for (k, v) in ov {
                    let pid: u32 = k.split(':').next().unwrap().parse().unwrap();
                    let val = if let Some(arr) = v.as_array() {
                        Value::Color([
                            arr[0].as_f64().unwrap(),
                            arr[1].as_f64().unwrap(),
                            arr[2].as_f64().unwrap(),
                            arr.get(3).and_then(|x| x.as_f64()).unwrap_or(1.0),
                        ])
                    } else if let Some(b) = v.as_bool() {
                        Value::Bool(b)
                    } else if let Some(i) = v.as_i64() {
                        if matches!(pid, 1001 | 1012 | 1026 | 1029) {
                            Value::Int(i)
                        } else {
                            Value::Float(i as f64)
                        }
                    } else {
                        Value::Float(v.as_f64().unwrap())
                    };
                    values.push((pid, val));
                }
            }

            let src = match (plate, is_8u) {
                ("spots", true) => &spots_8u,
                ("spots", false) => &spots_raw,
                (_, true) => &photo_8u,
                (_, false) => &photo_raw,
            };
            let (fmt, float_depth) = if is_8u {
                (wgpu::TextureFormat::Rgba16Float, false)
            } else {
                (wgpu::TextureFormat::Rgba32Float, true)
            };
            let got = run_gpu(
                &gpu,
                &effect,
                src,
                w,
                h,
                1.0,
                &values,
                fmt,
                float_depth,
                IRect::from_size(w, h),
            );
            if let Some(d) = &dump_dir {
                let mut bytes = Vec::with_capacity(got.len() * 4);
                for &f in &got {
                    bytes.extend_from_slice(&f.to_le_bytes());
                }
                std::fs::write(Path::new(d).join(format!("{id}.bin")), bytes).expect("dump bin");
            }

            let ref_px = load_f32_bin(&root.join(format!("cases/{id}.bin")));
            let mut sum_rgba = 0.0f64;
            let mut sum_rgb = 0.0f64;
            let mut sum_a = 0.0f64;
            let mut max_e = 0.0f64;
            let mut errs = Vec::with_capacity((w * h * 4) as usize);
            for i in 0..(w * h) as usize {
                for c in 0..4 {
                    let e = (f64::from(got[i * 4 + c]) - f64::from(ref_px[i * 4 + c])).abs();
                    sum_rgba += e;
                    if c < 3 {
                        sum_rgb += e;
                    } else {
                        sum_a += e;
                    }
                    if e > max_e {
                        max_e = e;
                    }
                    errs.push(e as f32);
                }
            }
            errs.sort_by(|a, b| a.total_cmp(b));
            let p99 = f64::from(errs[(errs.len() * 99) / 100]) * 255.0;
            let mean_rgba = (sum_rgba / (w as f64 * h as f64 * 4.0)) * 255.0;
            let mean_rgb = (sum_rgb / (w as f64 * h as f64 * 3.0)) * 255.0;
            let mean_a = (sum_a / (w as f64 * h as f64)) * 255.0;
            let max_255 = max_e * 255.0;

            if is_8u {
                worst_8u = worst_8u.max(mean_rgba);
                sum_8u += mean_rgba;
                n_8u += 1;
            } else {
                worst_32f = worst_32f.max(mean_rgba);
                sum_32f += mean_rgba;
                n_32f += 1;
            }
            println!(
                "  {id:<24} {depth_str:<3} meanRGBA={mean_rgba:5.3} meanRGB={mean_rgb:5.3} meanA={mean_a:5.3} p99={p99:5.2} max={max_255:6.2}"
            );
            assert!(
                mean_rgba <= 3.0,
                "case {id} exceeded 3/255 target: meanRGBA={mean_rgba:.3}"
            );
        }
        println!(
            "SUMMARY: 8u avg={:.3} worst={:.3}/255 ({n_8u} cases) | 32f avg={:.3} worst={:.3}/255 ({n_32f} cases)",
            sum_8u / n_8u as f64,
            worst_8u,
            sum_32f / n_32f as f64,
            worst_32f
        );
    }

    #[test]
    fn bench_4k_standalone() {
        if std::env::var("BAE_FILM_GLOW_BENCH").is_err() {
            return;
        }
        let gpu = bae_gpu::GpuContext::new_headless(Default::default()).expect("gpu context");
        let plugin = controls::tests::bcc_film_glow();
        let effect = FilmGlow::of(&plugin).expect("stand-in");
        let (w, h) = (3840u32, 2160u32);
        let scene = make_smooth_scene(w, h);
        let tex = upload_rgba32f(&gpu, w, h, &scene);
        let roi = IRect::from_size(w, h);
        let input = Standalone::image(tex, roi, ImageAlpha::Premultiplied);

        let configs: &[(&str, Vec<(u32, Value)>)] = &[
            (
                "Bikeriders R=36 I=15 Th=27",
                vec![
                    (1002, Value::Float(15.0)),
                    (1003, Value::Color([0.9137, 0.6856, 0.5081, 1.0])),
                    (1004, Value::Float(36.0)),
                    (1008, Value::Float(27.0)),
                ],
            ),
            (
                "Default R=30 I=62 Th=37",
                vec![
                    (1002, Value::Float(62.0)),
                    (1004, Value::Float(30.0)),
                    (1008, Value::Float(37.0)),
                ],
            ),
            (
                "Large R=100 I=62 Th=27",
                vec![
                    (1002, Value::Float(62.0)),
                    (1004, Value::Float(100.0)),
                    (1008, Value::Float(27.0)),
                ],
            ),
        ];

        println!("\n=== Film Glow Standalone 4K (3840x2160) GPU Timing ===");
        for (label, vals) in configs {
            for (fmt_name, fmt, float_depth) in [
                ("16f", wgpu::TextureFormat::Rgba16Float, false),
                ("32f", wgpu::TextureFormat::Rgba32Float, true),
            ] {
                let instance = render_effect(vals.clone());
                let mut params = EffectParams::new(&instance);
                params.layer_bounds = roi;
                params.float = float_depth;
                let mut st = Standalone::new(gpu.clone(), fmt);
                for _ in 0..3 {
                    let _ = st.render(&effect, &params, &input, roi).unwrap();
                    st.finish().unwrap();
                    let _ = gpu.device().poll(wgpu::PollType::wait_indefinitely());
                }
                let mut times = Vec::new();
                for _ in 0..10 {
                    let t0 = Instant::now();
                    let _ = st.render(&effect, &params, &input, roi).unwrap();
                    st.finish().unwrap();
                    let _ = gpu.device().poll(wgpu::PollType::wait_indefinitely());
                    times.push(t0.elapsed().as_secs_f64() * 1000.0);
                }
                times.sort_by(|a, b| a.total_cmp(b));
                let med = times[times.len() / 2];
                let min = times[0];
                println!("  {label:<28} {fmt_name}: med={med:5.2} ms  min={min:5.2} ms");
            }
        }
    }
}
