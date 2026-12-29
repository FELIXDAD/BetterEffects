//! Procedural 2D Voronoi / Worley cellular texture BAE draws for Sapphire
//! `S_TextureCells` where it is installed: a clean-room single-pass GPU
//! implementation calibrated against `S_TextureCells`'s public controls
//! (`docs/effects/texture-cells.md` has the statistical and visual comparisons).
//!
//! What the plug-in does and this does not (Layer/Path/Mocha masks, `Show Mocha Only`,
//! non-Normal `Input Opacity`, non-unit `Bg Brightness` in blend modes, and unknown
//! non-default controls) is checked in [`controls`]: an effect that uses any of it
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

use controls::{Control, Controls};

/// Registry identifier for BAE's clean-room `S_TextureCells` stand-in.
pub const ID: &str = "bae.effects/texture-cells";

const WGSL: bae_gpu::Wgsl = crate::wgsl!("texture_cells.wgsl");
const UNIFORM: u32 = 144;

// Clean-room calibration constant aligned against the 44-case offline reference pack:
// each integer lattice cell center is jittered in `[-JITTER_HALF, +JITTER_HALF]^2`
// and orbited by `Rotate Centers + Rotate Speed * time`.
const JITTER_HALF: f32 = 0.395;

/// Sapphire `S_TextureCells` as BAE draws it: in the registry ([`ID`]) for no plug-in,
/// and for an installed one ([`Effect::stand_in`]) with its controls.
#[derive(Debug)]
pub struct TextureCells {
    still: Arc<Cells>,
    animated: Arc<Cells>,
}

#[derive(Debug)]
struct Cells {
    def: EffectDef,
    controls: Option<Arc<Controls>>,
    force_varies_with_time: bool,
}

impl Default for TextureCells {
    fn default() -> Self {
        Self::with(None)
    }
}

impl TextureCells {
    fn with(controls: Option<Controls>) -> Self {
        let def = EffectDef {
            match_name: ID.to_owned(),
            name: "TextureCells".to_owned(),
            category: String::new(),
            plugin: None,
            params: Vec::new(),
            thread_safe: true,
            gpu: true,
        };
        let controls = controls.map(Arc::new);
        let still = Arc::new(Cells {
            def: def.clone(),
            controls: controls.clone(),
            force_varies_with_time: false,
        });
        let animated = Arc::new(Cells {
            def,
            controls,
            force_varies_with_time: true,
        });
        Self { still, animated }
    }

    /// Stand-in for an installed Sapphire `S_TextureCells` effect definition.
    pub fn of(plugin: &EffectDef) -> Option<Self> {
        Some(Self::with(Some(Controls::of(plugin)?)))
    }
}

#[derive(Clone, Copy, Debug)]
struct Look {
    frequency: f64,
    frequency_rel_x: f64,
    seed: f64,
    rotate_centers: f64,
    rotate_speed: f64,
    shift_xy: [f64; 2],
    brightness1: f64,
    color1: [f32; 3],
    color0: [f32; 3],
    offset0: f64,
    invert: bool,
    combine: u32,
    output_opacity: u32,
    time_sec: f64,
    store: Store,
}

impl Cells {
    fn look(&self, params: &EffectParams<'_>) -> Look {
        use Control as C;
        let controls = self.controls.as_deref();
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
            frequency: number(C::Frequency, 16.0).max(0.01),
            frequency_rel_x: number(C::FrequencyRelX, 1.0).max(0.01),
            seed: number(C::Seed, 0.234),
            rotate_centers: number(C::RotateCenters, 0.0),
            rotate_speed: number(C::RotateSpeed, -90.0),
            shift_xy,
            brightness1: number(C::Brightness1, 1.0).max(0.0),
            color1: color(C::Color1, [1.0, 1.0, 1.0]),
            color0: color(C::Color0, [0.0, 0.0, 0.0]),
            offset0: number(C::Offset0, 0.0),
            invert: number(C::Invert, 0.0) != 0.0,
            combine: choice(C::Combine, 1),
            output_opacity: choice(C::OutputOpacity, 2),
            time_sec: params.time.as_seconds(),
            store: params.store(),
        }
    }

    fn output_opacity_for_instance(&self, instance: &RenderEffect) -> u32 {
        let Some(controls) = self.controls.as_deref() else {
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

/// Compiles the `S_TextureCells` pass ahead of its first use.
#[allow(dead_code)] // Wired into project warmup when integrated into module/catalog.
pub(crate) fn prewarm(rt: &Runtime, format: wgpu::TextureFormat) -> Result<(), RenderError> {
    Pass { rt, format }.kernel()?;
    Ok(())
}

fn render_cells(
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
    let seed_x = seed_int ^ 0x243f_6a88;
    let seed_y = seed_int.wrapping_mul(0x9e37_79b1) ^ 0x85a3_08d3;

    let angle_deg = look.rotate_centers + look.rotate_speed * look.time_sec;
    let (rot_sin, rot_cos) = angle_deg.to_radians().sin_cos();

    let offset0 = look.offset0 as f32;
    let brightness1 = look.brightness1 as f32;
    let c0_eff = [
        look.color0[0] + offset0,
        look.color0[1] + offset0,
        look.color0[2] + offset0,
    ];
    let c1_eff = [
        look.color1[0] * brightness1,
        look.color1[1] * brightness1,
        look.color1[2] * brightness1,
    ];

    let rect = |r: IRect| [r.x0, r.y0, r.width() as i32, r.height() as i32];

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
        .u32(56, u32::from(look.invert))
        .u32(60, 0)
        .u32(64, seed_x)
        .u32(68, seed_y)
        .u32(72, 0)
        .u32(76, 0)
        .f32s(
            80,
            &[
                shift_texels[0] as f32,
                shift_texels[1] as f32,
                (1.0 / layer_w_texels) as f32,
                params.layer_pixel_aspect.max(1e-4) as f32,
            ],
        )
        .f32s(
            96,
            &[
                (look.frequency * look.frequency_rel_x) as f32,
                look.frequency as f32,
                rot_cos as f32,
                rot_sin as f32,
            ],
        )
        .f32s(112, &[c0_eff[0], c0_eff[1], c0_eff[2], JITTER_HALF])
        .f32s(128, &[c1_eff[0], c1_eff[1], c1_eff[2], 0.0]);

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

impl TargetEffect for Cells {
    fn encode(
        &self,
        target: &mut dyn EffectTarget,
        params: &EffectParams<'_>,
        input: &GpuImage,
        output_roi: IRect,
    ) -> Result<GpuImage, RenderError> {
        let look = self.look(params);
        in_texel_space(target, params, input, output_roi, |target, input, roi| {
            render_cells(target, &look, params, input, roi)
        })
    }
}

impl Effect for Cells {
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
        self.force_varies_with_time || self.look(params).rotate_speed.abs() > 1e-6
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

impl Effect for TextureCells {
    fn def(&self) -> &EffectDef {
        &self.still.def
    }

    fn same_in_parts(&self) -> bool {
        self.still.same_in_parts()
    }

    fn filters_transformed_vectors(&self, instance: &RenderEffect) -> bool {
        self.still.filters_transformed_vectors(instance)
    }

    fn keeps_opaque(&self, instance: &RenderEffect) -> bool {
        self.still.keeps_opaque(instance)
    }

    fn varies_with_time(&self, params: &EffectParams<'_>) -> bool {
        self.still.varies_with_time(params)
    }

    fn output_bounds(&self, params: &EffectParams<'_>, input: IRect) -> IRect {
        self.still.output_bounds(params, input)
    }

    fn stand_in(&self, plugin: &EffectDef) -> Option<Arc<dyn Effect>> {
        Some(Arc::new(Self::of(plugin)?))
    }

    fn resolve_alias_by_keys(
        &self,
        instance: &RenderEffect,
        keys: &mut dyn FnMut(&[u32]) -> Vec<ParameterKeys>,
    ) -> Option<(Arc<dyn Effect>, RenderEffect)> {
        let controls = self.still.controls.as_deref()?;
        if !controls.draws(&instance.params, &keys(&controls.deciding)) {
            return None;
        }
        let rotate_speed_animated = controls.id(Control::RotateSpeed).is_some_and(|rot_id| {
            keys(&[rot_id])
                .iter()
                .any(|k| k.id == rot_id && (k.expression.is_some() || !k.keys.is_empty()))
        });
        let target: Arc<dyn Effect> = if rotate_speed_animated {
            self.animated.clone()
        } else {
            self.still.clone()
        };
        let ours = RenderEffect {
            effect: ID.to_owned(),
            ..instance.clone()
        };
        Some((target, ours))
    }

    fn render(
        &self,
        ctx: &mut EncodeContext<'_>,
        params: &EffectParams<'_>,
        input: &GpuImage,
        output_roi: IRect,
    ) -> Result<GpuImage, RenderError> {
        self.still.encode(ctx, params, input, output_roi)
    }
}

impl TargetEffect for TextureCells {
    fn encode(
        &self,
        target: &mut dyn EffectTarget,
        params: &EffectParams<'_>,
        input: &GpuImage,
        output_roi: IRect,
    ) -> Result<GpuImage, RenderError> {
        self.still.encode(target, params, input, output_roi)
    }
}

#[cfg(test)]
mod tests {
    use bae_model::Keyframe;
    use bae_render::effect::ParameterKey;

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
            label: Some("test.texture_cells.in"),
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
            label: Some("test.texture_cells.readback"),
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
        cells: &TextureCells,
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
            .render(cells, &ep, &input, out_roi)
            .expect("render texture_cells");
        target.finish().expect("finish");
        readback_rgba32f(gpu, &out)
    }

    #[test]
    fn stand_in_resolves_static_subtitle_with_color_expressions_and_rejects_masks() {
        let def = controls::tests::texture_cells_plugin();
        let cells = TextureCells::of(&def).expect("stand-in");
        let path: bae_model::PrimPath = "/comp/layers/l1/effects/e1".parse().unwrap();
        let ok = RenderEffect {
            path: path.clone(),
            effect: "S_TextureCells".into(),
            enabled: true,
            params: vec![
                (50, Value::Float(3.31)),
                (54, Value::Float(0.0)),
                (57, Value::Color([0.98, 0.306, 0.137, 1.0])),
                (58, Value::Color([1.0, 1.0, 1.0, 1.0])),
                (59, Value::Float(0.1)),
            ],
        };
        let resolved = cells.resolve_alias_by_keys(&ok, &mut |ids| {
            // Color1 (57) and Color0 (58) are never requested as deciding keys.
            assert!(!ids.contains(&57) && !ids.contains(&58));
            Vec::new()
        });
        let (eff, aliased) = resolved.expect("resolved");
        assert_eq!(aliased.effect, ID);
        assert!(!eff.varies_with_time(&EffectParams::new(&aliased)));

        let masked = RenderEffect {
            path,
            effect: "S_TextureCells".into(),
            enabled: true,
            params: vec![(1, Value::PrimRef("/comp/layers/mask".parse().unwrap()))],
        };
        assert!(
            cells
                .resolve_alias_by_keys(&masked, &mut |_| Vec::new())
                .is_none()
        );
    }

    #[test]
    fn varies_with_time_tracks_rotate_speed_and_animation() {
        let def = controls::tests::texture_cells_plugin();
        let cells = TextureCells::of(&def).expect("stand-in");
        let path: bae_model::PrimPath = "/comp/layers/l1/effects/e1".parse().unwrap();

        // Default Rotate Speed = -90 -> varies with time.
        let default_rotating = RenderEffect {
            path: path.clone(),
            effect: ID.into(),
            enabled: true,
            params: Vec::new(),
        };
        assert!(cells.varies_with_time(&EffectParams::new(&default_rotating)));

        // Static Rotate Speed = 0 -> static (cacheable across frames!).
        let static_zero = RenderEffect {
            path: path.clone(),
            effect: ID.into(),
            enabled: true,
            params: vec![(54, Value::Float(0.0))],
        };
        assert!(!cells.varies_with_time(&EffectParams::new(&static_zero)));

        // Keyframed Rotate Speed evaluating to 0 at this frame -> still varies with time.
        let (eff_kf, aliased_kf) = cells
            .resolve_alias_by_keys(&static_zero, &mut |ids| {
                if ids.contains(&54) {
                    vec![ParameterKeys {
                        id: 54,
                        keys: vec![ParameterKey {
                            time: bae_model::Time::ZERO,
                            keyframe: Keyframe::linear(Value::Float(0.0)),
                        }],
                        spatial: false,
                        expression: None,
                    }]
                } else {
                    Vec::new()
                }
            })
            .expect("keyframed rotate speed stays on GPU");
        assert!(eff_kf.varies_with_time(&EffectParams::new(&aliased_kf)));

        // Expression-driven Rotate Speed evaluating to 0 -> still varies with time.
        let (eff_expr, aliased_expr) = cells
            .resolve_alias_by_keys(&static_zero, &mut |ids| {
                if ids.contains(&54) {
                    vec![ParameterKeys {
                        id: 54,
                        keys: Vec::new(),
                        spatial: false,
                        expression: Some("time * 10".into()),
                    }]
                } else {
                    Vec::new()
                }
            })
            .expect("expression rotate speed stays on GPU");
        assert!(eff_expr.varies_with_time(&EffectParams::new(&aliased_expr)));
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
    fn gpu_scale_roi_invariance_invert_hdr_rotation_and_combine() {
        let Ok(gpu) = bae_gpu::GpuContext::new_headless(Default::default()) else {
            return;
        };
        let def = controls::tests::texture_cells_plugin();
        let cells = TextureCells::of(&def).expect("stand-in");
        let path: bae_model::PrimPath = "/comp/layers/l1/effects/e1".parse().unwrap();
        let layer = IRect::new(0, 0, 256, 256);

        // 1. Scale invariance: full (256x256, scale=1.0) vs half (128x128, scale=0.5)
        //    vs quarter (64x64, scale=0.25) sample the same Voronoi field.
        let inst = RenderEffect {
            path: path.clone(),
            effect: ID.into(),
            enabled: true,
            params: vec![
                (50, Value::Float(8.0)),
                (54, Value::Float(0.0)),
                (57, Value::Color([1.0, 1.0, 1.0, 1.0])),
                (58, Value::Color([0.0, 0.0, 0.0, 1.0])),
            ],
        };
        let full_in = vec![[1.0_f32; 4]; 256 * 256];
        let full = render_on_gpu(
            &gpu,
            &cells,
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
            &cells,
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
            &cells,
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
            diff_half < 0.012,
            "half-resolution scale invariance failed: mean diff = {diff_half}"
        );

        let mut diff_qtr = 0.0_f64;
        for y in 0..64 {
            for x in 0..64 {
                let mut avg = 0.0_f32;
                for dy in 0..4 {
                    for dx in 0..4 {
                        avg += full[(4 * y + dy) * 256 + (4 * x + dx)][0];
                    }
                }
                avg /= 16.0;
                diff_qtr += f64::from((avg - qtr[y * 64 + x][0]).abs());
            }
        }
        diff_qtr /= f64::from(64 * 64);
        assert!(
            diff_qtr < 0.025,
            "quarter-resolution scale invariance failed: mean diff = {diff_qtr}"
        );

        // 2. ROI tile invariance: cropped ROI matches exact sub-rectangle of full render.
        let roi = IRect::new(47, 83, 191, 219);
        let cropped = render_on_gpu(
            &gpu,
            &cells,
            &inst,
            layer,
            1.0,
            0.0,
            true,
            &full_in,
            layer,
            [256, 256],
            roi,
        );
        let rw = roi.width() as usize;
        let rh = roi.height() as usize;
        let mut max_roi_err = 0.0_f32;
        for y in 0..rh {
            for x in 0..rw {
                let a = cropped[y * rw + x][0];
                let b = full[(roi.y0 as usize + y) * 256 + (roi.x0 as usize + x)][0];
                max_roi_err = max_roi_err.max((a - b).abs());
            }
        }
        assert!(
            max_roi_err < 1e-6,
            "ROI invariance failed: max_err = {max_roi_err}"
        );

        // 3. Exact Invert identity: Invert=true equals 1.0 - Invert=false.
        let inv_inst = RenderEffect {
            path: path.clone(),
            effect: ID.into(),
            enabled: true,
            params: vec![
                (50, Value::Float(8.0)),
                (54, Value::Float(0.0)),
                (57, Value::Color([1.0, 1.0, 1.0, 1.0])),
                (58, Value::Color([0.0, 0.0, 0.0, 1.0])),
                (60, Value::Bool(true)),
            ],
        };
        let inv = render_on_gpu(
            &gpu,
            &cells,
            &inv_inst,
            layer,
            1.0,
            0.0,
            true,
            &full_in,
            layer,
            [256, 256],
            layer,
        );
        let max_inv_err = full
            .iter()
            .zip(&inv)
            .map(|(a, b)| ((1.0 - a[0]) - b[0]).abs())
            .fold(0.0_f32, f32::max);
        assert!(
            max_inv_err < 1e-5,
            "Invert identity failed: max_err = {max_inv_err}"
        );

        // 4. Rotation equivalence: Rotate Centers = -45 at t=0 matches Rotate Speed = -90 at t=0.5.
        let rotc = RenderEffect {
            path: path.clone(),
            effect: ID.into(),
            enabled: true,
            params: vec![
                (50, Value::Float(8.0)),
                (53, Value::Float(-45.0)),
                (54, Value::Float(0.0)),
            ],
        };
        let rotspd = RenderEffect {
            path: path.clone(),
            effect: ID.into(),
            enabled: true,
            params: vec![
                (50, Value::Float(8.0)),
                (53, Value::Float(0.0)),
                (54, Value::Float(-90.0)),
            ],
        };
        let r_a = render_on_gpu(
            &gpu,
            &cells,
            &rotc,
            layer,
            1.0,
            0.0,
            true,
            &full_in,
            layer,
            [256, 256],
            layer,
        );
        let r_b = render_on_gpu(
            &gpu,
            &cells,
            &rotspd,
            layer,
            1.0,
            0.5,
            true,
            &full_in,
            layer,
            [256, 256],
            layer,
        );
        let max_rot_err = r_a
            .iter()
            .zip(&r_b)
            .map(|(a, b)| (a[0] - b[0]).abs())
            .fold(0.0_f32, f32::max);
        assert!(
            max_rot_err < 1e-5,
            "Rotate Centers vs Rotate Speed*t mismatch: max_err = {max_rot_err}"
        );

        // 5. HDR Offset0 + Color0 in 32-bit float (Color0=white + Offset0=0.1 -> max ~1.1)
        //    vs 8-bit clamping (max = 1.0).
        let hdr_inst = RenderEffect {
            path: path.clone(),
            effect: ID.into(),
            enabled: true,
            params: vec![
                (50, Value::Float(3.31)),
                (54, Value::Float(0.0)),
                (57, Value::Color([0.98, 0.306, 0.137, 1.0])),
                (58, Value::Color([1.0, 1.0, 1.0, 1.0])),
                (59, Value::Float(0.1)),
            ],
        };
        let hdr_32 = render_on_gpu(
            &gpu,
            &cells,
            &hdr_inst,
            layer,
            1.0,
            0.0,
            true,
            &full_in,
            layer,
            [256, 256],
            layer,
        );
        let hdr_8 = render_on_gpu(
            &gpu,
            &cells,
            &hdr_inst,
            layer,
            1.0,
            0.0,
            false,
            &full_in,
            layer,
            [256, 256],
            layer,
        );
        let max_32 = hdr_32.iter().map(|p| p[0]).fold(0.0_f32, f32::max);
        let max_8 = hdr_8.iter().map(|p| p[0]).fold(0.0_f32, f32::max);
        assert!(
            (1.08..=1.101).contains(&max_32),
            "expected HDR ~1.1, got {max_32}"
        );
        assert!(
            (max_8 - 1.0).abs() < 1e-5,
            "expected 8-bit clamp 1.0, got {max_8}"
        );

        // 6. Combine modes + Output Opacity (Copy From Input early-out vs All Opaque).
        let grad_in: Vec<[f32; 4]> = (0..64 * 64)
            .map(|i| {
                let x = (i % 64) as f32 / 63.0;
                let y = (i / 64) as f32 / 63.0;
                let a = if x < 0.25 { 0.0 } else { 1.0 };
                [x * a, y * a, 0.5 * a, a]
            })
            .collect();
        let small = IRect::new(0, 0, 64, 64);
        let tex_only = render_on_gpu(
            &gpu,
            &cells,
            &RenderEffect {
                path: path.clone(),
                effect: ID.into(),
                enabled: true,
                params: vec![
                    (50, Value::Float(4.0)),
                    (54, Value::Float(0.0)),
                    (62, Value::Int(1)),
                    (64, Value::Int(1)), // All Opaque
                ],
            },
            small,
            1.0,
            0.0,
            true,
            &grad_in,
            small,
            [64, 64],
            small,
        );
        assert!(
            tex_only.iter().all(|p| (p[3] - 1.0).abs() < 1e-5),
            "All Opaque should produce alpha == 1"
        );

        let mult_copy = render_on_gpu(
            &gpu,
            &cells,
            &RenderEffect {
                path: path.clone(),
                effect: ID.into(),
                enabled: true,
                params: vec![
                    (50, Value::Float(4.0)),
                    (54, Value::Float(0.0)),
                    (62, Value::Int(2)), // Mult
                    (64, Value::Int(2)), // Copy From Input
                ],
            },
            small,
            1.0,
            0.0,
            true,
            &grad_in,
            small,
            [64, 64],
            small,
        );
        for (i, ((src, tex), out)) in grad_in.iter().zip(&tex_only).zip(&mult_copy).enumerate() {
            if src[3] == 0.0 {
                assert_eq!(*out, [0.0; 4], "transparent pixel {i} must early-out to 0");
            } else {
                for c in 0..3 {
                    let expected = src[c] * tex[c];
                    assert!(
                        (out[c] - expected).abs() < 1e-5,
                        "Mult mismatch at {i} ch {c}: got {}, want {expected}",
                        out[c]
                    );
                }
                assert!((out[3] - 1.0).abs() < 1e-5);
            }
        }

        // 7. All 6 Combine modes (Add, Screen, Difference, Overlay) + negative Offset0 + Brightness1.
        let run_combine = |mode: i64| {
            render_on_gpu(
                &gpu,
                &cells,
                &RenderEffect {
                    path: path.clone(),
                    effect: ID.into(),
                    enabled: true,
                    params: vec![
                        (50, Value::Float(4.0)),
                        (54, Value::Float(0.0)),
                        (62, Value::Int(mode)),
                        (64, Value::Int(2)),
                    ],
                },
                small,
                1.0,
                0.0,
                true,
                &grad_in,
                small,
                [64, 64],
                small,
            )
        };
        let add_out = run_combine(3);
        let screen_out = run_combine(4);
        let diff_out = run_combine(5);
        let overlay_out = run_combine(6);
        for i in 0..grad_in.len() {
            let s = grad_in[i];
            if s[3] == 0.0 {
                continue;
            }
            let t = tex_only[i];
            for c in 0..3 {
                assert!((add_out[i][c] - (s[c] + t[c])).abs() < 1e-5);
                let tc = t[c].max(0.0);
                assert!((screen_out[i][c] - (s[c] + tc - s[c] * tc)).abs() < 1e-5);
                assert!((diff_out[i][c] - (s[c] - t[c]).abs()).abs() < 1e-5);
                let ov = if s[c] < 0.5 {
                    2.0 * s[c] * t[c]
                } else {
                    1.0 - 2.0 * (1.0 - s[c]) * (1.0 - t[c])
                };
                assert!((overlay_out[i][c] - ov).abs() < 1e-5);
            }
        }

        // Negative Offset0 (-0.2) preserved in 32-bit float and clamped to 0 in 8-bit.
        let neg_inst = RenderEffect {
            path: path.clone(),
            effect: ID.into(),
            enabled: true,
            params: vec![
                (50, Value::Float(8.0)),
                (54, Value::Float(0.0)),
                (57, Value::Color([1.0, 1.0, 1.0, 1.0])),
                (58, Value::Color([0.0, 0.0, 0.0, 1.0])),
                (59, Value::Float(-0.2)),
            ],
        };
        let neg_32 = render_on_gpu(
            &gpu,
            &cells,
            &neg_inst,
            layer,
            1.0,
            0.0,
            true,
            &full_in,
            layer,
            [256, 256],
            layer,
        );
        let neg_8 = render_on_gpu(
            &gpu,
            &cells,
            &neg_inst,
            layer,
            1.0,
            0.0,
            false,
            &full_in,
            layer,
            [256, 256],
            layer,
        );
        let min_32 = neg_32.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min);
        let min_8 = neg_8.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min);
        assert!(
            (-0.201..-0.15).contains(&min_32),
            "expected 32f undershoot ~-0.2, got {min_32}"
        );
        assert!(min_8 >= 0.0, "expected 8u clamp >= 0, got {min_8}");

        // Shift XY shifts the Voronoi pattern and Frequency Rel X scales X cell count.
        let shifted = render_on_gpu(
            &gpu,
            &cells,
            &RenderEffect {
                path,
                effect: ID.into(),
                enabled: true,
                params: vec![
                    (50, Value::Float(8.0)),
                    (51, Value::Float(2.0)),
                    (54, Value::Float(0.0)),
                    (55, Value::Vec2([160.0, 128.0])),
                ],
            },
            layer,
            1.0,
            0.0,
            true,
            &full_in,
            layer,
            [256, 256],
            layer,
        );
        let shift_diff: f64 = full
            .iter()
            .zip(&shifted)
            .map(|(a, b)| f64::from((a[0] - b[0]).abs()))
            .sum::<f64>()
            / full.len() as f64;
        assert!(
            shift_diff > 0.05,
            "Shift XY + Freq Rel X should alter pattern"
        );
    }
}
