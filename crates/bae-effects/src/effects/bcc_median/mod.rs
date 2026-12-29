//! Deterministic 2D percentile/median filter BAE draws for BorisFX `BCC Median`
//! (`BCC3Median`, `BCCMedian.aex`) where it is installed: an independent clean-room
//! GPU implementation calibrated against the plug-in's public controls
//! (`docs/effects/bcc-median.md` has the accuracy and timing measurements).
//!
//! Modes handled by the plug-in alone (`PixelChooser != Off`, `Legacy PixelChooser != Off`,
//! `Compare Mode != Off`, `Mode == Selected Channel Only | Most Common Pixel`,
//! uncalibrated `Channel` choices under `Pixel Selected by Channel`, `Median Angle != 0`,
//! `Enable Fractional Radius == true`, `Softness > 0`, `Compositing != None`, radii above
//! the 11×11 GPU fast-path cap, or unknown non-default controls) are checked in
//! [`controls`]: an effect that uses any of them falls back to the plug-in from its first
//! frame to its last.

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

use controls::{Control, Controls, MAX_KERNEL_DIM};

/// Registry identifier for BAE's clean-room `BCC Median` stand-in.
pub const ID: &str = "bae.effects/bcc-median";

const WGSL: bae_gpu::Wgsl = crate::wgsl!("bcc_median.wgsl");
const UNIFORM: u32 = 96;

/// BorisFX `BCC Median` as BAE draws it: in the registry ([`ID`]) for no plug-in,
/// and for an installed one ([`Effect::stand_in`]) with its controls.
#[derive(Debug)]
pub struct BccMedian(Arc<Median>);

#[derive(Debug)]
struct Median {
    def: EffectDef,
    controls: Option<Controls>,
}

impl Default for BccMedian {
    fn default() -> Self {
        Self::with(None)
    }
}

impl BccMedian {
    fn with(controls: Option<Controls>) -> Self {
        let def = EffectDef {
            match_name: ID.to_owned(),
            name: "BCC Median".to_owned(),
            category: String::new(),
            plugin: None,
            params: Vec::new(),
            thread_safe: true,
            gpu: true,
        };
        Self(Arc::new(Median { def, controls }))
    }

    /// Stand-in for an installed BorisFX `BCC Median` effect definition.
    pub fn of(plugin: &EffectDef) -> Option<Self> {
        Some(Self::with(Some(Controls::of(plugin)?)))
    }
}

#[derive(Clone, Copy, Debug)]
struct Look {
    mode: u32,    // 2 = Pixel Selected by Channel, 3 = A R G B Separately
    channel: u32, // 1=Luma, 2=Lightness, 7=Red, 8=Green, 9=Blue
    preserve_alpha: bool,
    wid_x: i32, // horizontal kernel width in texels (1..=MAX_KERNEL_DIM)
    len_y: i32, // vertical kernel length in texels (1..=MAX_KERNEL_DIM)
    level_frac: f32,
    mix_orig: f32,
    store: Store,
}

impl Look {
    fn ox0(&self) -> i32 {
        -(self.wid_x / 2)
    }

    fn oy0(&self) -> i32 {
        -(self.len_y / 2)
    }

    fn is_identity(&self) -> bool {
        self.mix_orig >= 1.0 || (self.mode == 2 && self.wid_x <= 1 && self.len_y <= 1)
    }
}

impl Median {
    fn look(&self, params: &EffectParams<'_>) -> Look {
        use Control as C;
        let controls = self.controls.as_ref();
        let value = |c| controls.and_then(|all| all.value(c, |id| params.value(id)));
        let choice = |c, default| {
            controls
                .and_then(|all| all.choice(c, |id| params.value(id)))
                .unwrap_or(default) as u32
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

        let scale = params.scale.max(1e-6);
        let lock = flag(C::LockWidth, false);
        let raw_len = number(C::MedianLength, 10.0).clamp(1.0, f64::from(MAX_KERNEL_DIM));
        let raw_wid = if lock {
            raw_len
        } else {
            number(C::MedianWidth, 1.0).clamp(1.0, f64::from(MAX_KERNEL_DIM))
        };
        let len_y = (raw_len * scale)
            .round()
            .clamp(1.0, f64::from(MAX_KERNEL_DIM)) as i32;
        let wid_x = (raw_wid * scale)
            .round()
            .clamp(1.0, f64::from(MAX_KERNEL_DIM)) as i32;

        Look {
            mode: choice(C::Mode, 2),
            channel: choice(C::Channel, 1),
            preserve_alpha: flag(C::PreserveAlpha, true),
            wid_x,
            len_y,
            level_frac: (number(C::MedianLevel, 50.0).clamp(0.0, 100.0) / 100.0) as f32,
            mix_orig: (number(C::MixWithOriginal, 0.0).clamp(0.0, 100.0) / 100.0) as f32,
            store: params.store(),
        }
    }
}

struct Passes<'a> {
    rt: &'a Runtime,
    format: wgpu::TextureFormat,
}

impl Passes<'_> {
    fn kernel(&self, entry: &'static str) -> Result<Arc<Kernel>, RenderError> {
        let key = KernelKey {
            owner: Arc::from(ID),
            entry: Arc::from(entry),
            variant: gpu::format_key(self.format),
        };
        self.rt.kernel(&key, || {
            let format = crate::blur::format_name(self.format)?;
            Ok(KernelSource {
                label: "bae.effects.bcc_median",
                wgsl: [crate::common::STORED, WGSL]
                    .concat()
                    .replace("WORKING_FORMAT", format),
                entry,
                bindings: vec![
                    (0, Binding::Uniform(UNIFORM)),
                    (1, Binding::Texture),
                    (2, Binding::Storage(self.format)),
                ],
                workgroup: [16, 8, 1],
            })
        })
    }

    fn by_channel(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel("median_by_channel")
    }

    fn by_channel_5x5(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel("median_by_channel_5x5")
    }

    fn by_channel_3x3(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel("median_by_channel_3x3")
    }

    fn by_channel_2x2(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel("median_by_channel_2x2")
    }

    fn argb_sep(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel("median_argb_sep")
    }

    fn argb_sep_5x5(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel("median_argb_sep_5x5")
    }
}

/// Compiles the `BCC Median` compute pipelines ahead of their first use.
#[allow(dead_code)] // Wired into project warmup during integration.
pub(crate) fn prewarm(rt: &Runtime, format: wgpu::TextureFormat) -> Result<(), RenderError> {
    let passes = Passes { rt, format };
    passes.by_channel()?;
    passes.by_channel_5x5()?;
    passes.by_channel_3x3()?;
    passes.by_channel_2x2()?;
    passes.argb_sep()?;
    passes.argb_sep_5x5()?;
    Ok(())
}

fn alpha_mode(alpha: ImageAlpha) -> u32 {
    match alpha {
        ImageAlpha::Premultiplied => 0,
        ImageAlpha::Straight => 1,
        ImageAlpha::Opaque => 2,
    }
}

fn render_median(
    target: &mut dyn EffectTarget,
    look: &Look,
    input: &GpuImage,
    roi: IRect,
) -> Result<GpuImage, RenderError> {
    let out_rect = roi.intersect(&input.rect);
    if out_rect.is_empty() {
        return Ok(input.clone());
    }
    if look.is_identity()
        && out_rect == input.rect
        && input.alpha == ImageAlpha::Premultiplied
        && look.store == Store::All
    {
        return Ok(input.clone());
    }

    let rt = gpu::runtime(target.gpu());
    let passes = Passes {
        rt: &rt,
        format: target.format(),
    };
    let is_half_level = (look.level_frac - 0.5).abs() < 1e-5;
    let kernel = if look.mode == 3 {
        if is_half_level && look.wid_x == 5 && look.len_y == 5 {
            passes.argb_sep_5x5()?
        } else {
            passes.argb_sep()?
        }
    } else if is_half_level && look.wid_x == 5 && look.len_y == 5 {
        passes.by_channel_5x5()?
    } else if is_half_level && look.wid_x == 3 && look.len_y == 3 {
        passes.by_channel_3x3()?
    } else if is_half_level && look.wid_x == 2 && look.len_y == 2 {
        passes.by_channel_2x2()?
    } else {
        passes.by_channel()?
    };
    let out = target.allocate(out_rect, 1.0)?;

    let is_eight_bit = u32::from(matches!(look.store, Store::Cut | Store::Whole8));
    let mut w = UniformWriter::with_size(UNIFORM as usize);
    w.i32s(
        0,
        &[
            out_rect.x0,
            out_rect.y0,
            out_rect.width() as i32,
            out_rect.height() as i32,
        ],
    )
    .i32s(
        16,
        &[input.rect.x0, input.rect.y0, input.rect.x1, input.rect.y1],
    )
    .u32(32, input.origin[0])
    .u32(36, input.origin[1])
    .u32(40, alpha_mode(input.alpha))
    .u32(44, look.store as u32)
    .i32s(48, &[look.wid_x, look.len_y, look.ox0(), look.oy0()])
    .u32(64, look.channel)
    .u32(68, u32::from(look.preserve_alpha))
    .u32(72, is_eight_bit)
    .u32(76, 0)
    .f32s(80, &[look.level_frac, look.mix_orig, 0.0, 0.0]);

    let offset = gpu::push_uniform(&rt, &w);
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
        &[offset],
        out_rect.size(),
    );
    Ok(out)
}

impl TargetEffect for Median {
    fn encode(
        &self,
        target: &mut dyn EffectTarget,
        params: &EffectParams<'_>,
        input: &GpuImage,
        output_roi: IRect,
    ) -> Result<GpuImage, RenderError> {
        let look = self.look(params);
        in_texel_space(target, params, input, output_roi, |target, input, roi| {
            render_median(target, &look, input, roi)
        })
    }
}

impl Effect for Median {
    fn def(&self) -> &EffectDef {
        &self.def
    }

    fn same_in_parts(&self) -> bool {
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
        let ox_left = -look.ox0();
        let ox_right = look.wid_x - 1 - ox_left;
        let oy_top = -look.oy0();
        let oy_bottom = look.len_y - 1 - oy_top;
        IRect::new(
            output_roi.x0.saturating_sub(ox_left),
            output_roi.y0.saturating_sub(oy_top),
            output_roi.x1.saturating_add(ox_right),
            output_roi.y1.saturating_add(oy_bottom),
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

impl Effect for BccMedian {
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

impl TargetEffect for BccMedian {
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
            label: Some("test.bcc_median.in"),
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
            label: Some("test.bcc_median.readback"),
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
        median: &BccMedian,
        instance: &RenderEffect,
        layer_bounds: IRect,
        scale: f64,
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
        ep.float = float_store;
        ep.whole = !float_store;
        let out = target
            .render(median, &ep, &input, out_roi)
            .expect("render bcc_median");
        target.finish().expect("finish");
        readback_rgba32f(gpu, &out)
    }

    #[test]
    fn stand_in_resolves_locked_square_and_rejects_unsupported() {
        let def = controls::tests::bcc_median_plugin();
        let median = BccMedian::of(&def).expect("stand-in");
        let path: bae_model::PrimPath = "/comp/layers/l1/effects/e1".parse().unwrap();

        let ok = RenderEffect {
            path: path.clone(),
            effect: "BCC3Median".into(),
            enabled: true,
            params: vec![
                (801, Value::Float(5.0)),
                (806, Value::Float(5.0)),
                (854, Value::Bool(true)),
                (11010069, Value::Vec2([1080.0, 1080.0])),
                (6356997, Value::Vec2([1080.0, 1080.0])),
            ],
        };
        let resolved = median.resolve_alias_by_keys(&ok, &mut |_| Vec::new());
        assert_eq!(resolved.as_ref().map(|(_, r)| r.effect.as_str()), Some(ID));

        let rotated = RenderEffect {
            path,
            effect: "BCC3Median".into(),
            enabled: true,
            params: vec![(805, Value::Float(45.0))],
        };
        assert!(
            median
                .resolve_alias_by_keys(&rotated, &mut |_| Vec::new())
                .is_none()
        );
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
    fn gpu_exact_impulse_removal_hdr_and_alpha_modes() {
        let Ok(gpu) = bae_gpu::GpuContext::new_headless(Default::default()) else {
            return;
        };
        let def = controls::tests::bcc_median_plugin();
        let median = BccMedian::of(&def).expect("stand-in");
        let path: bae_model::PrimPath = "/comp/layers/l1/effects/e1".parse().unwrap();
        let rect = IRect::new(0, 0, 32, 32);

        // Uniform HDR background [1.6, 1.2, 0.8, 1.0] with a single black impulse at (16, 16)
        // and a transparent cutout on the right half (x >= 24).
        let mut pixels = vec![[1.6_f32, 1.2, 0.8, 1.0]; 32 * 32];
        pixels[16 * 32 + 16] = [0.0, 0.0, 0.0, 1.0];
        for y in 0..32 {
            for x in 24..32 {
                pixels[y * 32 + x] = [0.0, 0.0, 0.0, 0.0];
            }
        }

        // 1. Pixel Selected by Channel (L=3, W=3, 32f): impulse removed, HDR preserved.
        let inst_by_chan = RenderEffect {
            path: path.clone(),
            effect: ID.into(),
            enabled: true,
            params: vec![
                (801, Value::Float(3.0)),
                (806, Value::Float(3.0)),
                (854, Value::Bool(true)),
                (803, Value::Bool(true)),
            ],
        };
        let out_by_chan = render_on_gpu(
            &gpu,
            &median,
            &inst_by_chan,
            rect,
            1.0,
            true,
            &pixels,
            rect,
            [32, 32],
            rect,
        );
        let center = out_by_chan[16 * 32 + 16];
        assert!(
            (center[0] - 1.6).abs() < 1e-4,
            "HDR R preserved: {center:?}"
        );
        assert!(
            (center[1] - 1.2).abs() < 1e-4,
            "HDR G preserved: {center:?}"
        );
        assert!(
            (center[2] - 0.8).abs() < 1e-4,
            "HDR B preserved: {center:?}"
        );
        // At (23, 16): Preserve Alpha = true keeps original alpha 1.0.
        assert!((out_by_chan[16 * 32 + 23][3] - 1.0).abs() < 1e-4);

        // 2. Preserve Alpha = false with 5x5: (23, 16) sees 15 opaque + 10 transparent -> stays opaque,
        //    while (24, 16) sees 10 opaque + 15 transparent -> becomes transparent.
        let inst_no_pa = RenderEffect {
            path: path.clone(),
            effect: ID.into(),
            enabled: true,
            params: vec![
                (801, Value::Float(5.0)),
                (806, Value::Float(5.0)),
                (854, Value::Bool(true)),
                (803, Value::Bool(false)),
            ],
        };
        let out_no_pa = render_on_gpu(
            &gpu,
            &median,
            &inst_no_pa,
            rect,
            1.0,
            true,
            &pixels,
            rect,
            [32, 32],
            rect,
        );
        assert!((out_no_pa[16 * 32 + 23][3] - 1.0).abs() < 1e-4);
        assert!(out_no_pa[16 * 32 + 24][3].abs() < 1e-4);

        // 3. Mode = A R G B Separately (L=3, 32f): clamps HDR channels to 1.0 and quantizes to /255.
        let inst_sep = RenderEffect {
            path,
            effect: ID.into(),
            enabled: true,
            params: vec![
                (852, Value::Int(3)),
                (801, Value::Float(3.0)),
                (806, Value::Float(3.0)),
                (854, Value::Bool(true)),
            ],
        };
        let out_sep = render_on_gpu(
            &gpu,
            &median,
            &inst_sep,
            rect,
            1.0,
            true,
            &pixels,
            rect,
            [32, 32],
            rect,
        );
        let sep_center = out_sep[16 * 32 + 16];
        assert!((sep_center[0] - 1.0).abs() < 1e-4);
        assert!((sep_center[1] - 1.0).abs() < 1e-4);
        assert!((sep_center[2] - 204.0 / 255.0).abs() < 1e-4);
    }

    #[test]
    fn gpu_cropped_roi_matches_full_frame_bit_for_bit_and_scales_cleanly() {
        let Ok(gpu) = bae_gpu::GpuContext::new_headless(Default::default()) else {
            return;
        };
        let def = controls::tests::bcc_median_plugin();
        let median = BccMedian::of(&def).expect("stand-in");
        let path: bae_model::PrimPath = "/comp/layers/l1/effects/e1".parse().unwrap();
        let full = IRect::new(0, 0, 128, 128);

        // Synthetic textured image with impulses and varying alpha.
        let mut pixels = vec![[0.0_f32; 4]; 128 * 128];
        for y in 0..128usize {
            for x in 0..128usize {
                let h = ((x * 73856093) ^ (y * 19349663)) & 255;
                let impulse = h < 12;
                let r = if impulse { 1.0 } else { (x as f32) / 127.0 };
                let g = if impulse { 0.0 } else { (y as f32) / 127.0 };
                let b = ((x ^ y) as f32) / 127.0;
                let a = if x < 16 { x as f32 / 15.0 } else { 1.0 };
                pixels[y * 128 + x] = [r * a, g * a, b * a, a];
            }
        }

        for mode in [2i64, 3i64] {
            let inst = RenderEffect {
                path: path.clone(),
                effect: ID.into(),
                enabled: true,
                params: vec![
                    (852, Value::Int(mode)),
                    (801, Value::Float(5.0)),
                    (806, Value::Float(5.0)),
                    (854, Value::Bool(true)),
                    (803, Value::Bool(false)),
                    (520, Value::Float(25.0)),
                ],
            };
            let full_out = render_on_gpu(
                &gpu,
                &median,
                &inst,
                full,
                1.0,
                true,
                &pixels,
                full,
                [128, 128],
                full,
            );

            // Render both an interior crop and a border-touching crop using only `input_roi`.
            for crop in [IRect::new(24, 30, 88, 94), IRect::new(0, 0, 48, 40)] {
                let ep = EffectParams::new(&inst);
                let needed = median.0.input_roi(&ep, crop).intersect(&full);
                let [nw, nh] = needed.size();
                let mut cropped_in = Vec::with_capacity((nw * nh) as usize);
                for y in needed.y0..needed.y1 {
                    for x in needed.x0..needed.x1 {
                        cropped_in.push(pixels[(y as usize) * 128 + (x as usize)]);
                    }
                }
                let crop_out = render_on_gpu(
                    &gpu,
                    &median,
                    &inst,
                    full,
                    1.0,
                    true,
                    &cropped_in,
                    needed,
                    [nw, nh],
                    crop,
                );
                let [cw, ch] = crop.size();
                for cy in 0..ch {
                    for cx in 0..cw {
                        let a = crop_out[(cy * cw + cx) as usize];
                        let b = full_out
                            [((crop.y0 as u32 + cy) * 128 + (crop.x0 as u32 + cx)) as usize];
                        for ch_i in 0..4 {
                            assert_eq!(
                                a[ch_i].to_bits(),
                                b[ch_i].to_bits(),
                                "mode={mode} crop={crop:?} at ({cx},{cy}) ch={ch_i}: {a:?} vs {b:?}"
                            );
                        }
                    }
                }
            }
        }

        // Half and quarter resolution (`params.scale = 0.5 / 0.25`) scale kernel size cleanly.
        let inst_scale = RenderEffect {
            path,
            effect: ID.into(),
            enabled: true,
            params: vec![
                (801, Value::Float(8.0)),
                (806, Value::Float(8.0)),
                (854, Value::Bool(true)),
            ],
        };
        let half_rect = IRect::new(0, 0, 64, 64);
        let half_in = vec![[0.4_f32, 0.5, 0.6, 1.0]; 64 * 64];
        let half_out = render_on_gpu(
            &gpu,
            &median,
            &inst_scale,
            full,
            0.5,
            false,
            &half_in,
            full,
            [64, 64],
            half_rect,
        );
        assert_eq!(half_out.len(), 64 * 64);
        assert!((half_out[32 * 64 + 32][1] - 0.5).abs() < 0.01);

        let qtr_rect = IRect::new(0, 0, 32, 32);
        let qtr_in = vec![[0.4_f32, 0.5, 0.6, 1.0]; 32 * 32];
        let qtr_out = render_on_gpu(
            &gpu,
            &median,
            &inst_scale,
            full,
            0.25,
            false,
            &qtr_in,
            full,
            [32, 32],
            qtr_rect,
        );
        assert_eq!(qtr_out.len(), 32 * 32);
        assert!((qtr_out[16 * 32 + 16][1] - 0.5).abs() < 0.01);
    }

    #[test]
    fn gpu_channels_levels_asymmetric_mix_and_8u_clamping() {
        let Ok(gpu) = bae_gpu::GpuContext::new_headless(Default::default()) else {
            return;
        };
        let def = controls::tests::bcc_median_plugin();
        let median = BccMedian::of(&def).expect("stand-in");
        let path: bae_model::PrimPath = "/comp/layers/l1/effects/e1".parse().unwrap();
        let rect = IRect::from_size(32, 32);

        // Diagonal RGB stripes (3 colors with distinct R/G/B/Luma/Lightness ranks) + 5px square.
        let mut pixels = vec![[0.15_f32, 0.15, 0.15, 1.0]; 32 * 32];
        for y in 0..16usize {
            for x in 0..32usize {
                pixels[y * 32 + x] = match (x + y) % 3 {
                    0 => [0.95, 0.20, 0.20, 1.0],
                    1 => [0.20, 0.95, 0.20, 1.0],
                    _ => [0.20, 0.20, 0.95, 1.0],
                };
            }
        }
        for y in 20..25usize {
            for x in 12..17usize {
                pixels[y * 32 + x] = [0.95, 0.85, 0.25, 1.0];
            }
        }

        // Verify all 5 calibrated channels run and differentiate ranking on RGB stripes.
        let mut stripe_outputs = Vec::new();
        for ch in [1i64, 2, 7, 8, 9] {
            let inst = RenderEffect {
                path: path.clone(),
                effect: ID.into(),
                enabled: true,
                params: vec![
                    (851, Value::Int(ch)),
                    (801, Value::Float(3.0)),
                    (806, Value::Float(3.0)),
                    (854, Value::Bool(true)),
                ],
            };
            let out = render_on_gpu(
                &gpu,
                &median,
                &inst,
                rect,
                1.0,
                true,
                &pixels,
                rect,
                [32, 32],
                rect,
            );
            stripe_outputs.push(out[8 * 32 + 16]);
        }
        // Under Luminance (1), red [0.95,0.2,0.2] has middle luma vs green (high) and blue (low).
        assert!(stripe_outputs[0][0] > 0.9 && stripe_outputs[0][1] < 0.3);
        // Under Red (7), two channels tie at 0.20 (low), so median red is 0.20.
        assert!(stripe_outputs[2][0] < 0.3);

        // Verify Median Level 25 / 50 / 75 monotonically grow the 5x5 yellow square survival area.
        let count_yellow = |out: &[[f32; 4]]| {
            (18..27usize)
                .flat_map(|y| (10..19usize).map(move |x| (x, y)))
                .filter(|&(x, y)| out[y * 32 + x][0] > 0.5)
                .count()
        };
        let mut counts = Vec::new();
        for level in [25.0_f64, 50.0, 75.0] {
            let inst = RenderEffect {
                path: path.clone(),
                effect: ID.into(),
                enabled: true,
                params: vec![
                    (801, Value::Float(3.0)),
                    (806, Value::Float(3.0)),
                    (854, Value::Bool(true)),
                    (802, Value::Float(level)),
                ],
            };
            let out = render_on_gpu(
                &gpu,
                &median,
                &inst,
                rect,
                1.0,
                true,
                &pixels,
                rect,
                [32, 32],
                rect,
            );
            counts.push(count_yellow(&out));
        }
        assert_eq!(counts, vec![9, 21, 25]);

        // Verify asymmetric kernels: L=5,W=1 trims top/bottom rows; L=1,W=5 trims left/right cols.
        let inst_v = RenderEffect {
            path: path.clone(),
            effect: ID.into(),
            enabled: true,
            params: vec![
                (801, Value::Float(5.0)),
                (806, Value::Float(1.0)),
                (854, Value::Bool(false)),
            ],
        };
        let out_v = render_on_gpu(
            &gpu,
            &median,
            &inst_v,
            rect,
            1.0,
            true,
            &pixels,
            rect,
            [32, 32],
            rect,
        );
        assert_eq!(count_yellow(&out_v), 15);
        assert!(out_v[20 * 32 + 14][0] < 0.5 && out_v[22 * 32 + 12][0] > 0.5);

        let inst_h = RenderEffect {
            path: path.clone(),
            effect: ID.into(),
            enabled: true,
            params: vec![
                (801, Value::Float(1.0)),
                (806, Value::Float(5.0)),
                (854, Value::Bool(false)),
            ],
        };
        let out_h = render_on_gpu(
            &gpu,
            &median,
            &inst_h,
            rect,
            1.0,
            true,
            &pixels,
            rect,
            [32, 32],
            rect,
        );
        assert_eq!(count_yellow(&out_h), 15);
        assert!(out_h[22 * 32 + 12][0] < 0.5 && out_h[20 * 32 + 14][0] > 0.5);

        // Verify Mix with Original = 100% is exact identity and 8-bit Rgba16Float clamps to [0, 1].
        let inst_mix100 = RenderEffect {
            path: path.clone(),
            effect: ID.into(),
            enabled: true,
            params: vec![
                (801, Value::Float(5.0)),
                (854, Value::Bool(true)),
                (520, Value::Float(100.0)),
            ],
        };
        let out_id = render_on_gpu(
            &gpu,
            &median,
            &inst_mix100,
            rect,
            1.0,
            true,
            &pixels,
            rect,
            [32, 32],
            rect,
        );
        assert_eq!(out_id, pixels);

        let inst_8u = RenderEffect {
            path,
            effect: ID.into(),
            enabled: true,
            params: vec![(801, Value::Float(5.0)), (854, Value::Bool(true))],
        };
        let mut t16 = Standalone::new(gpu.clone(), wgpu::TextureFormat::Rgba16Float);
        let in16 = make_rgba16f_image(&gpu, rect, [32, 32], 1.0, &pixels);
        let mut ep8 = EffectParams::new(&inst_8u);
        ep8.layer_bounds = rect;
        ep8.float = false;
        ep8.whole = true;
        let out16 = t16.render(&median, &ep8, &in16, rect).expect("render 8u");
        t16.finish().expect("finish 8u");
        let px16 = readback_rgba16f(&gpu, &out16);
        assert!(
            px16.iter()
                .all(|p| p.iter().all(|&c| (0.0..=1.0).contains(&c)))
        );
    }

    fn make_rgba16f_image(
        gpu: &Arc<bae_gpu::GpuContext>,
        rect: IRect,
        tex_size: [u32; 2],
        pixel_scale: f64,
        pixels: &[[f32; 4]],
    ) -> GpuImage {
        let [w, h] = tex_size;
        let tex = gpu.device().create_texture(&wgpu::TextureDescriptor {
            label: Some("test.bcc_median.in16"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: crate::target::IMAGE_USAGE,
            view_formats: &[],
        });
        let mut bytes = Vec::with_capacity(pixels.len() * 8);
        for p in pixels {
            for &c in p {
                bytes.extend_from_slice(&half::f16::from_f32(c).to_le_bytes());
            }
        }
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
        let mut img = Standalone::image(tex, rect, ImageAlpha::Premultiplied);
        img.pixel_scale = pixel_scale;
        img
    }

    fn readback_rgba16f(gpu: &Arc<bae_gpu::GpuContext>, img: &GpuImage) -> Vec<[f32; 4]> {
        let [w, h] = img.texel_size();
        let bytes_per_row = (w * 8).div_ceil(256) * 256;
        let buf = gpu.device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("test.bcc_median.readback16"),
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
                let off = row_start + (x * 8) as usize;
                let r = half::f16::from_le_bytes(data[off..off + 2].try_into().unwrap()).to_f32();
                let g =
                    half::f16::from_le_bytes(data[off + 2..off + 4].try_into().unwrap()).to_f32();
                let b =
                    half::f16::from_le_bytes(data[off + 4..off + 6].try_into().unwrap()).to_f32();
                let a =
                    half::f16::from_le_bytes(data[off + 6..off + 8].try_into().unwrap()).to_f32();
                out.push([r, g, b, a]);
            }
        }
        drop(data);
        buf.unmap();
        out
    }
}
