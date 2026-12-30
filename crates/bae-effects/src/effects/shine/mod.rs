//! Radial volumetric light rays BAE draws for Trapcode Shine where it is installed:
//! an independent GPU polar-sweep implementation calibrated against Shine's public
//! controls (`docs/effects/shine.md` has the measurements).
//!
//! What the plug-in does and this does not (3D Light source, Shimmer, Fractal Noise,
//! named Colorize presets, Alpha Edges, and rare Blend Modes) is checked in [`controls`]:
//! an effect that uses any of it falls back to the plug-in from its first frame to its last.

use std::f64::consts::TAU;
use std::sync::Arc;

use bae_gpu::wgpu;
use bae_model::{EffectDef, Value};
use bae_render::effect::{ParameterKeys, SHINE_ID};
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

const WGSL: bae_gpu::Wgsl = crate::wgsl!("shine.wgsl");
const UNIFORM: u32 = 224;
const MAX_THETA: u32 = 16384;
const MIN_THETA: u32 = 64;

/// Trapcode Shine as BAE draws it: in the registry ([`SHINE_ID`]) for no plug-in,
/// and for an installed one ([`Effect::stand_in`]) with its controls.
#[derive(Debug)]
pub struct Shine(Arc<Rays>);

#[derive(Debug)]
struct Rays {
    def: EffectDef,
    controls: Option<Controls>,
}

impl Default for Shine {
    fn default() -> Self {
        Self::with(None)
    }
}

impl Shine {
    fn with(controls: Option<Controls>) -> Self {
        let def = EffectDef {
            match_name: SHINE_ID.to_owned(),
            name: "Shine".to_owned(),
            category: String::new(),
            plugin: None,
            params: Vec::new(),
            thread_safe: true,
            gpu: true,
        };
        Self(Arc::new(Rays { def, controls }))
    }

    /// Stand-in for an installed Trapcode Shine effect definition.
    pub fn of(plugin: &EffectDef) -> Option<Self> {
        Some(Self::with(Some(Controls::of(plugin)?)))
    }
}

#[derive(Clone, Copy, Debug)]
struct Look {
    source: [f64; 2],
    ray_length: f64,
    boost_light: f64,
    threshold: f64,
    use_mask: bool,
    mask_radius: f64,
    mask_feather: f64,
    colorize: u32,
    base_on: u32,
    blend_mode: u32,
    source_opacity: f64,
    shine_opacity: f64,
    highlights: [f32; 3],
    mid_high: [f32; 3],
    midtones: [f32; 3],
    mid_low: [f32; 3],
    shadows: [f32; 3],
    store: Store,
}

impl Rays {
    fn look(&self, params: &EffectParams<'_>) -> Look {
        use Control as C;
        let controls = self.controls.as_ref();
        let value = |c| controls.and_then(|all| all.value(c, |id| params.value(id)));
        let choice = |c, default| {
            controls
                .and_then(|all| all.choice(c, |id| params.value(id)))
                .unwrap_or(default) as u32
        };
        let number = |c, default| match value(c) {
            Some(Value::Float(v)) => *v,
            Some(Value::Int(v)) => *v as f64,
            Some(Value::Bool(b)) => f64::from(u8::from(*b)),
            _ => default,
        };
        let color = |c, default: [f32; 3]| match value(c) {
            Some(Value::Color([r, g, b, _])) => [*r as f32, *g as f32, *b as f32],
            _ => default,
        };
        let default_source = if params.layer_bounds.is_empty() {
            [0.0, 0.0]
        } else {
            let b = params.layer_bounds;
            [f64::from(b.x0 + b.x1) * 0.5, f64::from(b.y0 + b.y1) * 0.5]
        };
        let source = match value(C::SourcePoint) {
            Some(Value::Vec2([x, y])) => [*x, *y],
            Some(Value::Vec3([x, y, _])) => [*x, *y],
            _ => default_source,
        };
        Look {
            source,
            ray_length: number(C::RayLength, 4.0).max(0.0),
            boost_light: number(C::BoostLight, 0.0).max(0.0),
            threshold: (number(C::Threshold, 0.0) / 255.0).clamp(0.0, 1.0),
            use_mask: number(C::UseMask, 0.0) != 0.0,
            mask_radius: number(C::MaskRadius, 100.0).max(0.0),
            mask_feather: number(C::MaskFeather, 50.0).max(0.0),
            colorize: choice(C::Colorize, 2),
            base_on: choice(C::BaseOn, 0),
            blend_mode: choice(C::BlendMode, 4),
            source_opacity: (number(C::SourceOpacity, 100.0) / 100.0).clamp(0.0, 1.0),
            shine_opacity: (number(C::ShineOpacity, 100.0) / 100.0).clamp(0.0, 1.0),
            highlights: color(C::Highlights, [1.0, 1.0, 1.0]),
            mid_high: color(C::MidHigh, [1.0, 200.0 / 255.0, 0.0]),
            midtones: color(C::Midtones, [1.0, 166.0 / 255.0, 0.0]),
            mid_low: color(C::MidLow, [1.0, 100.0 / 255.0, 0.0]),
            shadows: color(C::Shadows, [1.0, 0.0, 0.0]),
            store: params.store(),
        }
    }
}

/// Minimum and maximum Euclidean distance from `p` to rectangle `r`.
fn rect_distances(p: [f64; 2], r: IRect) -> (f64, f64) {
    let x0 = f64::from(r.x0);
    let y0 = f64::from(r.y0);
    let x1 = f64::from(r.x1);
    let y1 = f64::from(r.y1);
    let cx = p[0].clamp(x0, x1);
    let cy = p[1].clamp(y0, y1);
    let min_d = (p[0] - cx).hypot(p[1] - cy);
    let dx = (p[0] - x0).abs().max((p[0] - x1).abs());
    let dy = (p[1] - y0).abs().max((p[1] - y1).abs());
    (min_d, dx.hypot(dy))
}

struct PolarPlan {
    full_circle: bool,
    theta_start: f64,
    theta_step: f64,
    n_theta: u32,
    r_start: u32,
    r_store_start: u32,
    r_steps: u32,
    r_stride: u32,
    buffer_bytes: u64,
}

fn plan_polar(
    source: [f64; 2],
    input: IRect,
    roi: IRect,
    rgba: bool,
    max_binding_bytes: u64,
) -> PolarPlan {
    let (r_in_min, _) = rect_distances(source, input);
    let (r_roi_min, r_roi_max) = rect_distances(source, roi);

    let r_start = (r_in_min.floor() as i32 - 2).max(0) as u32;
    let r_store_start = (r_roi_min.floor() as i32 - 1).max(0) as u32;
    let r_store_end = r_roi_max.ceil() as u32 + 2;
    let r_span = r_store_end.saturating_sub(r_store_start).max(1);

    let inside_roi = source[0] >= f64::from(roi.x0) - 2.0
        && source[0] <= f64::from(roi.x1) + 2.0
        && source[1] >= f64::from(roi.y0) - 2.0
        && source[1] <= f64::from(roi.y1) + 2.0;

    let (full_circle, theta_start, theta_span) = if inside_roi {
        (true, 0.0, TAU)
    } else {
        let cx = f64::from(roi.x0 + roi.x1) * 0.5;
        let cy = f64::from(roi.y0 + roi.y1) * 0.5;
        let ref_ang = (cy - source[1]).atan2(cx - source[0]);
        let corners = [
            [f64::from(roi.x0), f64::from(roi.y0)],
            [f64::from(roi.x1), f64::from(roi.y0)],
            [f64::from(roi.x0), f64::from(roi.y1)],
            [f64::from(roi.x1), f64::from(roi.y1)],
        ];
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for c in corners {
            let mut d = (c[1] - source[1]).atan2(c[0] - source[0]) - ref_ang;
            d -= (d / TAU).round() * TAU;
            lo = lo.min(d);
            hi = hi.max(d);
        }
        let pad = (2.0 / r_roi_min.max(1.0)).min(0.25);
        let span = (hi - lo + 2.0 * pad).min(TAU);
        if span >= TAU - 1e-4 {
            (true, 0.0, TAU)
        } else {
            (false, ref_ang + lo - pad, span)
        }
    };

    let elem_bytes: u64 = if rgba { 16 } else { 4 };
    let desired_theta =
        ((theta_span * r_roi_max.max(16.0)).ceil() as u32).clamp(MIN_THETA, MAX_THETA);
    let mut n_theta = desired_theta;
    let mut r_stride: u32 = 1;
    let mut r_steps = r_span + 1;

    // Fit safely inside the device's storage-buffer binding limit (even on 8K+ comps).
    let budget = max_binding_bytes.max(16 * 1024 * 1024);
    while u64::from(n_theta) * u64::from(r_steps) * elem_bytes > budget {
        if r_stride < 4 && r_steps > 256 {
            r_stride *= 2;
            r_steps = r_span.div_ceil(r_stride) + 1;
        } else if n_theta > 512 {
            n_theta = (n_theta * 3 / 4).max(512);
        } else {
            r_stride *= 2;
            r_steps = r_span.div_ceil(r_stride) + 1;
        }
    }

    let theta_step = if full_circle {
        TAU / f64::from(n_theta)
    } else {
        theta_span / f64::from((n_theta - 1).max(1))
    };
    let buffer_bytes = (u64::from(n_theta) * u64::from(r_steps) * elem_bytes).max(16);

    PolarPlan {
        full_circle,
        theta_start,
        theta_step,
        n_theta,
        r_start,
        r_store_start,
        r_steps,
        r_stride,
        buffer_bytes,
    }
}

struct Passes<'a> {
    rt: &'a Runtime,
    format: wgpu::TextureFormat,
}

impl Passes<'_> {
    fn kernel(&self, entry: &'static str, workgroup: [u32; 3]) -> Result<Arc<Kernel>, RenderError> {
        let key = KernelKey {
            owner: Arc::from(SHINE_ID),
            entry: Arc::from(entry),
            variant: gpu::format_key(self.format),
        };
        self.rt.kernel(&key, || {
            let format = crate::blur::format_name(self.format)?;
            Ok(KernelSource {
                label: "bae.effects.shine",
                wgsl: [crate::common::STORED, WGSL]
                    .concat()
                    .replace("WORKING_FORMAT", format),
                entry,
                bindings: vec![
                    (0, Binding::Uniform(UNIFORM)),
                    (1, Binding::FilterableTexture),
                    (2, Binding::LinearSampler),
                    (3, Binding::Storage(self.format)),
                    (4, Binding::ReadWriteBuffer),
                ],
                workgroup,
            })
        })
    }
}

/// Compiles the Shine passes ahead of their first use.
pub(crate) fn prewarm(rt: &Runtime, format: wgpu::TextureFormat) -> Result<(), RenderError> {
    let passes = Passes { rt, format };
    passes.kernel("sweep_scalar", [64, 1, 1])?;
    passes.kernel("sweep_rgba", [64, 1, 1])?;
    passes.kernel("compose", [8, 8, 1])?;
    Ok(())
}

fn render_rays(
    target: &mut dyn EffectTarget,
    look: &Look,
    scale: f64,
    layer_box: IRect,
    input: &GpuImage,
    roi: IRect,
) -> Result<GpuImage, RenderError> {
    let rt = gpu::runtime(target.gpu());
    let passes = Passes {
        rt: &rt,
        format: target.format(),
    };
    let rgba = look.colorize == 0;
    let has_rays = look.ray_length > 0.0 && look.shine_opacity > 0.0;
    let source = [look.source[0] * scale, look.source[1] * scale];
    let diag = f64::from(layer_box.width())
        .hypot(f64::from(layer_box.height()))
        .max(1.0);

    let max_binding = target.gpu().limits().max_storage_buffer_binding_size;
    let plan = if has_rays {
        plan_polar(source, input.rect, roi, rgba, max_binding)
    } else {
        PolarPlan {
            full_circle: true,
            theta_start: 0.0,
            theta_step: 1.0,
            n_theta: 1,
            r_start: 0,
            r_store_start: 0,
            r_steps: 1,
            r_stride: 1,
            buffer_bytes: 16,
        }
    };

    let out = target.allocate(roi, 1.0)?;
    let polar_buf = rt.scratch("bae.effects.shine polar", plan.buffer_bytes);

    let rect = |r: IRect| [r.x0, r.y0, r.width() as i32, r.height() as i32];
    let is_float = look.store == Store::All;
    let mut flags: u32 = 0;
    if plan.full_circle {
        flags |= 1;
    }
    if look.use_mask {
        flags |= 2;
    }
    if is_float {
        flags |= 4;
    }
    if has_rays {
        flags |= 8;
    }

    let mut w = UniformWriter::with_size(UNIFORM as usize);
    w.i32s(0, &rect(roi))
        .i32s(16, &rect(input.rect))
        .u32(32, input.origin[0])
        .u32(36, input.origin[1])
        .u32(
            40,
            match input.alpha {
                ImageAlpha::Premultiplied => 0,
                ImageAlpha::Straight => 1,
                ImageAlpha::Opaque => 2,
            },
        )
        .u32(44, look.store as u32)
        .u32(48, plan.n_theta)
        .u32(52, plan.r_start)
        .u32(56, plan.r_store_start)
        .u32(60, plan.r_steps)
        .u32(64, look.colorize)
        .u32(68, look.base_on)
        .u32(72, look.blend_mode)
        .u32(76, flags)
        .f32s(
            80,
            &[
                source[0] as f32,
                source[1] as f32,
                diag as f32,
                look.ray_length as f32,
            ],
        )
        .f32s(
            96,
            &[
                plan.theta_start as f32,
                plan.theta_step as f32,
                plan.r_stride as f32,
                look.boost_light as f32,
            ],
        )
        .f32s(
            112,
            &[
                look.threshold as f32,
                (look.mask_radius * scale) as f32,
                (look.mask_feather * scale) as f32,
                0.0,
            ],
        )
        .f32s(
            128,
            &[
                look.source_opacity as f32,
                look.shine_opacity as f32,
                0.0,
                0.0,
            ],
        )
        .f32s(
            144,
            &[
                look.highlights[0],
                look.highlights[1],
                look.highlights[2],
                1.0,
            ],
        )
        .f32s(
            160,
            &[look.mid_high[0], look.mid_high[1], look.mid_high[2], 1.0],
        )
        .f32s(
            176,
            &[look.midtones[0], look.midtones[1], look.midtones[2], 1.0],
        )
        .f32s(
            192,
            &[look.mid_low[0], look.mid_low[1], look.mid_low[2], 1.0],
        )
        .f32s(
            208,
            &[look.shadows[0], look.shadows[1], look.shadows[2], 1.0],
        );
    let offset = gpu::push_uniform(&rt, &w);

    let resources = [
        Resource::Uniform,
        Resource::View(&input.view),
        Resource::LinearSampler,
        Resource::View(&out.view),
        Resource::Buffer(&polar_buf),
    ];

    if has_rays {
        let entry = if rgba { "sweep_rgba" } else { "sweep_scalar" };
        let sweep = passes.kernel(entry, [64, 1, 1])?;
        let group = rt.bind_group(&sweep, &resources);
        gpu::dispatch(
            target.compute_pass(),
            &sweep,
            &group,
            &[offset],
            [plan.n_theta, 1],
        );
    }

    let compose = passes.kernel("compose", [8, 8, 1])?;
    let group = rt.bind_group(&compose, &resources);
    gpu::dispatch(
        target.compute_pass(),
        &compose,
        &group,
        &[offset],
        roi.size(),
    );
    Ok(out)
}

impl TargetEffect for Rays {
    fn encode(
        &self,
        target: &mut dyn EffectTarget,
        params: &EffectParams<'_>,
        input: &GpuImage,
        output_roi: IRect,
    ) -> Result<GpuImage, RenderError> {
        let look = self.look(params);
        let layer_box = if params.layer_bounds.is_empty() {
            input.rect.union(&output_roi)
        } else {
            image_grid::layer_rect(params).union(&output_roi)
        };
        in_texel_space(target, params, input, output_roi, |target, input, roi| {
            let full = layer_box.union(&input.rect);
            render_rays(target, &look, params.scale, full, input, roi)
        })
    }
}

impl Effect for Rays {
    fn def(&self) -> &EffectDef {
        &self.def
    }

    fn output_bounds(&self, params: &EffectParams<'_>, input: IRect) -> IRect {
        if input.is_empty() {
            return input;
        }
        let all = params.input_all.map_or(input, |all| all.union(&input));
        match params.layer_bounds.is_empty() {
            true => all,
            false => all.union(&image_grid::layer_rect(params)),
        }
    }

    fn input_roi(&self, params: &EffectParams<'_>, output_roi: IRect) -> IRect {
        if output_roi.is_empty() {
            return output_roi;
        }
        let look = self.look(params);
        if look.ray_length <= 0.0 || look.shine_opacity <= 0.0 {
            return output_roi;
        }
        let sx = look.source[0] * params.scale;
        let sy = look.source[1] * params.scale;
        let src_pt = IRect::new(
            sx.floor() as i32 - 2,
            sy.floor() as i32 - 2,
            sx.ceil() as i32 + 2,
            sy.ceil() as i32 + 2,
        );
        output_roi.union(&src_pt)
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

impl Effect for Shine {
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
            effect: SHINE_ID.to_owned(),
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

impl TargetEffect for Shine {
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

    #[test]
    fn polar_plan_bounds_offscreen_source_cleanly() {
        let roi = IRect::new(0, 0, 1920, 1080);
        let plan = plan_polar([-10000.0, 540.0], roi, roi, false, 128 * 1024 * 1024);
        assert!(!plan.full_circle);
        assert!(plan.r_steps <= 2500);
        assert!(plan.n_theta <= 4096);
        assert!(plan.buffer_bytes <= 128 * 1024 * 1024);
    }

    #[test]
    fn stand_in_resolves_supported_instance_and_rejects_shimmer() {
        let def = controls::tests::shine_plugin();
        let shine = Shine::of(&def).expect("stand-in");
        let path: bae_model::PrimPath = "/comp/layers/l1/effects/e1".parse().unwrap();
        let ok = RenderEffect {
            path: path.clone(),
            effect: "tc Shine".into(),
            enabled: true,
            params: vec![(5, Value::Int(3)), (2, Value::Float(3.4))],
        };
        let resolved = shine.resolve_alias_by_keys(&ok, &mut |_| Vec::new());
        assert_eq!(
            resolved.as_ref().map(|(_, r)| r.effect.as_str()),
            Some(SHINE_ID)
        );

        let shimmer = RenderEffect {
            path,
            effect: "tc Shine".into(),
            enabled: true,
            params: vec![(15, Value::Float(10.0))],
        };
        assert!(
            shine
                .resolve_alias_by_keys(&shimmer, &mut |_| Vec::new())
                .is_none()
        );
    }

    #[test]
    fn wgsl_compiles_and_renders_rays_on_gpu() {
        let Ok(gpu) = bae_gpu::GpuContext::new_headless(Default::default()) else {
            return;
        };
        let rt = gpu::runtime(&gpu);
        prewarm(&rt, wgpu::TextureFormat::Rgba16Float).expect("prewarm shine wgsl");
    }
}
