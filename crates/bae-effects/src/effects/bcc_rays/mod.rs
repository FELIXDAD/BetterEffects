//! Clean-room GPU replacement for BorisFX `BCC Rays Textured OBSOLETE` (`BCC3Rays Textured`).
//!
//! Uses a 2-pass polar radial sweep with Gaussian distance falloff, asymmetric rising-edge
//! accumulation, a 6-stop colorize ramp, and an inline 3D ridged procedural noise field
//! (`Texture Mode = On / View`). Unsupported features (PixelChooser, Beat Reactor, active
//! Mocha/Motion Tracker, Strings/Shimmer, Reduce Flicker, Color Source Layer, non-RGB
//! Colorize, Edge/Cartoon Light From, non-default Look presets, and uncommon Apply Modes)
//! are checked in [`controls`] and fall back to the installed plug-in for the entire layer.

use std::f64::consts::TAU;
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

/// BAE effect registry identifier for the native `BCC3Rays Textured` replacement.
pub const ID: &str = "bae.effects/bcc-rays-textured";

const WGSL: bae_gpu::Wgsl = crate::wgsl!("bcc_rays.wgsl");
const UNIFORM: u32 = 288;
const MAX_THETA: u32 = 8192;
const MIN_THETA: u32 = 64;

const DEFAULT_COLORS: [[f32; 3]; 6] = [
    [16.0 / 255.0, 16.0 / 255.0, 16.0 / 255.0],
    [128.0 / 255.0, 16.0 / 255.0, 16.0 / 255.0],
    [235.0 / 255.0, 60.0 / 255.0, 0.0],
    [235.0 / 255.0, 128.0 / 255.0, 60.0 / 255.0],
    [235.0 / 255.0, 235.0 / 255.0, 128.0 / 255.0],
    [235.0 / 255.0, 235.0 / 255.0, 235.0 / 255.0],
];

/// BorisFX `BCC Rays Textured OBSOLETE` as drawn by BAE on the GPU.
#[derive(Debug)]
pub struct BccRaysTextured(Arc<Rays>);

#[derive(Debug)]
struct Rays {
    def: EffectDef,
    controls: Option<Controls>,
}

impl Default for BccRaysTextured {
    fn default() -> Self {
        Self::with(None)
    }
}

impl BccRaysTextured {
    fn with(controls: Option<Controls>) -> Self {
        let def = EffectDef {
            match_name: ID.to_owned(),
            name: "BCC Rays Textured".to_owned(),
            category: String::new(),
            plugin: None,
            params: Vec::new(),
            thread_safe: true,
            gpu: true,
        };
        Self(Arc::new(Rays { def, controls }))
    }

    /// Stand-in for an installed `BCC3Rays Textured` effect definition.
    pub fn of(plugin: &EffectDef) -> Option<Self> {
        Some(Self::with(Some(Controls::of(plugin)?)))
    }
}

#[derive(Clone, Copy, Debug)]
struct Look {
    source: [f64; 2],
    intensity: f64,
    ray_length: f64,
    holdout_radius: f64,
    texture_mode: u32, // 0 On, 1 View, 2 Off
    texture_amount: f64,
    texture_scale: f64,
    texture_flow_rate: f64,
    texture_flow_dir_deg: f64,
    texture_morph_start: f64,
    texture_morph_rate: f64,
    texture_radius: f64,
    texture_falloff: f64,
    color_mode: u32, // 0 Colorize, 1 Image, 2 Light Matte
    light_from: u32, // 0 Luma, 1 Alpha, 2 Red, 3 Green, 4 Blue
    apply_mode: u32,
    source_threshold: f64,
    light_threshold: f64,
    source_opacity: f64,
    light_opacity: f64,
    mix_original: f64,
    colors: [[f32; 3]; 6],
    color_on: [bool; 6],
    black_point: f64,
    white_point: f64,
    squeeze: f64,
    gradient_offset: f64,
    time_sec: f64,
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
        let switch = |c, default| match value(c) {
            Some(Value::Bool(b)) => *b,
            Some(Value::Int(v)) => *v != 0,
            Some(Value::Float(v)) => *v != 0.0,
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
            [
                f64::from(b.x0) + f64::from(b.width()) * 0.6,
                f64::from(b.y0) + f64::from(b.height()) * 0.4,
            ]
        };
        let source = match value(C::LightSource) {
            Some(Value::Vec2([x, y])) => [*x, *y],
            Some(Value::Vec3([x, y, _])) => [*x, *y],
            _ => default_source,
        };

        Look {
            source,
            intensity: number(C::Intensity, 125.0).max(0.0),
            ray_length: number(C::RayLength, 80.0).max(0.0),
            holdout_radius: number(C::HoldoutRadius, 1.0).max(0.0),
            texture_mode: choice(C::TextureMode, 0),
            texture_amount: number(C::TextureAmount, 75.0),
            texture_scale: number(C::TextureScale, 15.0).max(0.5),
            texture_flow_rate: number(C::TextureFlowRate, 35.0),
            texture_flow_dir_deg: number(C::TextureFlowDirection, 90.0),
            texture_morph_start: number(C::TextureMorphStart, 0.0),
            texture_morph_rate: number(C::TextureMorphRate, 25.0),
            texture_radius: number(C::TextureRadius, 20.0).max(0.0),
            texture_falloff: number(C::TextureFalloff, 10.0).max(0.0),
            color_mode: choice(C::ColorMode, 0),
            light_from: choice(C::LightFrom, 0),
            apply_mode: choice(C::ApplyMode, 2), // In Front
            source_threshold: number(C::SourceThreshold, 0.0).max(0.0),
            light_threshold: number(C::LightThreshold, 0.0).max(0.0),
            source_opacity: (number(C::SourceOpacity, 100.0) / 100.0).clamp(0.0, 1.0),
            light_opacity: (number(C::LightOpacity, 100.0) / 100.0).clamp(0.0, 1.0),
            mix_original: (number(C::MixWithOriginal, 0.0) / 100.0).clamp(0.0, 1.0),
            colors: [
                color(C::Color1, DEFAULT_COLORS[0]),
                color(C::Color2, DEFAULT_COLORS[1]),
                color(C::Color3, DEFAULT_COLORS[2]),
                color(C::Color4, DEFAULT_COLORS[3]),
                color(C::Color5, DEFAULT_COLORS[4]),
                color(C::Color6, DEFAULT_COLORS[5]),
            ],
            color_on: [
                true,
                switch(C::Color2On, true),
                switch(C::Color3On, true),
                switch(C::Color4On, true),
                switch(C::Color5On, true),
                true,
            ],
            black_point: number(C::BlackPoint, 0.0),
            white_point: number(C::WhitePoint, 100.0),
            squeeze: number(C::Squeeze, 0.0),
            gradient_offset: number(C::GradientOffset, 0.0),
            time_sec: params.time.as_seconds(),
            store: params.store(),
        }
    }

    fn is_time_varying(&self, params: &EffectParams<'_>) -> bool {
        let look = self.look(params);
        if look.texture_mode == 2 {
            // Texture Mode = Off
            return false;
        }
        if look.texture_mode == 0 && look.texture_amount.abs() <= 1e-6 {
            // Texture Mode = On with zero texture modulation
            return false;
        }
        look.texture_flow_rate.abs() > 1e-6 || look.texture_morph_rate.abs() > 1e-6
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
    image_color: bool,
    max_binding_bytes: u64,
) -> PolarPlan {
    let (r_in_min, _) = rect_distances(source, input);
    let (r_roi_min, r_roi_max) = rect_distances(source, roi);

    let r_store_start = (r_roi_min.floor() as i32 - 1).max(0) as u32;
    // Start no later than r_store_start so every stored slot in the scratch buffer is written.
    let r_start = ((r_in_min.floor() as i32 - 2).max(0) as u32).min(r_store_start);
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

    let elem_bytes: u64 = if image_color { 20 } else { 4 };
    let desired_theta =
        ((theta_span * r_roi_max.max(16.0) * 1.25).ceil() as u32).clamp(MIN_THETA, MAX_THETA);
    let mut n_theta = desired_theta;
    let mut r_stride: u32 = 1;
    let mut r_steps = r_span + 1;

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
    let buffer_bytes = (u64::from(n_theta) * u64::from(r_steps) * elem_bytes).max(20);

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
            owner: Arc::from(ID),
            entry: Arc::from(entry),
            variant: gpu::format_key(self.format),
        };
        self.rt.kernel(&key, || {
            let format = crate::blur::format_name(self.format)?;
            Ok(KernelSource {
                label: "bae.effects.bcc_rays",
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

/// Compiles the `BCC3Rays Textured` GPU kernels ahead of first use.
#[allow(dead_code)] // Wired into project_warmup.rs on merge.
pub(crate) fn prewarm(rt: &Runtime, format: wgpu::TextureFormat) -> Result<(), RenderError> {
    let passes = Passes { rt, format };
    passes.kernel("sweep_scalar", [64, 1, 1])?;
    passes.kernel("sweep_rgba", [64, 1, 1])?;
    passes.kernel("compose", [8, 8, 1])?;
    Ok(())
}

fn pack_stops(colors: &[[f32; 3]; 6], enabled: &[bool; 6]) -> ([[f32; 4]; 6], usize) {
    let mut stops = [[0.0f32; 4]; 6];
    let mut count = 0usize;
    for i in 0..6 {
        if enabled[i] {
            stops[count] = [colors[i][0], colors[i][1], colors[i][2], i as f32 / 5.0];
            count += 1;
        }
    }
    let last = stops[count.saturating_sub(1)];
    for slot in &mut stops[count..] {
        *slot = last;
    }
    (stops, count.max(2))
}

fn render_rays(
    target: &mut dyn EffectTarget,
    look: &Look,
    scale: f64,
    ref_width_full: f64,
    input: &GpuImage,
    roi: IRect,
) -> Result<GpuImage, RenderError> {
    let rt = gpu::runtime(target.gpu());
    let passes = Passes {
        rt: &rt,
        format: target.format(),
    };

    let tex_view = look.texture_mode == 1;
    let tex_on = look.texture_mode == 0 && look.texture_amount.abs() > 1e-6;
    let image_color = look.color_mode == 1;
    let has_rays = !tex_view && (look.ray_length > 0.0 || tex_on);
    let source = [look.source[0] * scale, look.source[1] * scale];

    let max_binding = target.gpu().limits().max_storage_buffer_binding_size;
    let plan = if has_rays {
        plan_polar(source, input.rect, roi, image_color, max_binding)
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
            buffer_bytes: 20,
        }
    };

    let out = target.allocate(roi, 1.0)?;
    let polar_buf = rt.scratch("bae.effects.bcc_rays polar", plan.buffer_bytes);

    let rect = |r: IRect| [r.x0, r.y0, r.width() as i32, r.height() as i32];
    let is_float = look.store == Store::All;
    let mut flags: u32 = 0;
    if plan.full_circle {
        flags |= 1;
    }
    if is_float {
        flags |= 2;
    }
    if has_rays {
        flags |= 4;
    }
    if tex_on {
        flags |= 8;
    }
    if tex_view {
        flags |= 16;
    }

    // Calibrated radial decay parameters in full-resolution pixel space.
    let w0 = 0.12 + 0.88 * (1.0 - look.ray_length / 30.0).max(0.0).powi(3);
    let c_dec_full = 80.0 * (look.ray_length / 100.0).powi(2) / (ref_width_full * ref_width_full);
    let r0_full = (look.holdout_radius / 100.0) * ref_width_full;
    let src_thresh = look.source_threshold / 200.0;
    let light_thresh = look.light_threshold * 0.02;

    // Calibrated procedural 3D ridged noise parameters in full-resolution pixel space.
    let width_scale = ref_width_full / 512.0;
    let cell_full = (0.44 * look.texture_scale * width_scale).max(0.5);
    let inv_cell_full = 1.0 / cell_full;
    let tex_rad_full = (look.texture_radius / 100.0) * ref_width_full;
    let tex_fall_full = (look.texture_falloff / 100.0) * ref_width_full;
    let inv_fall_full = 1.0 / tex_fall_full.max(1e-4);
    let flow_rad = look.texture_flow_dir_deg.to_radians();
    let flow_speed_full = look.texture_flow_rate * (22.0 / 35.0) * width_scale;
    // AE clockwise angle from -Y: 0 deg -> (0, -1), 90 deg -> (+1, 0).
    let shift_x_full = flow_rad.sin() * flow_speed_full * look.time_sec;
    let shift_y_full = -flow_rad.cos() * flow_speed_full * look.time_sec;
    let tex_z = (look.texture_morph_start + look.texture_morph_rate * look.time_sec) * 0.084 + 0.37;

    let (stops, stop_count) = pack_stops(&look.colors, &look.color_on);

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
        .u32(64, look.color_mode)
        .u32(68, look.light_from)
        .u32(72, look.apply_mode)
        .u32(76, flags)
        .f32s(
            80,
            &[
                source[0] as f32,
                source[1] as f32,
                ref_width_full as f32,
                scale as f32,
            ],
        )
        .f32s(
            96,
            &[
                plan.theta_start as f32,
                plan.theta_step as f32,
                plan.r_stride as f32,
                w0 as f32,
            ],
        )
        .f32s(
            112,
            &[
                c_dec_full as f32,
                r0_full as f32,
                src_thresh as f32,
                light_thresh as f32,
            ],
        )
        .f32s(
            128,
            &[
                (look.intensity / 100.0) as f32,
                look.source_opacity as f32,
                look.light_opacity as f32,
                look.mix_original as f32,
            ],
        )
        .f32s(
            144,
            &[
                (2.5 * look.texture_amount / 100.0) as f32,
                inv_cell_full as f32,
                tex_rad_full as f32,
                inv_fall_full as f32,
            ],
        )
        .f32s(
            160,
            &[
                shift_x_full as f32,
                shift_y_full as f32,
                tex_z as f32,
                (look.black_point / 100.0) as f32,
            ],
        )
        .f32s(
            176,
            &[
                (look.white_point / 100.0) as f32,
                (look.squeeze / 100.0) as f32,
                (look.gradient_offset / 100.0) as f32,
                stop_count as f32,
            ],
        )
        .f32s(192, &stops[0])
        .f32s(208, &stops[1])
        .f32s(224, &stops[2])
        .f32s(240, &stops[3])
        .f32s(256, &stops[4])
        .f32s(272, &stops[5]);
    let offset = gpu::push_uniform(&rt, &w);

    let resources = [
        Resource::Uniform,
        Resource::View(&input.view),
        Resource::LinearSampler,
        Resource::View(&out.view),
        Resource::Buffer(&polar_buf),
    ];

    if has_rays {
        let entry = if image_color {
            "sweep_rgba"
        } else {
            "sweep_scalar"
        };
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
        let scale = params.scale.max(1e-4);
        let ref_width_full = if !params.layer_bounds.is_empty() {
            f64::from(params.layer_bounds.width()).max(1.0)
        } else {
            (f64::from(input.rect.union(&output_roi).width()) / scale).max(1.0)
        };
        in_texel_space(target, params, input, output_roi, |target, input, roi| {
            render_rays(target, &look, scale, ref_width_full, input, roi)
        })
    }
}

impl Effect for Rays {
    fn def(&self) -> &EffectDef {
        &self.def
    }

    fn varies_with_time(&self, params: &EffectParams<'_>) -> bool {
        self.is_time_varying(params)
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
        if look.texture_mode == 1 {
            // Texture Mode = View does not read rays from Light Source.
            return output_roi;
        }
        if look.ray_length <= 0.0 && look.texture_mode == 2 {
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

impl Effect for BccRaysTextured {
    fn def(&self) -> &EffectDef {
        &self.0.def
    }

    fn varies_with_time(&self, params: &EffectParams<'_>) -> bool {
        self.0.varies_with_time(params)
    }

    fn output_bounds(&self, params: &EffectParams<'_>, input: IRect) -> IRect {
        self.0.output_bounds(params, input)
    }

    fn input_roi(&self, params: &EffectParams<'_>, output_roi: IRect) -> IRect {
        self.0.input_roi(params, output_roi)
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

impl TargetEffect for BccRaysTextured {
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

    fn test_path() -> bae_model::PrimPath {
        "/comp/layers/l1/effects/e1".parse().unwrap()
    }

    #[test]
    fn polar_plan_bounds_offscreen_source_cleanly() {
        let roi = IRect::new(0, 0, 1920, 1080);
        let plan = plan_polar([-10000.0, 540.0], roi, roi, false, 128 * 1024 * 1024);
        assert!(!plan.full_circle);
        assert!(plan.r_steps <= 2500);
        assert!(plan.n_theta <= MAX_THETA);
        assert!(plan.r_start <= plan.r_store_start);
        assert!(plan.buffer_bytes <= 128 * 1024 * 1024);
    }

    #[test]
    fn stand_in_resolves_textured_rays_with_color_expressions_and_rejects_fallbacks() {
        let def = controls::tests::bcc_rays_plugin();
        let fx = BccRaysTextured::of(&def).expect("stand-in");

        let ok = RenderEffect {
            path: test_path(),
            effect: "BCC3Rays Textured".into(),
            enabled: true,
            params: vec![
                (6160385, Value::Vec2([1085.3, 1077.4])),
                (6160387, Value::Float(106.0)),
                (6160395, Value::Float(30.0)),
                (6160527, Value::Float(45.0)),
                (6160528, Value::Float(25.0)),
                (6488067, Value::Color([0.063, 0.063, 0.063, 1.0])),
            ],
        };
        // Simulate LSColorBinding expressions on Color 1..6: callback only receives `deciding` ids.
        let resolved = fx.resolve_alias_by_keys(&ok, &mut |ids| {
            for color_id in [6488067, 6492163, 6496259, 6500355, 6504451, 6508547] {
                assert!(!ids.contains(&color_id));
            }
            Vec::new()
        });
        assert_eq!(resolved.as_ref().map(|(_, r)| r.effect.as_str()), Some(ID));

        let with_pc = RenderEffect {
            path: test_path(),
            effect: "BCC3Rays Textured".into(),
            enabled: true,
            params: vec![(11010055, Value::Int(2))],
        };
        assert!(
            fx.resolve_alias_by_keys(&with_pc, &mut |_| Vec::new())
                .is_none()
        );
    }

    #[test]
    fn varies_with_time_tracks_texture_mode_and_rates() {
        let def = controls::tests::bcc_rays_plugin();
        let fx = BccRaysTextured::of(&def).expect("stand-in");

        let mk = |params: Vec<(u32, Value)>| RenderEffect {
            path: test_path(),
            effect: ID.into(),
            enabled: true,
            params,
        };

        // Default: Texture Mode = On, Flow Rate = 35, Morph Rate = 25 -> varies.
        let r_on = mk(vec![]);
        assert!(fx.varies_with_time(&EffectParams::new(&r_on)));

        // Texture Mode = Off (3) -> static.
        let r_off = mk(vec![(6160553, Value::Int(3))]);
        assert!(!fx.varies_with_time(&EffectParams::new(&r_off)));

        // Texture Mode = On with Flow Rate == 0 and Morph Rate == 0 -> static.
        let r_still = mk(vec![
            (6160553, Value::Int(1)),
            (6160529, Value::Float(0.0)),
            (6160532, Value::Float(0.0)),
        ]);
        assert!(!fx.varies_with_time(&EffectParams::new(&r_still)));

        // Texture Mode = On with Flow Rate > 0 and Morph Rate == 0 -> varies.
        let r_flow = mk(vec![
            (6160553, Value::Int(1)),
            (6160529, Value::Float(35.0)),
            (6160532, Value::Float(0.0)),
        ]);
        assert!(fx.varies_with_time(&EffectParams::new(&r_flow)));

        // Texture Mode = View (2) with zero flow & morph -> static; with morph > 0 -> varies.
        let r_view_still = mk(vec![
            (6160553, Value::Int(2)),
            (6160529, Value::Float(0.0)),
            (6160532, Value::Float(0.0)),
        ]);
        assert!(!fx.varies_with_time(&EffectParams::new(&r_view_still)));
        let r_view_morph = mk(vec![
            (6160553, Value::Int(2)),
            (6160529, Value::Float(0.0)),
            (6160532, Value::Float(25.0)),
        ]);
        assert!(fx.varies_with_time(&EffectParams::new(&r_view_morph)));
    }

    #[test]
    fn wgsl_prewarms_for_f16_and_f32() {
        let Ok(gpu) = bae_gpu::GpuContext::new_headless(Default::default()) else {
            return;
        };
        let rt = gpu::runtime(&gpu);
        prewarm(&rt, wgpu::TextureFormat::Rgba16Float).expect("prewarm f16");
        prewarm(&rt, wgpu::TextureFormat::Rgba32Float).expect("prewarm f32");
    }

    fn upload_rgba32f(gpu: &bae_gpu::GpuContext, w: u32, h: u32, data: &[f32]) -> GpuImage {
        let tex = gpu.device().create_texture(&wgpu::TextureDescriptor {
            label: Some("bcc_rays_test_in"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: crate::IMAGE_USAGE,
            view_formats: &[],
        });
        let bytes: Vec<u8> = data.iter().flat_map(|v| v.to_le_bytes()).collect();
        bae_gpu::transfer::upload_texture(
            gpu,
            &tex,
            bae_gpu::transfer::TextureRegion::full(&tex),
            &bytes,
        )
        .unwrap();
        crate::Standalone::image(
            tex,
            IRect::new(0, 0, w as i32, h as i32),
            ImageAlpha::Premultiplied,
        )
    }

    fn readback_rgba32f(gpu: &bae_gpu::GpuContext, img: &GpuImage) -> Vec<f32> {
        let data = bae_gpu::transfer::read_texture(gpu, &img.texture).unwrap();
        let w = data.width as usize;
        let h = data.height as usize;
        let mut out = vec![0.0f32; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let px = data.pixel(x as u32, y as u32);
                let base = (y * w + x) * 4;
                for c in 0..4 {
                    out[base + c] = f32::from_le_bytes(px[4 * c..4 * c + 4].try_into().unwrap());
                }
            }
        }
        out
    }

    fn make_bar_plate(w: u32, h: u32) -> Vec<f32> {
        let mut data = vec![0.0f32; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let u = (x as f32 + 0.5) / w as f32;
                let v = (y as f32 + 0.5) / h as f32;
                let in_bar = (0.25..=0.75).contains(&u) && (0.20..=0.30).contains(&v);
                if in_bar {
                    let idx = ((y * w + x) * 4) as usize;
                    data[idx] = 1.0;
                    data[idx + 1] = 1.0;
                    data[idx + 2] = 1.0;
                    data[idx + 3] = 1.0;
                }
            }
        }
        data
    }

    fn run_gpu_render(
        gpu: &Arc<bae_gpu::GpuContext>,
        fx: &BccRaysTextured,
        effect: &RenderEffect,
        in_size: [u32; 2],
        in_data: &[f32],
        layer_bounds: IRect,
        roi: IRect,
    ) -> Vec<f32> {
        let scale = f64::from(in_size[0]) / f64::from(layer_bounds.width());
        let mut input = upload_rgba32f(gpu, in_size[0], in_size[1], in_data);
        input.rect = layer_bounds;
        input.pixel_scale = 1.0 / scale;
        let mut params = EffectParams::new(effect);
        params.layer_bounds = layer_bounds;
        params.scale = scale;
        params.float = true;
        let mut target = crate::Standalone::new(gpu.clone(), wgpu::TextureFormat::Rgba32Float);
        let out = fx
            .encode(&mut target, &params, &input, roi)
            .expect("render");
        target.finish().expect("finish");
        readback_rgba32f(gpu, &out)
    }

    #[test]
    fn scale_and_cropped_roi_invariance_on_gpu() {
        let Ok(gpu) = bae_gpu::GpuContext::new_headless(Default::default()) else {
            return;
        };
        let def = controls::tests::bcc_rays_plugin();
        let fx = BccRaysTextured::of(&def).expect("stand-in");

        let effect = RenderEffect {
            path: test_path(),
            effect: ID.into(),
            enabled: true,
            params: vec![
                (6160385, Value::Vec2([128.0, 128.0])),
                (6160387, Value::Float(106.0)),
                (6160395, Value::Float(30.0)),
                (6160527, Value::Float(45.0)),
                (6160528, Value::Float(25.0)),
                (6160553, Value::Int(1)), // Texture Mode = On
            ],
        };
        let bounds = IRect::new(0, 0, 256, 256);
        let plate_full = make_bar_plate(256, 256);
        let full = run_gpu_render(&gpu, &fx, &effect, [256, 256], &plate_full, bounds, bounds);

        // Cropped ROI must match the full render sub-rectangle closely.
        let crop = IRect::new(48, 16, 208, 144);
        let cropped = run_gpu_render(&gpu, &fx, &effect, [256, 256], &plate_full, bounds, crop);
        let mut crop_diff = 0.0f64;
        let cw = crop.width() as usize;
        let ch = crop.height() as usize;
        for y in 0..ch {
            for x in 0..cw {
                let ci = (y * cw + x) * 4;
                let fi = ((y + crop.y0 as usize) * 256 + (x + crop.x0 as usize)) * 4;
                for c in 0..4 {
                    crop_diff += f64::from((cropped[ci + c] - full[fi + c]).abs()) * 255.0;
                }
            }
        }
        let crop_mean = crop_diff / (cw * ch * 4) as f64;
        assert!(
            crop_mean < 0.25,
            "cropped ROI diverged from full render: mean={crop_mean:.3}/255"
        );

        // Half resolution (scale = 0.5) must match 2x2 downsampled full resolution.
        let plate_half = make_bar_plate(128, 128);
        let half_roi = IRect::new(0, 0, 128, 128);
        let half = run_gpu_render(
            &gpu,
            &fx,
            &effect,
            [128, 128],
            &plate_half,
            bounds,
            half_roi,
        );
        let mut scale_diff = 0.0f64;
        for y in 0..128usize {
            for x in 0..128usize {
                let hi = (y * 128 + x) * 4;
                for c in 0..4 {
                    let avg = 0.25
                        * (full[((2 * y) * 256 + 2 * x) * 4 + c]
                            + full[((2 * y) * 256 + 2 * x + 1) * 4 + c]
                            + full[((2 * y + 1) * 256 + 2 * x) * 4 + c]
                            + full[((2 * y + 1) * 256 + 2 * x + 1) * 4 + c]);
                    scale_diff += f64::from((half[hi + c] - avg).abs()) * 255.0;
                }
            }
        }
        let half_mean = scale_diff / (128 * 128 * 4) as f64;
        assert!(
            half_mean < 3.0,
            "half-resolution render diverged from full render: mean={half_mean:.3}/255"
        );

        // Quarter resolution (scale = 0.25) must also stay invariant.
        let plate_qtr = make_bar_plate(64, 64);
        let qtr_roi = IRect::new(0, 0, 64, 64);
        let qtr = run_gpu_render(&gpu, &fx, &effect, [64, 64], &plate_qtr, bounds, qtr_roi);
        let mut qtr_diff = 0.0f64;
        for y in 0..64usize {
            for x in 0..64usize {
                let qi = (y * 64 + x) * 4;
                for c in 0..4 {
                    let mut avg = 0.0f32;
                    for dy in 0..4 {
                        for dx in 0..4 {
                            avg += full[((4 * y + dy) * 256 + (4 * x + dx)) * 4 + c];
                        }
                    }
                    avg /= 16.0;
                    qtr_diff += f64::from((qtr[qi + c] - avg).abs()) * 255.0;
                }
            }
        }
        let qtr_mean = qtr_diff / (64 * 64 * 4) as f64;
        assert!(
            qtr_mean < 4.5,
            "quarter-resolution render diverged from full render: mean={qtr_mean:.3}/255"
        );
    }
}
