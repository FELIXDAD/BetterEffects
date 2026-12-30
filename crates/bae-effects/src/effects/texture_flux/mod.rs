//! Procedural liquid/bubble flux texture BAE draws for Sapphire `S_TextureFlux`
//! where it is installed: a clean-room single-pass GPU implementation calibrated
//! against `S_TextureFlux`'s public controls (`docs/effects/texture-flux.md` has
//! the statistical and visual comparisons).
//!
//! What the plug-in does and this does not (Layer/Path/Mocha masks, `Show Mocha Only`,
//! `Filter`, non-Normal `Input Opacity`, non-unit `Bg Brightness` in blend modes,
//! and unknown non-default controls) is checked in [`controls`]: an effect that uses
//! any of it falls back to the plug-in from its first frame to its last.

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

/// Registry identifier for BAE's clean-room `S_TextureFlux` stand-in.
pub use bae_render::effect::TEXTURE_FLUX_ID as ID;

const WGSL: bae_gpu::Wgsl = crate::wgsl!("texture_flux.wgsl");
const UNIFORM: u32 = 224;

// Clean-room calibration constants aligned against the 71-case offline reference pack.
const LATTICE_PER_FREQ: f64 = 3.85;
const BASE_MEAN: f32 = 0.432;
const OCT0_STD: f32 = 0.194;
const OCT_DECAY: f64 = 0.56;
const SIGMA_B: f64 = 0.577_350_269; // 1 / sqrt(3), cubic B-spline width
const SIGMA_W_REF: f64 = 0.65;
const WARP_STRENGTH: f64 = 1.18;
const WARP_SOFT_CAP: f32 = 0.52;

/// Sapphire `S_TextureFlux` as BAE draws it: in the registry ([`ID`]) for no plug-in,
/// and for an installed one ([`Effect::stand_in`]) with its controls.
#[derive(Debug)]
pub struct TextureFlux(Arc<Flux>);

#[derive(Debug)]
struct Flux {
    def: EffectDef,
    controls: Option<Controls>,
}

impl Default for TextureFlux {
    fn default() -> Self {
        Self::with(None)
    }
}

impl TextureFlux {
    fn with(controls: Option<Controls>) -> Self {
        let def = EffectDef {
            match_name: ID.to_owned(),
            name: "TextureFlux".to_owned(),
            category: String::new(),
            plugin: None,
            params: Vec::new(),
            thread_safe: true,
            gpu: true,
        };
        Self(Arc::new(Flux { def, controls }))
    }

    /// Stand-in for an installed Sapphire `S_TextureFlux` effect definition.
    pub fn of(plugin: &EffectDef) -> Option<Self> {
        Some(Self::with(Some(Controls::of(plugin)?)))
    }
}

#[derive(Clone, Copy, Debug)]
struct Look {
    frequency: f64,
    frequency_rel_x: f64,
    octaves: u32,
    seed: f64,
    shift_xy: [f64; 2],
    bubble_amount: f64,
    bubble_smooth: f64,
    rotate_warp_dir: f64,
    morph_speed: f64,
    morph_x: f64,
    morph_y: f64,
    brightness1: f64,
    color1: [f32; 3],
    color0: [f32; 3],
    offset0: f64,
    combine: u32,
    output_opacity: u32,
    time_sec: f64,
    store: Store,
}

impl Flux {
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
        let default_shift = if params.layer_bounds.is_empty() {
            [0.0, 0.0]
        } else {
            let b = params.layer_bounds;
            [f64::from(b.x0 + b.x1) * 0.5, f64::from(b.y0 + b.y1) * 0.5]
        };
        let shift_xy = match value(C::ShiftXy) {
            Some(Value::Vec2([x, y])) => [*x, *y],
            Some(Value::Vec3([x, y, _])) => [*x, *y],
            _ => default_shift,
        };
        Look {
            frequency: number(C::Frequency, 4.0).max(0.01),
            frequency_rel_x: number(C::FrequencyRelX, 1.0).max(0.01),
            octaves: (number(C::Octaves, 2.0).round() as i64).clamp(1, 10) as u32,
            seed: number(C::Seed, 0.234),
            shift_xy,
            bubble_amount: number(C::BubbleAmount, 1.0),
            bubble_smooth: number(C::BubbleSmooth, 60.0).max(3.84),
            rotate_warp_dir: number(C::RotateWarpDir, 0.0),
            morph_speed: number(C::MorphSpeed, 0.3),
            morph_x: number(C::MorphX, 0.0),
            morph_y: number(C::MorphY, 1.0),
            brightness1: number(C::Brightness1, 1.0).max(0.0),
            color1: color(C::Color1, [1.0, 1.0, 1.0]),
            color0: color(C::Color0, [0.0, 30.0 / 255.0, 38.0 / 255.0]),
            offset0: number(C::Offset0, 0.0),
            combine: choice(C::Combine, 1),
            output_opacity: choice(C::OutputOpacity, 2),
            time_sec: params.time.as_seconds(),
            store: params.store(),
        }
    }

    fn output_opacity_for_instance(&self, instance: &RenderEffect) -> u32 {
        let Some(controls) = self.controls.as_ref() else {
            return 2;
        };
        controls
            .choice(Control::OutputOpacity, |id| instance.param(id))
            .unwrap_or(2) as u32
    }
}

struct Pass<'a> {
    rt: &'a Runtime,
    format: wgpu::TextureFormat,
}

impl Pass<'_> {
    fn kernel(&self) -> Result<Arc<Kernel>, RenderError> {
        let key = KernelKey {
            owner: Arc::from(ID),
            entry: Arc::from("main"),
            variant: gpu::format_key(self.format),
        };
        self.rt.kernel(&key, || {
            let format = crate::blur::format_name(self.format)?;
            Ok(KernelSource {
                label: ID,
                wgsl: [crate::common::STORED, WGSL]
                    .concat()
                    .replace("WORKING_FORMAT", format),
                entry: "main",
                bindings: vec![
                    (0, Binding::Uniform(UNIFORM)),
                    (1, Binding::Texture),
                    (2, Binding::Storage(self.format)),
                ],
                workgroup: [8, 8, 1],
            })
        })
    }
}

/// Compiles the `S_TextureFlux` pass ahead of its first use.
#[allow(dead_code)] // Wired into project warmup when integrated into module/catalog.
pub(crate) fn prewarm(rt: &Runtime, format: wgpu::TextureFormat) -> Result<(), RenderError> {
    Pass { rt, format }.kernel()?;
    Ok(())
}

fn render_flux(
    target: &mut dyn EffectTarget,
    look: &Look,
    params: &EffectParams<'_>,
    input: &GpuImage,
    roi: IRect,
) -> Result<GpuImage, RenderError> {
    let rt = gpu::runtime(target.gpu());
    let kernel = Pass {
        rt: &rt,
        format: target.format(),
    }
    .kernel()?;
    let out = target.allocate(roi, 1.0)?;

    let scale = params.scale.max(1e-6);
    let layer_box = if params.layer_bounds.is_empty() {
        input.rect.union(&roi)
    } else {
        image_grid::layer_rect(params)
    };
    let layer_w_texels = if params.layer_bounds.is_empty() {
        f64::from(layer_box.width().max(1))
    } else {
        f64::from(params.layer_bounds.width().max(1)) * scale
    };
    let shift_texels = if params.layer_bounds.is_empty() && look.shift_xy == [0.0, 0.0] {
        [
            f64::from(layer_box.x0 + layer_box.x1) * 0.5,
            f64::from(layer_box.y0 + layer_box.y1) * 0.5,
        ]
    } else {
        [look.shift_xy[0] * scale, look.shift_xy[1] * scale]
    };

    let seed_int = (look.seed * 100_000.0).floor() as i64 as u32;
    let seed_a = seed_int ^ 0x1a2b_3c4d;
    let seed_b = seed_int ^ 0x5e6f_7a8b;

    let sx = look.frequency * look.frequency_rel_x * LATTICE_PER_FREQ;
    let sy = look.frequency * LATTICE_PER_FREQ;
    let drift_x = look.morph_x * look.morph_speed * look.time_sec * sx;
    let drift_y = look.morph_y * look.morph_speed * look.time_sec * sy;

    let sm_ratio = look.bubble_smooth / 60.0;
    let rel_pow = look.frequency_rel_x.powf(0.42);
    let sigma_w_y = SIGMA_W_REF * sm_ratio;
    let sigma_w_x = SIGMA_W_REF * sm_ratio * rel_pow;

    let true_sig_y = SIGMA_B.hypot(sigma_w_y);
    let true_sig_x = SIGMA_B.hypot(sigma_w_x);
    let kern_sig_y = true_sig_y.min(1.20);
    let kern_sig_x = true_sig_x.min(1.20);
    let atten_x = (kern_sig_x / true_sig_x).powf(1.5) * (kern_sig_y / true_sig_y).powf(0.5);
    let atten_y = (kern_sig_x / true_sig_x).powf(0.5) * (kern_sig_y / true_sig_y).powf(1.5);

    let mut oct_w = [0.0_f32; 8];
    let mut warp_octaves = 0u32;
    let max_warp_oct = look.octaves.min(8);
    for o in 0..max_warp_oct {
        let fm = f64::from(1u32 << o);
        let w = if o == 0 {
            1.0
        } else {
            let s_eff = sigma_w_x.hypot(sigma_w_y) * std::f64::consts::FRAC_1_SQRT_2 * fm;
            OCT_DECAY.powi(o as i32) * (-0.5 * s_eff * s_eff * 3.0).exp()
        };
        oct_w[o as usize] = w as f32;
        if w >= 0.03 {
            warp_octaves = o + 1;
        }
    }

    let max_atten = atten_x.max(atten_y);
    let do_warp = look.bubble_amount.abs() > 1e-6 && max_atten > 1e-4 && warp_octaves > 0;
    let eff_amt = look.bubble_amount / (1.0 + 0.18 * look.bubble_amount.abs());
    let total_k = -WARP_STRENGTH * eff_amt;
    let gentle_warp = do_warp && max_atten * look.bubble_amount.abs() < 0.08;
    let warp_steps = if !do_warp {
        0u32
    } else if gentle_warp {
        1u32
    } else {
        ((3.0 * look.bubble_amount.abs().max(1.0)).ceil() as u32).clamp(3, 8)
    };
    let warp_flags = u32::from(gentle_warp);
    let dt = if warp_steps > 0 {
        total_k / f64::from(warp_steps)
    } else {
        0.0
    };
    let (rot_sin, rot_cos) = (-look.rotate_warp_dir).to_radians().sin_cos();

    let rect = |r: IRect| [r.x0, r.y0, r.width() as i32, r.height() as i32];
    let c1_scaled = [
        look.color1[0] * look.brightness1 as f32,
        look.color1[1] * look.brightness1 as f32,
        look.color1[2] * look.brightness1 as f32,
    ];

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
        .u32(48, look.combine)
        .u32(52, look.output_opacity)
        .u32(56, look.octaves)
        .u32(60, warp_steps)
        .u32(64, seed_a)
        .u32(68, seed_b)
        .u32(72, warp_octaves)
        .u32(76, warp_flags)
        .f32s(
            80,
            &[
                shift_texels[0] as f32,
                shift_texels[1] as f32,
                (1.0 / layer_w_texels) as f32,
                params.layer_pixel_aspect.max(1e-4) as f32,
            ],
        )
        .f32s(96, &[sx as f32, sy as f32, drift_x as f32, drift_y as f32])
        .f32s(
            112,
            &[
                kern_sig_x as f32,
                kern_sig_y as f32,
                atten_x as f32,
                atten_y as f32,
            ],
        )
        .f32s(
            128,
            &[rot_cos as f32, rot_sin as f32, dt as f32, WARP_SOFT_CAP],
        )
        .f32s(
            144,
            &[
                look.color0[0],
                look.color0[1],
                look.color0[2],
                look.offset0 as f32,
            ],
        )
        .f32s(160, &[c1_scaled[0], c1_scaled[1], c1_scaled[2], BASE_MEAN])
        .f32s(
            176,
            &[
                OCT0_STD,
                OCT_DECAY as f32,
                sigma_w_x as f32,
                sigma_w_y as f32,
            ],
        )
        .f32s(192, &oct_w[0..4])
        .f32s(208, &oct_w[4..8]);

    let offset = gpu::push_uniform(&rt, &w);
    let resources = [
        Resource::Uniform,
        Resource::View(&input.view),
        Resource::View(&out.view),
    ];
    let group = rt.bind_group(&kernel, &resources);
    gpu::dispatch(
        target.compute_pass(),
        &kernel,
        &group,
        &[offset],
        roi.size(),
    );
    Ok(out)
}

impl TargetEffect for Flux {
    fn encode(
        &self,
        target: &mut dyn EffectTarget,
        params: &EffectParams<'_>,
        input: &GpuImage,
        output_roi: IRect,
    ) -> Result<GpuImage, RenderError> {
        let look = self.look(params);
        in_texel_space(target, params, input, output_roi, |target, input, roi| {
            render_flux(target, &look, params, input, roi)
        })
    }
}

impl Effect for Flux {
    fn def(&self) -> &EffectDef {
        &self.def
    }

    fn same_in_parts(&self) -> bool {
        true
    }

    fn filters_transformed_vectors(&self, instance: &RenderEffect) -> bool {
        // Only Copy From Input preserves transparency outside text/shape ink.
        self.output_opacity_for_instance(instance) == 2
    }

    fn keeps_opaque(&self, _instance: &RenderEffect) -> bool {
        true
    }

    fn varies_with_time(&self, params: &EffectParams<'_>) -> bool {
        let look = self.look(params);
        look.morph_speed.abs() > 1e-6 && (look.morph_x.abs() > 1e-6 || look.morph_y.abs() > 1e-6)
    }

    fn output_bounds(&self, params: &EffectParams<'_>, input: IRect) -> IRect {
        if input.is_empty() {
            return input;
        }
        let look = self.look(params);
        if look.output_opacity == 1 && !params.layer_bounds.is_empty() {
            return input.union(&image_grid::layer_rect(params));
        }
        input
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

impl Effect for TextureFlux {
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

impl TargetEffect for TextureFlux {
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

    fn make_rgba32f_image(
        gpu: &Arc<bae_gpu::GpuContext>,
        rect: IRect,
        tex_size: [u32; 2],
        pixel_scale: f64,
        pixels: &[[f32; 4]],
    ) -> GpuImage {
        let [w, h] = tex_size;
        let tex = gpu.device().create_texture(&wgpu::TextureDescriptor {
            label: Some("test.texture_flux.in"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: crate::target::IMAGE_USAGE,
            view_formats: &[],
        });
        let bytes: Vec<u8> = pixels
            .iter()
            .flat_map(|p| p.iter().flat_map(|f| f.to_le_bytes()))
            .collect();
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
        let mut img = Standalone::image(tex, rect, ImageAlpha::Premultiplied);
        img.pixel_scale = pixel_scale;
        img
    }

    fn readback_rgba32f(gpu: &Arc<bae_gpu::GpuContext>, img: &GpuImage) -> Vec<[f32; 4]> {
        let [w, h] = img.texel_size();
        let bytes_per_row = (w * 16).div_ceil(256) * 256;
        let buf = gpu.device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("test.texture_flux.readback"),
            size: u64::from(bytes_per_row) * u64::from(h),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = gpu
            .device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        enc.copy_texture_to_buffer(
            img.texture.as_image_copy(),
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
        gpu.wait_idle().expect("gpu idle");
        rx.recv().unwrap().expect("map readback");
        let data = slice.get_mapped_range().expect("mapped range");
        let mut out = Vec::with_capacity((w * h) as usize);
        for y in 0..h {
            let row_start = (y * bytes_per_row) as usize;
            for x in 0..w {
                let off = row_start + (x * 16) as usize;
                let r = f32::from_le_bytes(data[off..off + 4].try_into().unwrap());
                let g = f32::from_le_bytes(data[off + 4..off + 8].try_into().unwrap());
                let b = f32::from_le_bytes(data[off + 8..off + 12].try_into().unwrap());
                let a = f32::from_le_bytes(data[off + 12..off + 16].try_into().unwrap());
                out.push([r, g, b, a]);
            }
        }
        drop(data);
        buf.unmap();
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn render_on_gpu(
        gpu: &Arc<bae_gpu::GpuContext>,
        flux: &TextureFlux,
        instance: &RenderEffect,
        layer_bounds: IRect,
        scale: f64,
        time_sec: f64,
        float_store: bool,
        in_pixels: &[[f32; 4]],
        in_rect: IRect,
        in_tex_size: [u32; 2],
        out_roi: IRect,
    ) -> Vec<[f32; 4]> {
        let mut target = Standalone::new(gpu.clone(), wgpu::TextureFormat::Rgba32Float);
        let input = make_rgba32f_image(gpu, in_rect, in_tex_size, 1.0 / scale, in_pixels);
        let mut ep = EffectParams::new(instance);
        ep.layer_bounds = layer_bounds;
        ep.scale = scale;
        ep.time = bae_model::Time::from_seconds(time_sec);
        ep.float = float_store;
        ep.whole = !float_store;
        let out = target
            .render(flux, &ep, &input, out_roi)
            .expect("render texture_flux");
        target.finish().expect("finish");
        readback_rgba32f(gpu, &out)
    }

    #[test]
    fn stand_in_resolves_bikeriders_with_color_expressions_and_rejects_filter() {
        let def = controls::tests::texture_flux_plugin();
        let flux = TextureFlux::of(&def).expect("stand-in");
        let path: bae_model::PrimPath = "/comp/layers/l1/effects/e1".parse().unwrap();
        let ok = RenderEffect {
            path: path.clone(),
            effect: "S_TextureFlux".into(),
            enabled: true,
            params: vec![
                (50, Value::Float(2.0)),
                (51, Value::Float(2.0)),
                (56, Value::Float(500.0)),
                (58, Value::Float(0.5)),
                (63, Value::Color([0.1, 0.3, 0.9, 1.0])),
            ],
        };
        let resolved = flux.resolve_alias_by_keys(&ok, &mut |ids| {
            // Color0 (63) and Color1 (62) are never requested as deciding keys.
            assert!(!ids.contains(&62) && !ids.contains(&63));
            Vec::new()
        });
        assert_eq!(resolved.as_ref().map(|(_, r)| r.effect.as_str()), Some(ID));

        let filtered = RenderEffect {
            path,
            effect: "S_TextureFlux".into(),
            enabled: true,
            params: vec![(65, Value::Bool(true))],
        };
        assert!(
            flux.resolve_alias_by_keys(&filtered, &mut |_| Vec::new())
                .is_none()
        );
    }

    #[test]
    fn varies_with_time_tracks_morph_velocity() {
        let def = controls::tests::texture_flux_plugin();
        let flux = TextureFlux::of(&def).expect("stand-in");
        let path: bae_model::PrimPath = "/comp/layers/l1/effects/e1".parse().unwrap();

        let moving = RenderEffect {
            path: path.clone(),
            effect: ID.into(),
            enabled: true,
            params: vec![(58, Value::Float(0.5)), (60, Value::Float(1.0))],
        };
        assert!(flux.0.varies_with_time(&EffectParams::new(&moving)));

        let paused = RenderEffect {
            path: path.clone(),
            effect: ID.into(),
            enabled: true,
            params: vec![(58, Value::Float(0.0))],
        };
        assert!(!flux.0.varies_with_time(&EffectParams::new(&paused)));

        let zero_dir = RenderEffect {
            path,
            effect: ID.into(),
            enabled: true,
            params: vec![
                (58, Value::Float(0.5)),
                (59, Value::Float(0.0)),
                (60, Value::Float(0.0)),
            ],
        };
        assert!(!flux.0.varies_with_time(&EffectParams::new(&zero_dir)));
    }

    #[test]
    fn wgsl_compiles_and_prewarms() {
        let Ok(gpu) = bae_gpu::GpuContext::new_headless(Default::default()) else {
            return;
        };
        let rt = gpu::runtime(&gpu);
        prewarm(&rt, wgpu::TextureFormat::Rgba16Float).expect("prewarm rgba16f");
        prewarm(&rt, wgpu::TextureFormat::Rgba32Float).expect("prewarm rgba32f");
    }

    #[test]
    fn gpu_scale_invariance_shift_crop_combine_and_32f_undershoot() {
        let Ok(gpu) = bae_gpu::GpuContext::new_headless(Default::default()) else {
            return;
        };
        let def = controls::tests::texture_flux_plugin();
        let flux = TextureFlux::of(&def).expect("stand-in");
        let path: bae_model::PrimPath = "/comp/layers/l1/effects/e1".parse().unwrap();
        let layer = IRect::new(0, 0, 256, 256);

        // 1. Scale invariance: full (256x256, scale=1.0) vs half (128x128, scale=0.5)
        //    vs quarter (64x64, scale=0.25) should sample the same spatial field.
        let inst = RenderEffect {
            path: path.clone(),
            effect: ID.into(),
            enabled: true,
            params: vec![
                (50, Value::Float(4.0)),
                (55, Value::Float(1.0)),
                (56, Value::Float(60.0)),
                (62, Value::Color([1.0, 1.0, 1.0, 1.0])),
                (63, Value::Color([0.0, 0.0, 0.0, 1.0])),
            ],
        };
        let full_in = vec![[1.0_f32; 4]; 256 * 256];
        let full = render_on_gpu(
            &gpu,
            &flux,
            &inst,
            layer,
            1.0,
            0.0,
            true,
            &full_in,
            layer,
            [256, 256],
            layer,
        );

        let half_rect = IRect::new(0, 0, 128, 128);
        let half_in = vec![[1.0_f32; 4]; 128 * 128];
        let half = render_on_gpu(
            &gpu,
            &flux,
            &inst,
            layer,
            0.5,
            0.0,
            true,
            &half_in,
            layer,
            [128, 128],
            half_rect,
        );

        let qtr_rect = IRect::new(0, 0, 64, 64);
        let qtr_in = vec![[1.0_f32; 4]; 64 * 64];
        let qtr = render_on_gpu(
            &gpu,
            &flux,
            &inst,
            layer,
            0.25,
            0.0,
            true,
            &qtr_in,
            layer,
            [64, 64],
            qtr_rect,
        );

        // Average each 2x2 full block and compare against half; average 4x4 against quarter.
        let mut diff_half = 0.0_f64;
        for y in 0..128 {
            for x in 0..128 {
                let avg = 0.25
                    * (full[(2 * y) * 256 + (2 * x)][0]
                        + full[(2 * y) * 256 + (2 * x + 1)][0]
                        + full[(2 * y + 1) * 256 + (2 * x)][0]
                        + full[(2 * y + 1) * 256 + (2 * x + 1)][0]);
                diff_half += f64::from((avg - half[y * 128 + x][0]).abs());
            }
        }
        diff_half /= f64::from(128 * 128);
        assert!(
            diff_half < 0.005,
            "half-res diverged from full-res: mae={diff_half}"
        );

        let mut diff_qtr = 0.0_f64;
        for y in 0..64 {
            for x in 0..64 {
                let mut s = 0.0_f32;
                for dy in 0..4 {
                    for dx in 0..4 {
                        s += full[(4 * y + dy) * 256 + (4 * x + dx)][0];
                    }
                }
                diff_qtr += f64::from((s / 16.0 - qtr[y * 64 + x][0]).abs());
            }
        }
        diff_qtr /= f64::from(64 * 64);
        assert!(
            diff_qtr < 0.015,
            "quarter-res diverged from full-res: mae={diff_qtr}"
        );

        // 2. 32-bit float preserves negative undershoot; 8-bit clamps to [0, 1].
        let min_32f = full.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min);
        assert!(
            min_32f < -0.05,
            "expected negative 32f undershoot, got min={min_32f}"
        );
        let full_8u = render_on_gpu(
            &gpu,
            &flux,
            &inst,
            layer,
            1.0,
            0.0,
            false,
            &full_in,
            layer,
            [256, 256],
            layer,
        );
        let min_8u = full_8u.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min);
        assert!(min_8u >= 0.0, "8u must clamp negatives, got min={min_8u}");

        // 3. Cropped ROI invariance (`same_in_parts`): cropped output matches full sub-rect.
        let crop = IRect::new(40, 60, 180, 210);
        let crop_in = vec![[1.0_f32; 4]; (140 * 150) as usize];
        let cropped = render_on_gpu(
            &gpu,
            &flux,
            &inst,
            layer,
            1.0,
            0.0,
            true,
            &crop_in,
            crop,
            [140, 150],
            crop,
        );
        let mut max_crop_err = 0.0_f32;
        for y in 0..150 {
            for x in 0..140 {
                let a = cropped[y * 140 + x][0];
                let b = full[(y + 60) * 256 + (x + 40)][0];
                max_crop_err = max_crop_err.max((a - b).abs());
            }
        }
        assert!(
            max_crop_err < 1e-6,
            "cropped ROI mismatch: max_err={max_crop_err}"
        );

        // 4. Shift XY translates the pattern cleanly by (+32, +16) pixels.
        let shifted_inst = RenderEffect {
            path: path.clone(),
            effect: ID.into(),
            enabled: true,
            params: vec![
                (50, Value::Float(4.0)),
                (54, Value::Vec2([128.0 + 32.0, 128.0 + 16.0])),
                (55, Value::Float(1.0)),
                (56, Value::Float(60.0)),
                (62, Value::Color([1.0, 1.0, 1.0, 1.0])),
                (63, Value::Color([0.0, 0.0, 0.0, 1.0])),
            ],
        };
        let shifted = render_on_gpu(
            &gpu,
            &flux,
            &shifted_inst,
            layer,
            1.0,
            0.0,
            true,
            &full_in,
            layer,
            [256, 256],
            layer,
        );
        let mut max_shift_err = 0.0_f32;
        for y in 16..256 {
            for x in 32..256 {
                let a = shifted[y * 256 + x][0];
                let b = full[(y - 16) * 256 + (x - 32)][0];
                max_shift_err = max_shift_err.max((a - b).abs());
            }
        }
        assert!(
            max_shift_err < 1e-5,
            "Shift XY translation mismatch: max_err={max_shift_err}"
        );

        // 5. Combine modes (Mult, Add, Screen, Difference, Overlay) against a colored source.
        let grad_in: Vec<[f32; 4]> = (0..256 * 256)
            .map(|i| {
                let x = (i % 256) as f32 / 255.0;
                let y = (i / 256) as f32 / 255.0;
                [x, y, 0.5, 1.0]
            })
            .collect();
        for (mode, expect_fn) in [
            (2i64, (|s: f32, t: f32| s * t) as fn(f32, f32) -> f32),
            (3, |s, t| s + t),
            (4, |s, t| {
                let tc = t.max(0.0);
                s + tc - s * tc
            }),
            (5, |s, t| (s - t).abs()),
            (6, |s, t| {
                if s < 0.5 {
                    2.0 * s * t
                } else {
                    1.0 - 2.0 * (1.0 - s) * (1.0 - t)
                }
            }),
        ] {
            let mut m_inst = inst.clone();
            m_inst.params.push((67, Value::Int(mode)));
            let out = render_on_gpu(
                &gpu,
                &flux,
                &m_inst,
                layer,
                1.0,
                0.0,
                true,
                &grad_in,
                layer,
                [256, 256],
                layer,
            );
            let mut max_e = 0.0_f32;
            for i in 0..256 * 256 {
                for c in 0..3 {
                    let pred = expect_fn(grad_in[i][c], full[i][c]);
                    max_e = max_e.max((out[i][c] - pred).abs());
                }
            }
            assert!(max_e < 1e-5, "combine mode {mode} error: max={max_e}");
        }

        // 6. Output Opacity = Copy From Input vs All Opaque on semi-transparent + zero-alpha pixels.
        let alpha_in: Vec<[f32; 4]> = (0..256 * 256)
            .map(|i| {
                let a = if i % 3 == 0 {
                    0.0
                } else if i % 3 == 1 {
                    0.5
                } else {
                    1.0
                };
                [a, a, a, a]
            })
            .collect();
        let copy_out = render_on_gpu(
            &gpu,
            &flux,
            &inst,
            layer,
            1.0,
            0.0,
            true,
            &alpha_in,
            layer,
            [256, 256],
            layer,
        );
        for i in 0..256 * 256 {
            let a = alpha_in[i][3];
            assert!((copy_out[i][3] - a).abs() < 1e-6);
            assert!((copy_out[i][0] - full[i][0] * a).abs() < 1e-5);
        }

        let mut opaque_inst = inst;
        opaque_inst.params.push((69, Value::Int(1)));
        let opaque_out = render_on_gpu(
            &gpu,
            &flux,
            &opaque_inst,
            layer,
            1.0,
            0.0,
            true,
            &alpha_in,
            layer,
            [256, 256],
            layer,
        );
        for i in 0..256 * 256 {
            assert!((opaque_out[i][3] - 1.0).abs() < 1e-6);
            assert!((opaque_out[i][0] - full[i][0]).abs() < 1e-5);
        }
    }
}
