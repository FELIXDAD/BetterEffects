//! Per-pixel hue, saturation, brightness, color scale, and black-point lift BAE draws
//! for Sapphire `S_HueSatBright` where it is installed: an independent clean-room
//! single-pass GPU implementation calibrated against the plug-in's public controls
//! (`docs/effects/s-huesatbright.md` has the dual-depth measurements).
//!
//! Modes handled by the plug-in alone (`Mask from Layer`, `Mask from Path`, non-empty
//! `mocha` blob, `Show Mocha Only`, unsupported `Opacity` / `Bg Brightness` / `Mix with
//! Source`, or unknown non-default parameters) are checked in [`controls`]: an effect
//! that uses any of them falls back to the plug-in from its first frame to its last.

use std::sync::Arc;

use bae_gpu::wgpu;
use bae_model::{EffectDef, Value};
use bae_render::effect::ParameterKeys;
use bae_render::{
    Effect, EffectParams, EncodeContext, GpuImage, IRect, ImageAlpha, RenderEffect, RenderError,
    Store,
};

use crate::gpu::{
    self, Binding, Kernel, KernelKey, KernelSource, Resource, Runtime, UniformWriter,
};
use crate::target::{EffectTarget, TargetEffect, in_texel_space};

mod controls;

use controls::{Control, Controls};

/// Registry identifier for BAE's clean-room `S_HueSatBright` stand-in.
pub const ID: &str = "bae.effects/s-huesatbright";

const WGSL: bae_gpu::Wgsl = crate::wgsl!("s_huesatbright.wgsl");
const UNIFORM: u32 = 96;

/// Sapphire `S_HueSatBright` as BAE draws it: in the registry ([`ID`]) for no plug-in,
/// and for an installed one ([`Effect::stand_in`]) with its controls.
#[derive(Debug)]
pub struct SHueSatBright(Arc<HueSatBright>);

#[derive(Debug)]
struct HueSatBright {
    def: EffectDef,
    controls: Option<Controls>,
}

impl Default for SHueSatBright {
    fn default() -> Self {
        Self::with(None)
    }
}

impl SHueSatBright {
    fn with(controls: Option<Controls>) -> Self {
        let def = EffectDef {
            match_name: ID.to_owned(),
            name: "S_HueSatBright".to_owned(),
            category: String::new(),
            plugin: None,
            params: Vec::new(),
            thread_safe: true,
            gpu: true,
        };
        Self(Arc::new(HueSatBright { def, controls }))
    }

    /// Stand-in for an installed Sapphire `S_HueSatBright` effect definition.
    pub fn of(plugin: &EffectDef) -> Option<Self> {
        Some(Self::with(Some(Controls::of(plugin)?)))
    }
}

#[derive(Clone, Copy, Debug)]
struct Look {
    hue_shift: f64,
    preserve_luma: bool,
    saturation: f64,
    brightness: f64,
    scale_colors: [f32; 3],
    offset_darks: f64,
    store: Store,
}

impl Look {
    fn is_identity(&self) -> bool {
        self.hue_shift.abs() < 1e-7
            && (self.saturation - 1.0).abs() < 1e-7
            && (self.brightness - 1.0).abs() < 1e-7
            && self.offset_darks.abs() < 1e-7
            && self.scale_colors.iter().all(|&c| (c - 1.0).abs() < 1e-6)
    }
}

/// Quantizes `Scale Colors` to AE's 8-bit `PF_Param_COLOR` (`PF_Pixel8`) levels.
fn quantize_scale_color(rgb: [f64; 3]) -> [f32; 3] {
    rgb.map(|v| ((v as f32).clamp(0.0, 1.0) * 255.0).round() / 255.0)
}

impl HueSatBright {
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
        let scale_colors = match value(C::ScaleColors) {
            Some(Value::Color([r, g, b, _])) => quantize_scale_color([*r, *g, *b]),
            _ => [1.0, 1.0, 1.0],
        };

        Look {
            hue_shift: number(C::HueShift, 0.0),
            preserve_luma: flag(C::PreserveLuma, false),
            saturation: number(C::Saturation, 1.0),
            brightness: number(C::Brightness, 1.0).max(0.0),
            scale_colors,
            offset_darks: number(C::OffsetDarks, 0.0),
            store: params.store(),
        }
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
                workgroup: [16, 8, 1],
            })
        })
    }
}

/// Compiles the `S_HueSatBright` compute pipeline ahead of its first use.
#[allow(dead_code)] // Wired into project_warmup during integration.
pub(crate) fn prewarm(rt: &Runtime, format: wgpu::TextureFormat) -> Result<(), RenderError> {
    Pass { rt, format }.kernel()?;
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

fn render_hsb(
    target: &mut dyn EffectTarget,
    look: &Look,
    input: &GpuImage,
    roi: IRect,
) -> Result<GpuImage, RenderError> {
    let out_rect = roi.intersect(&input.rect);
    if out_rect.is_empty() {
        return Ok(input.clone());
    }
    if look.is_identity() && input.alpha == ImageAlpha::Premultiplied {
        return Ok(input.clone());
    }

    let rt = gpu::runtime(target.gpu());
    let kernel = Pass {
        rt: &rt,
        format: target.format(),
    }
    .kernel()?;
    let out = target.allocate(out_rect, 1.0)?;

    let hue = look.hue_shift as f32;
    let has_hue = u32::from(look.hue_shift.abs() >= 1e-7);
    let offset = look.offset_darks as f32;
    let bright = look.brightness as f32;
    let gain = [
        bright * look.scale_colors[0] - offset,
        bright * look.scale_colors[1] - offset,
        bright * look.scale_colors[2] - offset,
    ];

    let mut w = UniformWriter::with_size(UNIFORM as usize);
    w.i32s(0, &rect4(out_rect))
        .i32s(16, &rect4(input.rect))
        .u32(32, input.origin[0])
        .u32(36, input.origin[1])
        .u32(40, alpha_mode(input.alpha))
        .u32(44, look.store as u32)
        .u32(48, u32::from(look.preserve_luma))
        .u32(52, has_hue)
        .u32(56, 0)
        .u32(60, 0)
        .f32s(64, &[hue, look.saturation as f32, offset, 0.0])
        .f32s(80, &[gain[0], gain[1], gain[2], 0.0]);

    let uniform_offset = gpu::push_uniform(&rt, &w);
    let group = rt.bind_group(
        &kernel,
        &[
            Resource::Uniform,
            Resource::View(&input.view),
            Resource::View(&out.view),
        ],
    );
    gpu::dispatch(
        target.compute_pass(),
        &kernel,
        &group,
        &[uniform_offset],
        out_rect.size(),
    );
    Ok(out)
}

impl TargetEffect for HueSatBright {
    fn encode(
        &self,
        target: &mut dyn EffectTarget,
        params: &EffectParams<'_>,
        input: &GpuImage,
        output_roi: IRect,
    ) -> Result<GpuImage, RenderError> {
        let look = self.look(params);
        in_texel_space(target, params, input, output_roi, |target, input, roi| {
            render_hsb(target, &look, input, roi)
        })
    }
}

impl Effect for HueSatBright {
    fn def(&self) -> &EffectDef {
        &self.def
    }

    fn same_in_parts(&self) -> bool {
        true
    }

    fn filters_transformed_vectors(&self, _instance: &RenderEffect) -> bool {
        true
    }

    fn keeps_opaque(&self, _instance: &RenderEffect) -> bool {
        true
    }

    fn varies_with_time(&self, _params: &EffectParams<'_>) -> bool {
        false
    }

    fn premultiplies_input(&self, params: &EffectParams<'_>, input: &GpuImage) -> bool {
        crate::target::texel_aligned(params, input)
    }

    fn output_bounds(&self, _params: &EffectParams<'_>, input: IRect) -> IRect {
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

impl Effect for SHueSatBright {
    fn def(&self) -> &EffectDef {
        &self.0.def
    }

    fn same_in_parts(&self) -> bool {
        self.0.same_in_parts()
    }

    fn filters_transformed_vectors(&self, instance: &RenderEffect) -> bool {
        self.0.filters_transformed_vectors(instance)
    }

    fn keeps_opaque(&self, instance: &RenderEffect) -> bool {
        self.0.keeps_opaque(instance)
    }

    fn varies_with_time(&self, params: &EffectParams<'_>) -> bool {
        self.0.varies_with_time(params)
    }

    fn premultiplies_input(&self, params: &EffectParams<'_>, input: &GpuImage) -> bool {
        self.0.premultiplies_input(params, input)
    }

    fn output_bounds(&self, params: &EffectParams<'_>, input: IRect) -> IRect {
        self.0.output_bounds(params, input)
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

impl TargetEffect for SHueSatBright {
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
            label: Some("s_huesatbright_test_in32"),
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
            label: Some("s_huesatbright_test_readback32"),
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

    fn upload_rgba16f(gpu: &bae_gpu::GpuContext, w: u32, h: u32, rgba: &[f32]) -> wgpu::Texture {
        let mut bytes = Vec::with_capacity(rgba.len() * 2);
        for &f in rgba {
            bytes.extend_from_slice(&half::f16::from_f32(f).to_le_bytes());
        }
        let tex = gpu.device().create_texture(&wgpu::TextureDescriptor {
            label: Some("s_huesatbright_test_in16"),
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
        let [w, h] = img.texel_size();
        let bytes_per_row = (w * 8).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buf = gpu.device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("s_huesatbright_test_readback16"),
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
        let def = controls::tests::s_huesatbright_plugin();
        let effect = SHueSatBright::of(&def).expect("stand-in");
        let path: bae_model::PrimPath = "/comp/layers/l1/effects/e1".parse().unwrap();

        let ok = RenderEffect {
            path: path.clone(),
            effect: "S_HueSatBright".into(),
            enabled: true,
            params: vec![
                (50, Value::Float(0.15)),
                (51, Value::Bool(true)),
                (52, Value::Float(1.05)),
                (53, Value::Float(1.1)),
                (54, Value::Color([1.0, 0.9, 0.8, 1.0])),
                (55, Value::Float(0.05)),
                (520, Value::Bytes(vec![0].into())),
            ],
        };
        let resolved = effect.resolve_alias_by_keys(&ok, &mut |_| Vec::new());
        assert_eq!(resolved.as_ref().map(|(_, r)| r.effect.as_str()), Some(ID));

        let params = EffectParams::new(&ok);
        assert!(effect.same_in_parts());
        assert!(!effect.varies_with_time(&params));
        assert!(effect.keeps_opaque(&ok));
        assert!(effect.filters_transformed_vectors(&ok));

        let masked = RenderEffect {
            path: path.clone(),
            effect: "S_HueSatBright".into(),
            enabled: true,
            params: vec![(1, Value::PrimRef("/comp/layers/m".parse().unwrap()))],
        };
        assert!(
            effect
                .resolve_alias_by_keys(&masked, &mut |_| Vec::new())
                .is_none()
        );

        let mocha_blob = RenderEffect {
            path,
            effect: "S_HueSatBright".into(),
            enabled: true,
            params: vec![(520, Value::Bytes(vec![1, 2, 3].into()))],
        };
        assert!(
            effect
                .resolve_alias_by_keys(&mocha_blob, &mut |_| Vec::new())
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
        let def = controls::tests::s_huesatbright_plugin();
        let effect = SHueSatBright::of(&def).expect("stand-in");

        let (w, h) = (128u32, 128u32);
        let mut rgba = vec![0.0f32; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                let a = if x < 16 {
                    0.0
                } else if x > 96 {
                    (w - x) as f32 / 32.0
                } else {
                    1.0
                };
                let r = x as f32 / (w - 1) as f32;
                let g = y as f32 / (h - 1) as f32;
                let b = 1.0 - 0.5 * r;
                rgba[i] = r * a;
                rgba[i + 1] = g * a;
                rgba[i + 2] = b * a;
                rgba[i + 3] = a;
            }
        }
        let full_rect = IRect::from_size(w, h);
        let input = Standalone::image(
            upload_rgba32f(&gpu, w, h, &rgba),
            full_rect,
            ImageAlpha::Premultiplied,
        );

        let instance = render_effect(vec![
            (50, Value::Float(0.2)),
            (51, Value::Bool(true)),
            (52, Value::Float(1.4)),
            (53, Value::Float(1.2)),
            (54, Value::Color([1.0, 0.85, 0.7, 1.0])),
            (55, Value::Float(0.15)),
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

        let tile = IRect::new(11, 19, 107, 103);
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
                assert!((full_px[fi + 3] - rgba[fi + 3]).abs() < 1e-6);
                // Alpha == 0 must stay strictly zero even when Offset Darks > 0.
                if rgba[fi + 3] == 0.0 {
                    assert_eq!(&full_px[fi..fi + 4], &[0.0, 0.0, 0.0, 0.0]);
                }
            }
        }
        assert!(
            max_diff < 1e-6,
            "tiled ROI diverged from full-frame render: max_diff={max_diff}"
        );

        // Straight input alpha produces identical premultiplied output.
        let mut straight = vec![0.0f32; rgba.len()];
        for i in (0..rgba.len()).step_by(4) {
            let a = rgba[i + 3];
            if a > 0.0 {
                straight[i] = rgba[i] / a;
                straight[i + 1] = rgba[i + 1] / a;
                straight[i + 2] = rgba[i + 2] / a;
            }
            straight[i + 3] = a;
        }
        let straight_in = Standalone::image(
            upload_rgba32f(&gpu, w, h, &straight),
            full_rect,
            ImageAlpha::Straight,
        );
        let straight_out = target
            .render(&effect, &params, &straight_in, full_rect)
            .expect("straight render");
        target.finish().expect("finish straight");
        let straight_px = readback_rgba32f(&gpu, &straight_out);
        let max_straight_diff = full_px
            .iter()
            .zip(&straight_px)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(
            max_straight_diff < 1e-5,
            "straight vs premul mismatch: {max_straight_diff}"
        );
    }

    #[test]
    fn gpu_8bit_clamps_and_32bit_preserves_hdr_negative_and_luma() {
        let Ok(gpu) = bae_gpu::GpuContext::new_headless(Default::default()) else {
            return;
        };
        let def = controls::tests::s_huesatbright_plugin();
        let effect = SHueSatBright::of(&def).expect("stand-in");

        let (w, h) = (8u32, 1u32);
        let rect = IRect::from_size(w, h);
        let rgba: Vec<f32> = vec![
            1.0, 0.0, 0.0, 1.0, // pure red (luma = 5/16)
            0.0, 1.0, 0.0, 1.0, // pure green (luma = 8/16)
            0.0, 0.0, 1.0, 1.0, // pure blue (luma = 3/16)
            2.4, 0.9, 0.2, 1.0, // HDR orange
            0.4, 0.5, -0.08, 1.0, // negative blue channel
            0.0, 0.0, 0.0, 1.0, // black
            0.25, 0.45, 0.95, 0.5, // semi-transparent (will be premultiplied below)
            0.0, 0.0, 0.0, 0.0, // transparent
        ];
        let mut premul = rgba;
        for c in 0..3 {
            premul[6 * 4 + c] *= 0.5;
        }

        let inp32 = Standalone::image(
            upload_rgba32f(&gpu, w, h, &premul),
            rect,
            ImageAlpha::Premultiplied,
        );
        let premul_clamped: Vec<f32> = premul
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| {
                [
                    p[0].clamp(0.0, p[3]),
                    p[1].clamp(0.0, p[3]),
                    p[2].clamp(0.0, p[3]),
                    p[3].clamp(0.0, 1.0),
                ]
            })
            .collect();
        let inp16 = Standalone::image(
            upload_rgba16f(&gpu, w, h, &premul_clamped),
            rect,
            ImageAlpha::Premultiplied,
        );

        let mut t32 = Standalone::new(gpu.clone(), wgpu::TextureFormat::Rgba32Float);
        let mut t16 = Standalone::new(gpu.clone(), wgpu::TextureFormat::Rgba16Float);

        // 1. Saturation = 0 verifies exact [5/16, 8/16, 3/16] luma weights.
        let sat0 = render_effect(vec![(52, Value::Float(0.0))]);
        let mut p32 = EffectParams::new(&sat0);
        p32.layer_bounds = rect;
        p32.float = true;
        let out_sat0 = t32.render(&effect, &p32, &inp32, rect).expect("sat0");
        t32.finish().expect("finish sat0");
        let px = readback_rgba32f(&gpu, &out_sat0);
        assert!((px[0] - 0.3125).abs() < 1e-6);
        assert!((px[4] - 0.5).abs() < 1e-6);
        assert!((px[8] - 0.1875).abs() < 1e-6);

        // 2. Hue Shift = +1/3 + Preserve Luma = true + Brightness = 1.5 + Offset Darks = -0.2:
        //    preserves HDR > 1.0 and negative channels in 32f, clamps strictly to [0, 1] in 8u.
        let strong = render_effect(vec![
            (50, Value::Float(1.0 / 3.0)),
            (51, Value::Bool(true)),
            (52, Value::Float(1.5)),
            (53, Value::Float(1.5)),
            (55, Value::Float(-0.2)),
        ]);
        let mut ps32 = EffectParams::new(&strong);
        ps32.layer_bounds = rect;
        ps32.float = true;
        let out32 = t32
            .render(&effect, &ps32, &inp32, rect)
            .expect("strong 32f");
        t32.finish().expect("finish strong 32f");
        let px32 = readback_rgba32f(&gpu, &out32);
        // Green -> Blue scaled by 0.5 / 0.1875 = 2.6667 -> amplified further by Sat=1.5, Bright=1.5.
        assert!(px32[6] > 4.0, "expected HDR blue > 4.0, got {}", px32[6]);
        // Black lifted down to -0.2.
        assert!((px32[20] - (-0.2)).abs() < 1e-5, "got {}", px32[20]);
        // Transparent stays 0.
        assert_eq!(&px32[28..32], &[0.0, 0.0, 0.0, 0.0]);

        let mut ps8 = EffectParams::new(&strong);
        ps8.layer_bounds = rect;
        ps8.float = false;
        ps8.whole = true;
        let out8 = t16.render(&effect, &ps8, &inp16, rect).expect("strong 8u");
        t16.finish().expect("finish strong 8u");
        let px8 = readback_rgba16f(&gpu, &out8);
        for chunk in px8.as_chunks::<4>().0 {
            for &ch in &chunk[..3] {
                assert!(
                    ch >= 0.0 && ch <= chunk[3] + 1e-4,
                    "8u channel out of premul [0, a]: {chunk:?}"
                );
            }
        }
    }

    fn read_bin_f32(path: &Path) -> Vec<f32> {
        let bytes = std::fs::read(path).expect("read ref bin");
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&b| f32::from_le_bytes(b))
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
        let Ok(ref_dir_str) = std::env::var("BAE_S_HUESATBRIGHT_REF_DIR") else {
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

        let def = controls::tests::s_huesatbright_plugin();
        let effect = SHueSatBright::of(&def).expect("stand-in");
        let vis_dir = std::env::var("BAE_S_HUESATBRIGHT_VIS_DIR").ok();

        let mut plates = std::collections::HashMap::new();
        for plate in manifest["plates"].as_array().expect("plates") {
            let name = plate["name"].as_str().unwrap().to_owned();
            let bin = ref_dir.join(plate["bin_file"].as_str().unwrap());
            plates.insert(name, read_bin_f32(&bin));
        }

        let mut t16 = Standalone::new(gpu.clone(), wgpu::TextureFormat::Rgba16Float);
        let mut t32 = Standalone::new(gpu.clone(), wgpu::TextureFormat::Rgba32Float);

        let mut sum_8u_mean = 0.0f64;
        let mut sum_32f_mean = 0.0f64;
        let mut worst_8u_mean = 0.0f64;
        let mut worst_32f_mean = 0.0f64;
        let mut worst_8u_p99 = 0.0f64;
        let mut worst_32f_p99 = 0.0f64;
        let mut worst_8u_max = 0.0f64;
        let mut worst_32f_max = 0.0f64;
        let mut worst_alpha_max = 0.0f64;
        let mut cases_8u = 0usize;
        let mut cases_32f = 0usize;

        eprintln!(
            "\n{:<30} {:<5} {:>9} {:>9} {:>9} {:>9} {:>9}",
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
                        Value::Float(i as f64)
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
            let mut max_a = 0.0f64;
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
                max_a = max_a.max(ea);
                errs.push(px_max);
            }
            errs.sort_by(f64::total_cmp);
            let p99 = errs[(n * 99) / 100];
            let mean_rgba = sum_rgba / n as f64;
            let mean_rgb = sum_rgb / n as f64;
            let mean_a = sum_a / n as f64;
            eprintln!(
                "{id:<30} {depth:<5} {mean_rgba:>9.5} {mean_rgb:>9.5} {mean_a:>9.5} {p99:>9.4} {max_e:>9.4}"
            );

            worst_alpha_max = worst_alpha_max.max(max_a);
            if is_8u {
                cases_8u += 1;
                sum_8u_mean += mean_rgba;
                worst_8u_mean = worst_8u_mean.max(mean_rgba);
                worst_8u_p99 = worst_8u_p99.max(p99);
                worst_8u_max = worst_8u_max.max(max_e);
            } else {
                cases_32f += 1;
                sum_32f_mean += mean_rgba;
                worst_32f_mean = worst_32f_mean.max(mean_rgba);
                worst_32f_p99 = worst_32f_p99.max(p99);
                worst_32f_max = worst_32f_max.max(max_e);
            }

            if let Some(ref vdir) = vis_dir {
                let vis_path = Path::new(vdir).join(format!("sbs_{id}.png"));
                write_sbs_diff_png(&vis_path, w, h, &ref_px, &gpu_px);
            }

            assert!(
                mean_rgba <= 0.2,
                "case {id} mean error {mean_rgba:.5}/255 exceeded 0.2/255"
            );
        }
        eprintln!(
            "\nSummary:\n  8u  ({cases_8u} cases): avg_mean={:.5}/255 worst_mean={worst_8u_mean:.5}/255 worst_p99={worst_8u_p99:.4} worst_max={worst_8u_max:.4}\n  32f ({cases_32f} cases): avg_mean={:.5}/255 worst_mean={worst_32f_mean:.5}/255 worst_p99={worst_32f_p99:.4} worst_max={worst_32f_max:.4}\n  max_alpha_err={worst_alpha_max:.5}/255",
            sum_8u_mean / cases_8u.max(1) as f64,
            sum_32f_mean / cases_32f.max(1) as f64,
        );

        if std::env::var("BAE_S_HUESATBRIGHT_BENCH_4K").is_ok() {
            let (bw, bh) = (3840u32, 2160u32);
            let brect = IRect::from_size(bw, bh);
            let mut plate4k = vec![0.0f32; (bw * bh * 4) as usize];
            for y in 0..bh {
                for x in 0..bw {
                    let i = ((y * bw + x) * 4) as usize;
                    let u = x as f32 / bw as f32;
                    let v = y as f32 / bh as f32;
                    plate4k[i] = u;
                    plate4k[i + 1] = v;
                    plate4k[i + 2] = (1.0 - u) * 0.8 + 0.1;
                    plate4k[i + 3] = 1.0;
                }
            }
            let inp16 = Standalone::image(
                upload_rgba16f(&gpu, bw, bh, &plate4k),
                brect,
                ImageAlpha::Premultiplied,
            );
            let inp32 = Standalone::image(
                upload_rgba32f(&gpu, bw, bh, &plate4k),
                brect,
                ImageAlpha::Premultiplied,
            );

            let bench_cfg = |label: &str, params_vec: Vec<(u32, Value)>| {
                let inst4k = render_effect(params_vec);
                let mut t16_local = Standalone::new(gpu.clone(), wgpu::TextureFormat::Rgba16Float);
                let mut t32_local = Standalone::new(gpu.clone(), wgpu::TextureFormat::Rgba32Float);

                let mut p16 = EffectParams::new(&inst4k);
                p16.layer_bounds = brect;
                p16.float = false;
                p16.whole = true;
                for _ in 0..15 {
                    let _ = t16_local
                        .render(&effect, &p16, &inp16, brect)
                        .expect("warm 16f");
                    t16_local.finish().expect("warm 16f finish");
                }
                let mut times16 = Vec::new();
                for _ in 0..20 {
                    let s = Instant::now();
                    let _ = t16_local
                        .render(&effect, &p16, &inp16, brect)
                        .expect("bench 16f");
                    t16_local.finish().expect("bench 16f finish");
                    times16.push(s.elapsed().as_secs_f64() * 1000.0);
                }
                times16.sort_by(f64::total_cmp);
                let mut batch16 = Vec::new();
                for _ in 0..10 {
                    let s = Instant::now();
                    let mut cur = inp16.clone();
                    for _ in 0..10 {
                        cur = t16_local
                            .render(&effect, &p16, &cur, brect)
                            .expect("batch 16f");
                    }
                    t16_local.finish().expect("batch 16f finish");
                    batch16.push(s.elapsed().as_secs_f64() * 1000.0 / 10.0);
                }
                batch16.sort_by(f64::total_cmp);

                let mut p32 = EffectParams::new(&inst4k);
                p32.layer_bounds = brect;
                p32.float = true;
                for _ in 0..15 {
                    let _ = t32_local
                        .render(&effect, &p32, &inp32, brect)
                        .expect("warm 32f");
                    t32_local.finish().expect("warm 32f finish");
                }
                let mut times32 = Vec::new();
                for _ in 0..20 {
                    let s = Instant::now();
                    let _ = t32_local
                        .render(&effect, &p32, &inp32, brect)
                        .expect("bench 32f");
                    t32_local.finish().expect("bench 32f finish");
                    times32.push(s.elapsed().as_secs_f64() * 1000.0);
                }
                times32.sort_by(f64::total_cmp);
                let mut batch32 = Vec::new();
                for _ in 0..10 {
                    let s = Instant::now();
                    let mut cur = inp32.clone();
                    for _ in 0..10 {
                        cur = t32_local
                            .render(&effect, &p32, &cur, brect)
                            .expect("batch 32f");
                    }
                    t32_local.finish().expect("batch 32f finish");
                    batch32.push(s.elapsed().as_secs_f64() * 1000.0 / 10.0);
                }
                batch32.sort_by(f64::total_cmp);

                let med = |v: &[f64]| v[v.len() / 2];
                eprintln!(
                    "4K Bench [{label}]:\n  16f sync med={:.3} ms (min={:.3}) | pipelined med={:.3} ms (min={:.3})\n  32f sync med={:.3} ms (min={:.3}) | pipelined med={:.3} ms (min={:.3})",
                    med(&times16),
                    times16[0],
                    med(&batch16),
                    batch16[0],
                    med(&times32),
                    times32[0],
                    med(&batch32),
                    batch32[0],
                );
            };

            eprintln!("\n=== 4K (3840x2160) Standalone GPU Benchmark ===");
            bench_cfg("Sat=1.05 (typical)", vec![(52, Value::Float(1.05))]);
            bench_cfg(
                "All controls active",
                vec![
                    (50, Value::Float(0.2)),
                    (51, Value::Bool(true)),
                    (52, Value::Float(1.4)),
                    (53, Value::Float(1.2)),
                    (54, Value::Color([1.0, 0.85, 0.7, 1.0])),
                    (55, Value::Float(-0.08)),
                ],
            );
        }
    }
}
