//! Dark-matte extraction, pyramid 2-pass exponential blur, and composite BAE draws for
//! BCC+ Glow Darks (`BCC_GLOWDARKS`) where it is installed: an independent clean-room
//! GPU implementation calibrated against the plug-in's public controls
//! (`docs/effects/glow-darks.md` has the measurements).
//!
//! Modes handled by the plug-in alone (PixelChooser / Mocha masks, Compare Mode,
//! non-zero Color Correct adjustments, non-premultiplied processing, unsupported View
//! choices, non-default Mocha data, or unknown non-default parameters) are checked in
//! [`controls`]: an effect that uses any of them falls back to the plug-in from its
//! first frame to its last.

use std::f64::consts::PI;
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

use controls::{Control, Controls, VIEW_MATTE, VIEW_OUTPUT};

/// Built-in effect identifier for BAE's GPU Glow Darks stand-in.
pub const ID: &str = "bae.effects/glow-darks";

const WGSL: bae_gpu::Wgsl = crate::wgsl!("glow_darks.wgsl");
const UNIFORM: u32 = 304;
const REF_HEIGHT: f64 = 1080.0;
const MAX_DIRECT_TAU: f64 = 5.2;
const MAX_TAPS: i32 = 44;

/// BCC+ Glow Darks as BAE draws it: in the registry ([`ID`]) for no plug-in,
/// and for an installed one ([`Effect::stand_in`]) with its controls.
#[derive(Debug)]
pub struct GlowDarks(Arc<DarkGlow>);

#[derive(Debug)]
struct DarkGlow {
    def: EffectDef,
    controls: Option<Controls>,
}

impl Default for GlowDarks {
    fn default() -> Self {
        Self::with(None)
    }
}

impl GlowDarks {
    fn with(controls: Option<Controls>) -> Self {
        let def = EffectDef {
            match_name: ID.to_owned(),
            name: "Glow Darks".to_owned(),
            category: String::new(),
            plugin: None,
            params: Vec::new(),
            thread_safe: true,
            gpu: true,
        };
        Self(Arc::new(DarkGlow { def, controls }))
    }

    /// Stand-in for an installed BCC+ Glow Darks effect definition.
    pub fn of(plugin: &EffectDef) -> Option<Self> {
        Some(Self::with(Some(Controls::of(plugin)?)))
    }
}

#[derive(Clone, Copy, Debug)]
struct Look {
    view_matte: bool,
    amount: f64,
    blur_x: f64,
    blur_y: f64,
    matte_position: f64,
    matte_range: f64,
    matte_blur: f64,
    mix_original: f64,
    store: Store,
}

impl Look {
    fn is_identity(&self) -> bool {
        if self.mix_original >= 100.0 {
            return true;
        }
        !self.view_matte && self.amount <= 0.0
    }

    fn tau_from_blur(blur: f64, ref_h: f64) -> f64 {
        if blur <= 0.0 {
            return 0.0;
        }
        blur * (ref_h / REF_HEIGHT) / (2.0 * PI).sqrt()
    }

    fn matte_params(&self) -> (f32, f32) {
        let pos = (self.matte_position / 100.0) as f32;
        let width = (self.matte_range / 100.0) * (4.0 / 3.0);
        let inv_width = if width > 1e-6 {
            (1.0 / width) as f32
        } else {
            0.0
        };
        (pos, inv_width)
    }
}

impl DarkGlow {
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
        let flag = |c, default: bool| match value(c) {
            Some(Value::Bool(b)) => *b,
            Some(Value::Int(v)) => *v != 0,
            Some(Value::Float(v)) => v.abs() > 1e-6,
            _ => default,
        };

        let gang = flag(C::BlurGang, true);
        let blur_x = number(C::BlurX, 100.0).max(0.0);
        let blur_y = if gang {
            blur_x
        } else {
            number(C::BlurY, 100.0).max(0.0)
        };

        Look {
            view_matte: choice(C::View, VIEW_OUTPUT) == VIEW_MATTE,
            amount: number(C::Amount, 100.0).clamp(0.0, 100.0),
            blur_x,
            blur_y,
            matte_position: number(C::MattePosition, 0.0).clamp(0.0, 100.0),
            matte_range: number(C::MatteRange, 40.0).clamp(0.0, 100.0),
            matte_blur: number(C::MatteBlur, 0.0).max(0.0),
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
                label: "bae.effects.glow_darks",
                wgsl: [crate::common::STORED, WGSL]
                    .concat()
                    .replace("WORKING_FORMAT", format),
                entry,
                bindings,
                workgroup,
            })
        })
    }

    fn extract_matte_down(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel(
            "extract_matte_down",
            [8, 8, 1],
            vec![
                (0, Binding::Uniform(UNIFORM)),
                (1, Binding::Texture),
                (3, Binding::Storage(self.format)),
            ],
        )
    }

    fn extract_dark_down(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel(
            "extract_dark_down",
            [8, 8, 1],
            vec![
                (0, Binding::Uniform(UNIFORM)),
                (1, Binding::Texture),
                (2, Binding::Texture),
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

/// Compiles the Glow Darks compute pipelines ahead of their first use.
#[allow(dead_code)] // Wired into project_warmup during integration.
pub(crate) fn prewarm(rt: &Runtime, format: wgpu::TextureFormat) -> Result<(), RenderError> {
    let passes = Passes { rt, format };
    passes.extract_matte_down()?;
    passes.extract_dark_down()?;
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

fn choose_factor(tau: f64) -> i32 {
    let mut f = 1i32;
    while tau / f64::from(f) > MAX_DIRECT_TAU && f < 4096 {
        f *= 2;
    }
    f
}

/// Exact discrete 2-pass causal+anticausal 1st-order exponential impulse response:
/// `h2[k] ~ ((1 + a^2)/(1 - a^2) + |k|) * a^|k|`, normalized over `k = -r..=r`.
fn exp2_weights(tau: f64) -> (i32, [f32; 48]) {
    let mut out = [0.0f32; 48];
    if tau <= 1e-6 {
        out[0] = 1.0;
        return (0, out);
    }
    let a = (-1.0 / tau).exp();
    let c0 = (1.0 + a * a) / (1.0 - a * a);
    let r = ((10.0 * tau).ceil() as i32).clamp(1, MAX_TAPS);
    let mut raw = [0.0f64; 48];
    let mut sum = 0.0;
    let mut ak = 1.0;
    for (k, slot) in raw.iter_mut().enumerate().take(r as usize + 1) {
        let v = (c0 + k as f64) * ak;
        *slot = v;
        sum += if k == 0 { v } else { 2.0 * v };
        ak *= a;
    }
    for (dst, &src) in out.iter_mut().zip(&raw).take(r as usize + 1) {
        *dst = (src / sum) as f32;
    }
    (r, out)
}

#[derive(Clone, Debug)]
struct PyramidPlan {
    fx: i32,
    fy: i32,
    rx: i32,
    ry: i32,
    wx: [f32; 48],
    wy: [f32; 48],
    /// Downsample stages from full res to coarsest level: `(step_x, step_y, rect)`.
    /// Always non-empty when `fx > 1 || fy > 1`; empty if `fx == 1 && fy == 1` (in which
    /// case `stage0_rect` is used directly).
    stages: Vec<(i32, i32, IRect)>,
    /// Full-res relative rect required at input of stage 0 (when `stages` is empty) or
    /// read by stage 1 (in layer-relative pixels, clamped to `[0, layer_w) x [0, layer_h)`).
    read_full_rel: IRect,
    /// Coarsest level rect needed after horizontal conv.
    after_h_rect: IRect,
    /// Coarsest level rect needed after vertical conv (sampled by upsample/compose).
    out_level_rect: IRect,
}

fn valid_grid(layer_w: i32, layer_h: i32, cx: i32, cy: i32) -> IRect {
    let fw = (layer_w.max(1) as u32).div_ceil(cx as u32) as i32;
    let fh = (layer_h.max(1) as u32).div_ceil(cy as u32) as i32;
    let x0 = if cx > 1 { -1 } else { 0 };
    let y0 = if cy > 1 { -1 } else { 0 };
    let x1 = if cx > 1 { fw + 1 } else { fw };
    let y1 = if cy > 1 { fh + 1 } else { fh };
    IRect::new(x0, y0, x1, y1)
}

fn non_empty_intersect(a: IRect, b: IRect) -> IRect {
    let x0 = a.x0.clamp(b.x0, b.x1 - 1);
    let y0 = a.y0.clamp(b.y0, b.y1 - 1);
    let x1 = a.x1.clamp(x0 + 1, b.x1);
    let y1 = a.y1.clamp(y0 + 1, b.y1);
    IRect::new(x0, y0, x1, y1)
}

fn plan_pyramid(layer_box: IRect, dst_full_rect: IRect, tau_x: f64, tau_y: f64) -> PyramidPlan {
    let layer_w = layer_box.width().max(1) as i32;
    let layer_h = layer_box.height().max(1) as i32;
    let fx = if tau_x > 1e-6 {
        choose_factor(tau_x)
    } else {
        1
    };
    let fy = if tau_y > 1e-6 {
        choose_factor(tau_y)
    } else {
        1
    };
    let (rx, wx) = exp2_weights(tau_x / f64::from(fx));
    let (ry, wy) = exp2_weights(tau_y / f64::from(fy));

    let rel_dst = IRect::new(
        dst_full_rect.x0 - layer_box.x0,
        dst_full_rect.y0 - layer_box.y0,
        dst_full_rect.x1 - layer_box.x0,
        dst_full_rect.y1 - layer_box.y0,
    );

    let coarse_valid = valid_grid(layer_w, layer_h, fx, fy);
    let coarse_span = |lo: i32, hi: i32, f: i32| -> (i32, i32) {
        if f <= 1 {
            (lo, hi)
        } else {
            let c0 = ((f64::from(lo) + 0.5) / f64::from(f) - 0.5).floor() as i32;
            let c1 = ((f64::from(hi - 1) + 0.5) / f64::from(f) - 0.5).floor() as i32 + 2;
            (c0, c1)
        }
    };
    let (ox0, ox1) = coarse_span(rel_dst.x0, rel_dst.x1, fx);
    let (oy0, oy1) = coarse_span(rel_dst.y0, rel_dst.y1, fy);
    let out_level_rect = non_empty_intersect(IRect::new(ox0, oy0, ox1, oy1), coarse_valid);

    let after_h_rect = non_empty_intersect(
        IRect::new(
            out_level_rect.x0,
            out_level_rect.y0 - ry,
            out_level_rect.x1,
            out_level_rect.y1 + ry,
        ),
        coarse_valid,
    );
    let need_coarse = non_empty_intersect(
        IRect::new(
            after_h_rect.x0 - rx,
            after_h_rect.y0,
            after_h_rect.x1 + rx,
            after_h_rect.y1,
        ),
        coarse_valid,
    );

    // Build stage steps forward (from 1 to fx, fy), then compute rects backward.
    let mut steps = Vec::new();
    let (mut cx, mut cy) = (1i32, 1i32);
    while cx < fx || cy < fy {
        let sx = if cx < fx { 2 } else { 1 };
        let sy = if cy < fy { 2 } else { 1 };
        cx *= sx;
        cy *= sy;
        steps.push((sx, sy, cx, cy));
    }

    let mut stage_rects = vec![IRect::EMPTY; steps.len()];
    let mut cur = need_coarse;
    for i in (0..steps.len()).rev() {
        stage_rects[i] = cur;
        let (sx, sy, c_x, c_y) = steps[i];
        let prev_valid = valid_grid(layer_w, layer_h, c_x / sx, c_y / sy);
        cur = non_empty_intersect(
            IRect::new(cur.x0 * sx, cur.y0 * sy, cur.x1 * sx, cur.y1 * sy),
            prev_valid,
        );
    }

    let stages = steps
        .into_iter()
        .zip(stage_rects)
        .map(|((sx, sy, _, _), r)| (sx, sy, r))
        .collect();

    PyramidPlan {
        fx,
        fy,
        rx,
        ry,
        wx,
        wy,
        stages,
        read_full_rel: cur,
        after_h_rect,
        out_level_rect,
    }
}

fn blur_margin_axis(tau: f64) -> i32 {
    if tau <= 1e-6 {
        return 0;
    }
    let f = choose_factor(tau);
    let r = ((10.0 * (tau / f64::from(f))).ceil() as i32).clamp(1, MAX_TAPS);
    if f <= 1 { r } else { (r + 3) * f }
}

struct BlurredLevel {
    image: GpuImage,
    rect: IRect,
    fx: i32,
    fy: i32,
}

fn write_conv_uniform(dst: IRect, src: IRect, radius: i32, weights: &[f32; 48]) -> UniformWriter {
    let mut w = UniformWriter::with_size(UNIFORM as usize);
    w.i32s(0, &rect4(dst))
        .i32s(16, &rect4(src))
        .i32s(48, &[radius, 0, 0, 0])
        .f32s(112, weights);
    w
}

/// Runs the downsample tail and separable H/V 2-pass exponential FIR convolution on a
/// pre-extracted first-stage image covering `first_rect`.
fn finish_pyramid_blur(
    target: &mut dyn EffectTarget,
    passes: &Passes<'_>,
    plan: &PyramidPlan,
    first_img: GpuImage,
    first_rect: IRect,
    start_stage: usize,
) -> Result<BlurredLevel, RenderError> {
    let rt = passes.rt;
    let mut cur_img = first_img;
    let mut cur_rect = first_rect;

    if start_stage < plan.stages.len() {
        let down_k = passes.downsample()?;
        for &(sx, sy, dst_rect) in &plan.stages[start_stage..] {
            let next = target.allocate(dst_rect, 1.0)?;
            let mut w = UniformWriter::with_size(UNIFORM as usize);
            w.i32s(0, &rect4(dst_rect))
                .i32s(16, &rect4(cur_rect))
                .i32s(48, &[sx, sy, 0, 0]);
            let off = gpu::push_uniform(rt, &w);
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
                dst_rect.size(),
            );
            cur_img = next;
            cur_rect = dst_rect;
        }
    }

    if plan.rx > 0 {
        let h_img = target.allocate(plan.after_h_rect, 1.0)?;
        let u = write_conv_uniform(plan.after_h_rect, cur_rect, plan.rx, &plan.wx);
        let off = gpu::push_uniform(rt, &u);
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
        let u = write_conv_uniform(plan.out_level_rect, cur_rect, plan.ry, &plan.wy);
        let off = gpu::push_uniform(rt, &u);
        let k = passes.conv_v()?;
        let grp = rt.bind_group(
            &k,
            &[
                Resource::Uniform,
                Resource::View(&cur_img.view),
                Resource::View(&v_img.view),
            ],
        );
        // conv_v computes 8 columns x 32 rows per workgroup (workgroup_size = 8 x 16 x 1).
        let [w_px, h_px] = plan.out_level_rect.size();
        let pass = target.compute_pass();
        pass.set_pipeline(&k.pipeline);
        pass.set_bind_group(0, &grp, &[off]);
        pass.dispatch_workgroups(w_px.div_ceil(8), h_px.div_ceil(32), 1);
        cur_img = v_img;
        cur_rect = plan.out_level_rect;
    }

    Ok(BlurredLevel {
        image: cur_img,
        rect: cur_rect,
        fx: plan.fx,
        fy: plan.fy,
    })
}

fn encode_blurred_matte(
    target: &mut dyn EffectTarget,
    passes: &Passes<'_>,
    look: &Look,
    layer_box: IRect,
    input: &GpuImage,
    need_full_rect: IRect,
    tau_m: f64,
) -> Result<BlurredLevel, RenderError> {
    let rt = passes.rt;
    let plan = plan_pyramid(layer_box, need_full_rect, tau_m, tau_m);
    let (sx, sy, first_rect, start_stage) = if let Some(&(sx, sy, r)) = plan.stages.first() {
        (sx, sy, r, 1)
    } else {
        (1, 1, plan.read_full_rel, 0)
    };
    let first_img = target.allocate(first_rect, 1.0)?;
    let (pos, inv_w) = look.matte_params();
    let mut w = UniformWriter::with_size(UNIFORM as usize);
    w.i32s(0, &rect4(first_rect))
        .i32s(16, &rect4(input.rect))
        .u32(32, input.origin[0])
        .u32(36, input.origin[1])
        .u32(40, alpha_mode(input.alpha))
        .u32(44, Store::All as u32)
        .i32s(48, &[layer_box.x0, layer_box.y0, sx, sy])
        .f32s(96, &[pos, inv_w, 0.0, 0.0]);
    let off = gpu::push_uniform(rt, &w);
    let k = passes.extract_matte_down()?;
    let grp = rt.bind_group(
        &k,
        &[
            Resource::Uniform,
            Resource::View(&input.view),
            Resource::View(&first_img.view),
        ],
    );
    gpu::dispatch(target.compute_pass(), &k, &grp, &[off], first_rect.size());
    finish_pyramid_blur(target, passes, &plan, first_img, first_rect, start_stage)
}

fn render_glow_darks(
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
    let ref_h = f64::from(layer_box.height().max(1));
    let tau_m = Look::tau_from_blur(look.matte_blur, ref_h);
    let (pos, inv_w) = look.matte_params();
    let amt = (look.amount / 100.0) as f32;
    let mix_orig = (look.mix_original / 100.0) as f32;

    if look.view_matte {
        let blurred_matte = if tau_m > 1e-6 {
            Some(encode_blurred_matte(
                target, &passes, look, layer_box, input, out_rect, tau_m,
            )?)
        } else {
            None
        };
        let out = target.allocate(out_rect, 1.0)?;
        let (aux_view, aux_rect, aux_fx, aux_fy, mode) = match &blurred_matte {
            Some(bm) => (&bm.image.view, bm.rect, bm.fx, bm.fy, 2i32),
            None => (&input.view, IRect::from_size(1, 1), 1, 1, 1i32),
        };
        let mut w = UniformWriter::with_size(UNIFORM as usize);
        w.i32s(0, &rect4(out_rect))
            .i32s(16, &rect4(input.rect))
            .u32(32, input.origin[0])
            .u32(36, input.origin[1])
            .u32(40, alpha_mode(input.alpha))
            .u32(44, look.store as u32)
            .i32s(48, &[layer_box.x0, layer_box.y0, 1, 1])
            .i32s(64, &rect4(aux_rect))
            .i32s(80, &[aux_fx, aux_fy, mode, 0])
            .f32s(96, &[pos, inv_w, amt, mix_orig]);
        let off = gpu::push_uniform(&rt, &w);
        let k = passes.compose()?;
        let grp = rt.bind_group(
            &k,
            &[
                Resource::Uniform,
                Resource::View(&input.view),
                Resource::View(aux_view),
                Resource::View(&out.view),
            ],
        );
        gpu::dispatch(target.compute_pass(), &k, &grp, &[off], out_rect.size());
        return Ok(out);
    }

    // View = Output: plan glow blur pyramid first so we know exact full-res rect needed
    // for optional Matte Blur.
    let tau_x = Look::tau_from_blur(look.blur_x, ref_h);
    let tau_y = Look::tau_from_blur(look.blur_y, ref_h);
    let glow_plan = plan_pyramid(layer_box, out_rect, tau_x, tau_y);

    let blurred_matte = if tau_m > 1e-6 {
        let need_matte_full = IRect::new(
            layer_box.x0 + glow_plan.read_full_rel.x0,
            layer_box.y0 + glow_plan.read_full_rel.y0,
            layer_box.x0 + glow_plan.read_full_rel.x1,
            layer_box.y0 + glow_plan.read_full_rel.y1,
        );
        Some(encode_blurred_matte(
            target,
            &passes,
            look,
            layer_box,
            input,
            need_matte_full,
            tau_m,
        )?)
    } else {
        None
    };

    let (sx, sy, first_rect, start_stage) = if let Some(&(sx, sy, r)) = glow_plan.stages.first() {
        (sx, sy, r, 1)
    } else {
        (1, 1, glow_plan.read_full_rel, 0)
    };
    let first_dark = target.allocate(first_rect, 1.0)?;
    let (m_view, m_rect, m_fx, m_fy, m_mode) = match &blurred_matte {
        Some(bm) => (&bm.image.view, bm.rect, bm.fx, bm.fy, 1i32),
        None => (&input.view, IRect::from_size(1, 1), 1, 1, 0i32),
    };
    let mut w_ext = UniformWriter::with_size(UNIFORM as usize);
    w_ext
        .i32s(0, &rect4(first_rect))
        .i32s(16, &rect4(input.rect))
        .u32(32, input.origin[0])
        .u32(36, input.origin[1])
        .u32(40, alpha_mode(input.alpha))
        .u32(44, Store::All as u32)
        .i32s(48, &[layer_box.x0, layer_box.y0, sx, sy])
        .i32s(64, &rect4(m_rect))
        .i32s(80, &[m_fx, m_fy, m_mode, 0])
        .f32s(96, &[pos, inv_w, amt, mix_orig]);
    let off_ext = gpu::push_uniform(&rt, &w_ext);
    let k_ext = passes.extract_dark_down()?;
    let grp_ext = rt.bind_group(
        &k_ext,
        &[
            Resource::Uniform,
            Resource::View(&input.view),
            Resource::View(m_view),
            Resource::View(&first_dark.view),
        ],
    );
    gpu::dispatch(
        target.compute_pass(),
        &k_ext,
        &grp_ext,
        &[off_ext],
        first_rect.size(),
    );

    let blurred_dark = finish_pyramid_blur(
        target,
        &passes,
        &glow_plan,
        first_dark,
        first_rect,
        start_stage,
    )?;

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
        .i32s(64, &rect4(blurred_dark.rect))
        .i32s(80, &[blurred_dark.fx, blurred_dark.fy, 0, 0])
        .f32s(96, &[pos, inv_w, amt, mix_orig]);
    let off_cmp = gpu::push_uniform(&rt, &w_cmp);
    let k_cmp = passes.compose()?;
    let grp_cmp = rt.bind_group(
        &k_cmp,
        &[
            Resource::Uniform,
            Resource::View(&input.view),
            Resource::View(&blurred_dark.image.view),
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

impl TargetEffect for DarkGlow {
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
            render_glow_darks(target, &look, layer_box, input, roi)
        })
    }
}

impl Effect for DarkGlow {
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
        let m_matte = blur_margin_axis(Look::tau_from_blur(look.matte_blur, ref_h));
        let (mx, my) = if look.view_matte {
            (m_matte, m_matte)
        } else {
            let gx = blur_margin_axis(Look::tau_from_blur(look.blur_x, ref_h));
            let gy = blur_margin_axis(Look::tau_from_blur(look.blur_y, ref_h));
            (gx + m_matte, gy + m_matte)
        };
        IRect::new(
            output_roi.x0 - mx,
            output_roi.y0 - my,
            output_roi.x1 + mx,
            output_roi.y1 + my,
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

impl Effect for GlowDarks {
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

impl TargetEffect for GlowDarks {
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
    use crate::target::Standalone;

    fn upload_rgba32f(gpu: &bae_gpu::GpuContext, w: u32, h: u32, rgba: &[f32]) -> wgpu::Texture {
        let mut bytes = Vec::with_capacity(rgba.len() * 4);
        for &f in rgba {
            bytes.extend_from_slice(&f.to_le_bytes());
        }
        let tex = gpu.device().create_texture(&wgpu::TextureDescriptor {
            label: Some("glow_darks_test_in32"),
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
            label: Some("glow_darks_test_in16"),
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
            label: Some("glow_darks_test_readback32"),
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
            label: Some("glow_darks_test_readback16"),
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

    #[test]
    fn stand_in_resolves_supported_and_rejects_unsupported() {
        let def = controls::tests::glow_darks_plugin();
        let effect = GlowDarks::of(&def).expect("stand-in");
        let path: bae_model::PrimPath = "/comp/layers/l1/effects/e1".parse().unwrap();

        let ok = RenderEffect {
            path: path.clone(),
            effect: "BCC_GLOWDARKS".into(),
            enabled: true,
            params: vec![
                (1001, Value::Float(30.0)),
                (121, Value::Vec2([1080.0, 1080.0])),
                (132, Value::Vec2([1080.0, 1080.0])),
                // Stale .aep FX-Editor IDs outside plugin.params must be ignored:
                (27, Value::Int(0)),
                (240, Value::Int(1)),
                (369, Value::Int(0)),
            ],
        };
        let resolved = effect.resolve_alias_by_keys(&ok, &mut |_| Vec::new());
        assert_eq!(resolved.as_ref().map(|(_, r)| r.effect.as_str()), Some(ID));

        let color_correct = RenderEffect {
            path: path.clone(),
            effect: "BCC_GLOWDARKS".into(),
            enabled: true,
            params: vec![(1008, Value::Float(25.0))],
        };
        assert!(
            effect
                .resolve_alias_by_keys(&color_correct, &mut |_| Vec::new())
                .is_none()
        );

        let pixel_chooser_on = RenderEffect {
            path: path.clone(),
            effect: "BCC_GLOWDARKS".into(),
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
            effect: "BCC_GLOWDARKS".into(),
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
    fn gpu_tiled_roi_matches_full_frame_including_matte_blur() {
        let Ok(gpu) = bae_gpu::GpuContext::new_headless(Default::default()) else {
            return;
        };
        let def = controls::tests::glow_darks_plugin();
        let effect = GlowDarks::of(&def).expect("stand-in");

        let (w, h) = (192u32, 192u32);
        let mut rgba = vec![0.0f32; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                let dark_box = (48..96).contains(&x) && (64..112).contains(&y);
                let v = if dark_box { 0.05 } else { 0.78 };
                let a = if x > 160 {
                    (191 - x) as f32 / 31.0
                } else {
                    1.0
                };
                rgba[i] = v * a;
                rgba[i + 1] = (v * 0.9) * a;
                rgba[i + 2] = (v * 0.8) * a;
                rgba[i + 3] = a;
            }
        }
        let tex = upload_rgba32f(&gpu, w, h, &rgba);
        let full_rect = IRect::from_size(w, h);
        let input = Standalone::image(tex, full_rect, ImageAlpha::Premultiplied);

        // Exercise both pyramid downsampling (Blur X = 120) and Matte Blur = 30.
        let instance = render_effect(vec![
            (1001, Value::Float(100.0)),
            (1002, Value::Float(120.0)),
            (1003, Value::Float(40.0)),
            (1004, Value::Bool(false)),
            (1021, Value::Float(30.0)),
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

        let tile = IRect::new(37, 29, 131, 143);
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
            }
        }
        assert!(
            max_diff < 1e-5,
            "tiled ROI diverged from full-frame render: max_diff={max_diff}"
        );
    }

    #[test]
    fn half_and_quarter_scale_keep_matching_spatial_filter() {
        let Ok(gpu) = bae_gpu::GpuContext::new_headless(Default::default()) else {
            return;
        };
        let def = controls::tests::glow_darks_plugin();
        let effect = GlowDarks::of(&def).expect("stand-in");
        let instance = render_effect(vec![
            (1001, Value::Float(100.0)),
            (1002, Value::Float(100.0)),
            (1004, Value::Bool(true)),
        ]);

        let layer_rect = IRect::from_size(256, 256);
        let mut p_full = EffectParams::new(&instance);
        p_full.layer_bounds = layer_rect;
        p_full.scale = 1.0;

        let mut p_half = EffectParams::new(&instance);
        p_half.layer_bounds = layer_rect;
        p_half.scale = 0.5;

        let mut p_quarter = EffectParams::new(&instance);
        p_quarter.layer_bounds = layer_rect;
        p_quarter.scale = 0.25;

        let roi_full = effect.0.input_roi(&p_full, IRect::new(100, 100, 200, 200));
        let roi_half = effect.0.input_roi(&p_half, IRect::new(50, 50, 100, 100));
        let roi_quarter = effect.0.input_roi(&p_quarter, IRect::new(25, 25, 50, 50));
        let m_full = 100 - roi_full.x0;
        let m_half = 50 - roi_half.x0;
        let m_quarter = 25 - roi_quarter.x0;
        assert!(m_full >= m_half && m_half >= m_quarter && m_quarter > 0);

        let make_plate = |size: u32| -> Vec<f32> {
            let mut rgba = vec![0.0f32; (size * size * 4) as usize];
            for y in 0..size {
                for x in 0..size {
                    let i = ((y * size + x) * 4) as usize;
                    let v = if x < size / 2 { 0.75 } else { 0.0 };
                    rgba[i] = v;
                    rgba[i + 1] = v;
                    rgba[i + 2] = v;
                    rgba[i + 3] = 1.0;
                }
            }
            rgba
        };

        let mut target = Standalone::new(gpu.clone(), wgpu::TextureFormat::Rgba32Float);
        let mut render_scale = |scale: f64, size: u32| -> Vec<f32> {
            let rgba = make_plate(size);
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
            let out = target
                .render(&effect, &p, &input, IRect::from_size(size, size))
                .expect("scaled");
            target.finish().expect("finish scaled");
            assert_eq!(out.texel_size(), [size, size]);
            assert_eq!(out.rect, layer_rect);
            readback_rgba32f(&gpu, &out)
        };

        let full = render_scale(1.0, 256);
        let half = render_scale(0.5, 128);
        let quarter = render_scale(0.25, 64);

        let mut mae_half = 0.0f64;
        for y in 0..128usize {
            for x in 0..128usize {
                let avg = 0.25
                    * (full[((2 * y) * 256 + 2 * x) * 4]
                        + full[((2 * y) * 256 + 2 * x + 1) * 4]
                        + full[((2 * y + 1) * 256 + 2 * x) * 4]
                        + full[((2 * y + 1) * 256 + 2 * x + 1) * 4]);
                mae_half += f64::from((avg - half[(y * 128 + x) * 4]).abs());
            }
        }
        mae_half /= f64::from(128 * 128);
        assert!(
            mae_half < 0.004,
            "half-res diverged from full-res: mae={mae_half}"
        );

        let mut mae_qtr = 0.0f64;
        for y in 0..64usize {
            for x in 0..64usize {
                let mut sum = 0.0f32;
                for dy in 0..4 {
                    for dx in 0..4 {
                        sum += full[((4 * y + dy) * 256 + 4 * x + dx) * 4];
                    }
                }
                mae_qtr += f64::from((sum / 16.0 - quarter[(y * 64 + x) * 4]).abs());
            }
        }
        mae_qtr /= f64::from(64 * 64);
        assert!(
            mae_qtr < 0.008,
            "quarter-res diverged from full-res: mae={mae_qtr}"
        );
    }

    #[test]
    fn gpu_8bit_clamps_and_32bit_preserves_hdr_and_identities() {
        let Ok(gpu) = bae_gpu::GpuContext::new_headless(Default::default()) else {
            return;
        };
        let def = controls::tests::glow_darks_plugin();
        let effect = GlowDarks::of(&def).expect("stand-in");

        let (w, h) = (64u32, 64u32);
        let rect = IRect::from_size(w, h);
        let mut rgba = vec![0.0f32; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                let (r, g, b) = if x < 32 {
                    (0.0, 0.0, 0.0)
                } else {
                    (1.8, 1.4, 1.1)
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

        let active = render_effect(vec![(1001, Value::Float(50.0))]);

        let mut t32 = Standalone::new(gpu.clone(), wgpu::TextureFormat::Rgba32Float);
        let mut p32 = EffectParams::new(&active);
        p32.layer_bounds = rect;
        p32.float = true;
        let out32 = t32.render(&effect, &p32, &inp32, rect).expect("32f");
        t32.finish().expect("finish 32f");
        let px32 = readback_rgba32f(&gpu, &out32);
        let max_r = px32
            .iter()
            .step_by(4)
            .copied()
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(max_r > 1.5, "32f must preserve HDR values, got {max_r}");

        let mut t16 = Standalone::new(gpu.clone(), wgpu::TextureFormat::Rgba16Float);
        let mut p8 = EffectParams::new(&active);
        p8.layer_bounds = rect;
        p8.float = false;
        p8.whole = true;
        let out8 = t16.render(&effect, &p8, &inp16, rect).expect("8u");
        t16.finish().expect("finish 8u");
        let px8 = readback_rgba16f(&gpu, &out8);
        for chunk in px8.as_chunks::<4>().0 {
            assert!(
                (0.0..=1.0).contains(&chunk[0]),
                "8u must stay in [0, 1], got {}",
                chunk[0]
            );
        }

        // Amount = 0 and Mix with Original = 100 act as identity.
        for params_vec in [
            vec![(1001, Value::Float(0.0))],
            vec![(1001, Value::Float(100.0)), (16, Value::Float(100.0))],
        ] {
            let inst = render_effect(params_vec);
            let mut p = EffectParams::new(&inst);
            p.layer_bounds = rect;
            p.float = true;
            let out = t32.render(&effect, &p, &inp32, rect).expect("id");
            t32.finish().expect("finish id");
            let px = readback_rgba32f(&gpu, &out);
            let max_err = px
                .iter()
                .zip(&rgba)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f32, f32::max);
            assert!(max_err < 1e-6, "identity mismatch: max_err={max_err}");
        }
    }

    fn read_bin_f32(path: &Path) -> Vec<f32> {
        let bytes = std::fs::read(path).expect("read bin");
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&c| f32::from_le_bytes(c))
            .collect()
    }

    fn quantize_8u_roundtrip(src: &[f32]) -> Vec<f32> {
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() / 255.0;
        let mut out = vec![0.0f32; src.len()];
        for i in (0..src.len()).step_by(4) {
            let a = q(src[i + 3]);
            let (sr, sg, sb) = if src[i + 3] > 1e-6 {
                (
                    q(src[i] / src[i + 3]),
                    q(src[i + 1] / src[i + 3]),
                    q(src[i + 2] / src[i + 3]),
                )
            } else {
                (0.0, 0.0, 0.0)
            };
            out[i] = sr * a;
            out[i + 1] = sg * a;
            out[i + 2] = sb * a;
            out[i + 3] = a;
        }
        out
    }

    fn write_sbs_diff_png(out_path: &Path, w: u32, h: u32, ref_rgba: &[f32], gpu_rgba: &[f32]) {
        if let Some(parent) = out_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let total_w = w * 3;
        let mut rgb = vec![0u8; (total_w * h * 3) as usize];
        let to_u8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        for y in 0..h as usize {
            for x in 0..w as usize {
                let si = (y * w as usize + x) * 4;
                // Panel 0: Reference (left)
                let d0 = (y * total_w as usize + x) * 3;
                rgb[d0] = to_u8(ref_rgba[si]);
                rgb[d0 + 1] = to_u8(ref_rgba[si + 1]);
                rgb[d0 + 2] = to_u8(ref_rgba[si + 2]);
                // Panel 1: BAE GPU (middle)
                let d1 = (y * total_w as usize + (w as usize + x)) * 3;
                rgb[d1] = to_u8(gpu_rgba[si]);
                rgb[d1 + 1] = to_u8(gpu_rgba[si + 1]);
                rgb[d1 + 2] = to_u8(gpu_rgba[si + 2]);
                // Panel 2: 10x amplified abs diff (right)
                let d2 = (y * total_w as usize + (2 * w as usize + x)) * 3;
                rgb[d2] = to_u8((ref_rgba[si] - gpu_rgba[si]).abs() * 10.0);
                rgb[d2 + 1] = to_u8((ref_rgba[si + 1] - gpu_rgba[si + 1]).abs() * 10.0);
                rgb[d2 + 2] = to_u8((ref_rgba[si + 2] - gpu_rgba[si + 2]).abs() * 10.0);
            }
        }
        let file = std::fs::File::create(out_path).expect("create vis png");
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), total_w, h);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("png header");
        writer.write_image_data(&rgb).expect("png data");
    }

    #[test]
    fn offline_reference_accuracy_and_4k_benchmark() {
        let Ok(ref_dir_str) = std::env::var("BAE_GLOW_DARKS_REF_DIR") else {
            return;
        };
        let Ok(gpu) = bae_gpu::GpuContext::new_headless(Default::default()) else {
            return;
        };
        let ref_dir = Path::new(&ref_dir_str);
        let manifest_text =
            std::fs::read_to_string(ref_dir.join("manifest.json")).expect("read manifest");
        let manifest: serde_json::Value =
            serde_json::from_str(&manifest_text).expect("parse manifest");

        let def = controls::tests::glow_darks_plugin();
        let effect = GlowDarks::of(&def).expect("stand-in");
        let vis_dir = std::env::var("BAE_GLOW_DARKS_VIS_DIR").ok();

        let mut plates = std::collections::HashMap::new();
        for plate in manifest["plates"].as_array().expect("plates") {
            let name = plate["name"].as_str().unwrap().to_owned();
            let bin = ref_dir.join(plate["bin_file"].as_str().unwrap());
            plates.insert(name, read_bin_f32(&bin));
        }

        let mut t16 = Standalone::new(gpu.clone(), wgpu::TextureFormat::Rgba16Float);
        let mut t32 = Standalone::new(gpu.clone(), wgpu::TextureFormat::Rgba32Float);

        let mut worst_8u_mean = 0.0f64;
        let mut worst_32f_mean = 0.0f64;
        let mut worst_8u_max = 0.0f64;
        let mut worst_32f_max = 0.0f64;
        let mut cases_8u = 0usize;
        let mut cases_32f = 0usize;

        eprintln!(
            "\n{:<26} {:<5} {:>9} {:>9} {:>9} {:>9} {:>9}",
            "case", "depth", "meanRGBA", "meanRGB", "meanA", "p99_255", "max_255"
        );
        for case in manifest["cases"].as_array().expect("cases") {
            let id = case["id"].as_str().unwrap();
            let plate_name = case["plate"].as_str().unwrap();
            let depth = case["depth"].as_str().unwrap();
            let w = case["width"].as_u64().unwrap() as u32;
            let h = case["height"].as_u64().unwrap() as u32;
            let is_8u = depth == "8u";
            let rect = IRect::from_size(w, h);

            let mut overrides = Vec::new();
            if let Some(obj) = case["params_override"].as_object() {
                for (k, v) in obj {
                    let pid: u32 = k.split(':').next().unwrap().parse().unwrap();
                    let val = if let Some(b) = v.as_bool() {
                        Value::Bool(b)
                    } else if let Some(i) = v.as_i64() {
                        if pid == 3 {
                            Value::Int(i)
                        } else {
                            Value::Float(i as f64)
                        }
                    } else {
                        Value::Float(v.as_f64().unwrap())
                    };
                    overrides.push((pid, val));
                }
            }

            let inst = render_effect(overrides);
            assert!(
                effect
                    .resolve_alias_by_keys(&inst, &mut |_| Vec::new())
                    .is_some(),
                "case {id} unexpectedly fell back"
            );

            let plate_raw = &plates[plate_name];
            let gpu_px = if is_8u {
                let q_in = quantize_8u_roundtrip(plate_raw);
                let inp = Standalone::image(
                    upload_rgba16f(&gpu, w, h, &q_in),
                    rect,
                    ImageAlpha::Premultiplied,
                );
                let mut p = EffectParams::new(&inst);
                p.layer_bounds = rect;
                p.float = false;
                p.whole = true;
                let out = t16.render(&effect, &p, &inp, rect).expect("render 8u");
                t16.finish().expect("finish 8u");
                readback_rgba16f(&gpu, &out)
            } else {
                let inp = Standalone::image(
                    upload_rgba32f(&gpu, w, h, plate_raw),
                    rect,
                    ImageAlpha::Premultiplied,
                );
                let mut p = EffectParams::new(&inst);
                p.layer_bounds = rect;
                p.float = true;
                let out = t32.render(&effect, &p, &inp, rect).expect("render 32f");
                t32.finish().expect("finish 32f");
                readback_rgba32f(&gpu, &out)
            };

            let ref_px = read_bin_f32(&ref_dir.join(case["bin_file"].as_str().unwrap()));
            let n = (w * h) as usize;
            let mut sum_rgba = 0.0f64;
            let mut sum_rgb = 0.0f64;
            let mut sum_a = 0.0f64;
            let mut max_e = 0.0f64;
            let mut errs = Vec::with_capacity(n);
            for i in 0..n {
                let er = f64::from((gpu_px[i * 4] - ref_px[i * 4]).abs()) * 255.0;
                let eg = f64::from((gpu_px[i * 4 + 1] - ref_px[i * 4 + 1]).abs()) * 255.0;
                let eb = f64::from((gpu_px[i * 4 + 2] - ref_px[i * 4 + 2]).abs()) * 255.0;
                let ea = f64::from((gpu_px[i * 4 + 3] - ref_px[i * 4 + 3]).abs()) * 255.0;
                let px_max = er.max(eg).max(eb).max(ea);
                sum_rgb += (er + eg + eb) / 3.0;
                sum_a += ea;
                sum_rgba += (er + eg + eb + ea) / 4.0;
                max_e = max_e.max(px_max);
                errs.push(px_max);
            }
            errs.sort_by(f64::total_cmp);
            let p99 = errs[(n * 99) / 100];
            let mean_rgba = sum_rgba / n as f64;
            let mean_rgb = sum_rgb / n as f64;
            let mean_a = sum_a / n as f64;
            eprintln!(
                "{id:<26} {depth:<5} {mean_rgba:>9.4} {mean_rgb:>9.4} {mean_a:>9.4} {p99:>9.3} {max_e:>9.3}"
            );

            if is_8u {
                cases_8u += 1;
                worst_8u_mean = worst_8u_mean.max(mean_rgba);
                worst_8u_max = worst_8u_max.max(max_e);
            } else {
                cases_32f += 1;
                worst_32f_mean = worst_32f_mean.max(mean_rgba);
                worst_32f_max = worst_32f_max.max(max_e);
            }

            if let Some(ref vdir) = vis_dir {
                let vis_path = Path::new(vdir).join(format!("sbs_{id}.png"));
                write_sbs_diff_png(&vis_path, w, h, &ref_px, &gpu_px);
            }

            assert!(
                mean_rgba <= 1.0,
                "case {id} mean error {mean_rgba:.4}/255 exceeded 1.0/255"
            );
        }
        eprintln!(
            "\nSummary: 8u ({cases_8u} cases) worst_mean={worst_8u_mean:.4}/255 worst_max={worst_8u_max:.3} | 32f ({cases_32f} cases) worst_mean={worst_32f_mean:.4}/255 worst_max={worst_32f_max:.3}"
        );

        // Standalone 4K (3840x2160) GPU benchmark in 16f and 32f (typical Amount=30, Blur=100)
        if std::env::var("BAE_GLOW_DARKS_BENCH_4K").is_ok() {
            let (bw, bh) = (3840u32, 2160u32);
            let brect = IRect::from_size(bw, bh);
            let mut plate4k = vec![0.0f32; (bw * bh * 4) as usize];
            for y in 0..bh {
                for x in 0..bw {
                    let i = ((y * bw + x) * 4) as usize;
                    let v = (x as f32 / bw as f32) * (1.0 - 0.5 * y as f32 / bh as f32);
                    plate4k[i] = v;
                    plate4k[i + 1] = v * 0.85;
                    plate4k[i + 2] = v * 0.7;
                    plate4k[i + 3] = 1.0;
                }
            }
            let bench_cfg = |label: &str, params_vec: Vec<(u32, Value)>| {
                let inst4k = render_effect(params_vec);
                let mut t16_local = Standalone::new(gpu.clone(), wgpu::TextureFormat::Rgba16Float);
                let mut t32_local = Standalone::new(gpu.clone(), wgpu::TextureFormat::Rgba32Float);

                let inp16 = Standalone::image(
                    upload_rgba16f(&gpu, bw, bh, &plate4k),
                    brect,
                    ImageAlpha::Premultiplied,
                );
                let mut p16 = EffectParams::new(&inst4k);
                p16.layer_bounds = brect;
                p16.float = false;
                p16.whole = true;
                for _ in 0..3 {
                    let _ = t16_local
                        .render(&effect, &p16, &inp16, brect)
                        .expect("warm 16f");
                    t16_local.finish().expect("warm 16f finish");
                }
                let mut times16 = Vec::new();
                for _ in 0..10 {
                    let s = Instant::now();
                    let _ = t16_local
                        .render(&effect, &p16, &inp16, brect)
                        .expect("bench 16f");
                    t16_local.finish().expect("bench 16f finish");
                    times16.push(s.elapsed().as_secs_f64() * 1000.0);
                }
                times16.sort_by(f64::total_cmp);

                let inp32 = Standalone::image(
                    upload_rgba32f(&gpu, bw, bh, &plate4k),
                    brect,
                    ImageAlpha::Premultiplied,
                );
                let mut p32 = EffectParams::new(&inst4k);
                p32.layer_bounds = brect;
                p32.float = true;
                for _ in 0..3 {
                    let _ = t32_local
                        .render(&effect, &p32, &inp32, brect)
                        .expect("warm 32f");
                    t32_local.finish().expect("warm 32f finish");
                }
                let mut times32 = Vec::new();
                for _ in 0..10 {
                    let s = Instant::now();
                    let _ = t32_local
                        .render(&effect, &p32, &inp32, brect)
                        .expect("bench 32f");
                    t32_local.finish().expect("bench 32f finish");
                    times32.push(s.elapsed().as_secs_f64() * 1000.0);
                }
                times32.sort_by(f64::total_cmp);

                eprintln!(
                    "4K (3840x2160) {label}: 16f median={:.2}ms (min={:.2}ms) | 32f median={:.2}ms (min={:.2}ms)",
                    times16[times16.len() / 2],
                    times16[0],
                    times32[times32.len() / 2],
                    times32[0],
                );
            };

            bench_cfg("Amount=30 Blur=100", vec![(1001, Value::Float(30.0))]);
            bench_cfg(
                "Amount=100 Blur=100 MatteBlur=20",
                vec![(1001, Value::Float(100.0)), (1021, Value::Float(20.0))],
            );
            bench_cfg(
                "Amount=100 Blur=5 (direct 1x)",
                vec![(1001, Value::Float(100.0)), (1002, Value::Float(5.0))],
            );
        }
    }
}
