//! Deterministic separable inside-edge box unsharp mask BAE draws for BorisFX
//! `BCC Unsharp Mask` (`BCC3Unsharp Mask`, `BCCUnsharpenMask.aex`) where it is
//! installed: an independent clean-room GPU implementation calibrated against the
//! plug-in's public controls (`docs/effects/bcc-unsharp.md` has the accuracy and
//! timing measurements).
//!
//! Modes handled by the plug-in alone (`Compare Mode != Off`, `PixelChooser != Off`,
//! `View Mask / Matte == true`, `Render Legacy PixelChooser == true`,
//! `Legacy PixelChooser != Off`, non-normal `Apply Mode`, unrecognized popup choices,
//! or unknown non-default controls) are checked in [`controls`]: an effect that uses
//! any of them falls back to the plug-in from its first frame to its last.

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

/// Registry identifier for BAE's clean-room `BCC Unsharp Mask` stand-in.
pub const ID: &str = "bae.effects/bcc-unsharp";

const WGSL: bae_gpu::Wgsl = crate::wgsl!("bcc_unsharp.wgsl");
const UNIFORM: u32 = 112;
const MAX_TILED_R: i32 = 64;
const MAX_RING_R: i32 = 15;
const TILE_X_H: u32 = 512;

/// BorisFX `BCC Unsharp Mask` as BAE draws it: in the registry ([`ID`]) for no
/// plug-in, and for an installed one ([`Effect::stand_in`]) with its controls.
#[derive(Debug)]
pub struct BccUnsharpMask(Arc<Unsharp>);

#[derive(Debug)]
struct Unsharp {
    def: EffectDef,
    controls: Option<Controls>,
}

impl Default for BccUnsharpMask {
    fn default() -> Self {
        Self::with(None)
    }
}

impl BccUnsharpMask {
    fn with(controls: Option<Controls>) -> Self {
        let def = EffectDef {
            match_name: ID.to_owned(),
            name: "BCC Unsharp Mask".to_owned(),
            category: String::new(),
            plugin: None,
            params: Vec::new(),
            thread_safe: true,
            gpu: true,
        };
        Self(Arc::new(Unsharp { def, controls }))
    }

    /// Stand-in for an installed BorisFX `BCC Unsharp Mask` effect definition.
    pub fn of(plugin: &EffectDef) -> Option<Self> {
        Some(Self::with(Some(Controls::of(plugin)?)))
    }
}

#[derive(Clone, Copy, Debug)]
struct Look {
    r_box: i32,
    amount: f64,
    threshold: f64,
    channel_mask: i32, // bit 0=R, bit 1=G, bit 2=B, bit 3=A
    flicker: i32,      // 1=Off, 2=1-2-1, 3=2-3-2, 4=1-1-1
    mix_orig: f64,
    store: Store,
}

impl Look {
    fn unsharp_noop(&self) -> bool {
        self.r_box <= 0
            || self.amount <= 0.0
            || (self.mix_orig - 100.0).abs() < 1e-6
            || self.channel_mask == 0
    }

    fn is_identity(&self) -> bool {
        self.unsharp_noop() && self.flicker == 1
    }

    fn amt_q(&self) -> i32 {
        (self.amount * 256.0 / 100.0).round() as i32
    }

    fn mix_q(&self) -> i32 {
        if self.mix_orig.abs() < 1e-6 {
            0
        } else {
            (self.mix_orig * 256.0 / 100.0).round() as i32
        }
    }
}

fn channel_mask(choice: i64) -> i32 {
    match choice {
        1 => 0b1111, // RGBA
        2 => 0b0111, // RGB
        3 => 0b1000, // Alpha
        4 => 0b0001, // Red
        5 => 0b0010, // Green
        6 => 0b0100, // Blue
        7 => 0b0011, // Red and Green
        8 => 0b0101, // Red and Blue
        9 => 0b0110, // Green and Blue
        _ => 0b1111,
    }
}

impl Unsharp {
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

        let scale = params.scale.max(1e-6);
        let radius = number(C::Radius, 1.0).clamp(0.0, 2000.0) * scale;
        let r_box = if radius > 0.0 {
            (radius * (7.0 / 6.0)).floor() as i32
        } else {
            0
        };

        Look {
            r_box,
            amount: number(C::Amount, 50.0).clamp(0.0, 2000.0),
            threshold: number(C::Threshold, 0.0).clamp(0.0, 255.0),
            channel_mask: channel_mask(choice(C::OutputChannels, 1)),
            flicker: choice(C::ReduceFlicker, 1).clamp(1, 4) as i32,
            mix_orig: number(C::MixWithOriginal, 0.0).clamp(-1000.0, 1000.0),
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
                label: "bae.effects.bcc_unsharp",
                wgsl: [crate::common::STORED, WGSL]
                    .concat()
                    .replace("WORKING_FORMAT", format),
                entry,
                bindings,
                workgroup,
            })
        })
    }

    fn box_h_tiled(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel(
            "box_h_tiled",
            [128, 1, 1],
            vec![
                (0, Binding::Uniform(UNIFORM)),
                (1, Binding::Texture),
                (3, Binding::Storage(self.format)),
            ],
        )
    }

    fn box_h_sliding(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel(
            "box_h_sliding",
            [64, 1, 1],
            vec![
                (0, Binding::Uniform(UNIFORM)),
                (1, Binding::Texture),
                (3, Binding::Storage(self.format)),
            ],
        )
    }

    fn box_v_unsharp_ring(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel(
            "box_v_unsharp_ring",
            [32, 1, 1],
            vec![
                (0, Binding::Uniform(UNIFORM)),
                (1, Binding::Texture),
                (2, Binding::Texture),
                (3, Binding::Storage(self.format)),
            ],
        )
    }

    fn box_v_unsharp(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel(
            "box_v_unsharp",
            [64, 1, 1],
            vec![
                (0, Binding::Uniform(UNIFORM)),
                (1, Binding::Texture),
                (2, Binding::Texture),
                (3, Binding::Storage(self.format)),
            ],
        )
    }

    fn reduce_flicker(&self) -> Result<Arc<Kernel>, RenderError> {
        self.kernel(
            "reduce_flicker",
            [16, 8, 1],
            vec![
                (0, Binding::Uniform(UNIFORM)),
                (1, Binding::Texture),
                (3, Binding::Storage(self.format)),
            ],
        )
    }
}

/// Compiles the `BCC Unsharp Mask` compute pipelines ahead of their first use.
#[allow(dead_code)] // Wired into project warmup during integration.
pub(crate) fn prewarm(rt: &Runtime, format: wgpu::TextureFormat) -> Result<(), RenderError> {
    let passes = Passes { rt, format };
    passes.box_h_tiled()?;
    passes.box_h_sliding()?;
    passes.box_v_unsharp_ring()?;
    passes.box_v_unsharp()?;
    passes.reduce_flicker()?;
    Ok(())
}

fn alpha_mode(alpha: ImageAlpha) -> i32 {
    match alpha {
        ImageAlpha::Premultiplied => 0,
        ImageAlpha::Straight => 1,
        ImageAlpha::Opaque => 2,
    }
}

#[allow(clippy::too_many_arguments)]
fn write_uniform(
    dst_rect: IRect,
    src_rect: IRect,
    orig_rect: IRect,
    src_origin: [u32; 2],
    orig_origin: [u32; 2],
    look: &Look,
    src_alpha: ImageAlpha,
    seg: i32,
    emit_raw: bool,
) -> UniformWriter {
    let is_eight = matches!(look.store, Store::Cut | Store::Whole8);
    let is_float = look.store == Store::All;
    let flags = i32::from(is_eight)
        | (i32::from(is_float) << 1)
        | (alpha_mode(src_alpha) << 2)
        | ((look.store as i32) << 4)
        | (i32::from(emit_raw) << 6);

    let amt_q = look.amt_q();
    let ti = look.threshold.round() as i32;
    let mix_q = look.mix_q();

    let gain = ((amt_q as f64) * 3.0 / 256.0) as f32;
    let t_val = if is_float {
        ((look.threshold + 1.0) / 256.0) as f32
    } else {
        (look.threshold / 255.0) as f32
    };
    let mix_f = if look.mix_orig.abs() < 1e-6 {
        0.0
    } else if is_float {
        (mix_q as f64 / 100.0) as f32
    } else {
        (look.mix_orig / 100.0) as f32
    };

    let mut w = UniformWriter::with_size(UNIFORM as usize);
    w.i32s(
        0,
        &[
            dst_rect.x0,
            dst_rect.y0,
            dst_rect.width() as i32,
            dst_rect.height() as i32,
        ],
    )
    .i32s(16, &[src_rect.x0, src_rect.y0, src_rect.x1, src_rect.y1])
    .i32s(
        32,
        &[orig_rect.x0, orig_rect.y0, orig_rect.x1, orig_rect.y1],
    )
    .u32(48, src_origin[0])
    .u32(52, src_origin[1])
    .u32(56, orig_origin[0])
    .u32(60, orig_origin[1])
    .i32s(64, &[look.r_box, seg, flags, look.channel_mask])
    .f32s(80, &[gain, t_val, mix_f, 0.0])
    .i32s(96, &[amt_q, ti, mix_q, look.flicker]);
    w
}

fn dispatch_groups(
    pass: &mut wgpu::ComputePass<'_>,
    kernel: &Kernel,
    group: &wgpu::BindGroup,
    offset: u32,
    groups: [u32; 3],
) {
    if groups.contains(&0) {
        return;
    }
    pass.set_pipeline(&kernel.pipeline);
    pass.set_bind_group(0, group, &[offset]);
    pass.dispatch_workgroups(groups[0], groups[1], groups[2]);
}

fn render_unsharp(
    target: &mut dyn EffectTarget,
    look: &Look,
    input: &GpuImage,
    roi: IRect,
) -> Result<GpuImage, RenderError> {
    let out_rect = roi.intersect(&input.rect);
    if out_rect.is_empty() {
        return Ok(input.clone());
    }
    if look.is_identity() {
        if out_rect == input.rect
            && input.alpha == ImageAlpha::Premultiplied
            && look.store == Store::All
        {
            return Ok(input.clone());
        }
        let pm = crate::common::premultiplied(target, input)?;
        if look.store == Store::All {
            return Ok(pm);
        }
        return crate::common::stored(target, &pm, look.store);
    }

    let rt = gpu::runtime(target.gpu());
    let passes = Passes {
        rt: &rt,
        format: target.format(),
    };

    // Unsharp is identity, only Reduce Flicker is active: run 3-tap directly on input.
    if look.unsharp_noop() {
        let out = target.allocate(out_rect, 1.0)?;
        let u = write_uniform(
            out_rect,
            input.rect,
            input.rect,
            input.origin,
            input.origin,
            look,
            input.alpha,
            1,
            true, // `from_orig = true` inside reduce_flicker
        );
        let off = gpu::push_uniform(&rt, &u);
        let k = passes.reduce_flicker()?;
        let g = rt.bind_group(
            &k,
            &[
                Resource::Uniform,
                Resource::View(&input.view),
                Resource::View(&out.view),
            ],
        );
        gpu::dispatch(target.compute_pass(), &k, &g, &[off], out_rect.size());
        return Ok(out);
    }

    let has_flicker = look.flicker != 1;
    let unsharp_rect = if has_flicker {
        IRect::new(
            out_rect.x0,
            (out_rect.y0 - 1).max(input.rect.y0),
            out_rect.x1,
            (out_rect.y1 + 1).min(input.rect.y1),
        )
    } else {
        out_rect
    };

    let tmp_h_rect = IRect::new(
        unsharp_rect.x0,
        (unsharp_rect.y0 - look.r_box).max(input.rect.y0),
        unsharp_rect.x1,
        (unsharp_rect.y1 + look.r_box).min(input.rect.y1),
    );
    let tmp_h = target.allocate(tmp_h_rect, 1.0)?;

    // Pass 1: Horizontal inside-edge box blur.
    if look.r_box <= MAX_TILED_R {
        let u_h = write_uniform(
            tmp_h_rect,
            input.rect,
            input.rect,
            input.origin,
            input.origin,
            look,
            input.alpha,
            1,
            false,
        );
        let off_h = gpu::push_uniform(&rt, &u_h);
        let k_h = passes.box_h_tiled()?;
        let g_h = rt.bind_group(
            &k_h,
            &[
                Resource::Uniform,
                Resource::View(&input.view),
                Resource::View(&tmp_h.view),
            ],
        );
        let [tw, th] = tmp_h_rect.size();
        dispatch_groups(
            target.compute_pass(),
            &k_h,
            &g_h,
            off_h,
            [tw.div_ceil(TILE_X_H), th, 1],
        );
    } else {
        let seg_h = (2 * look.r_box + 1).clamp(64, 256);
        let u_h = write_uniform(
            tmp_h_rect,
            input.rect,
            input.rect,
            input.origin,
            input.origin,
            look,
            input.alpha,
            seg_h,
            false,
        );
        let off_h = gpu::push_uniform(&rt, &u_h);
        let k_h = passes.box_h_sliding()?;
        let g_h = rt.bind_group(
            &k_h,
            &[
                Resource::Uniform,
                Resource::View(&input.view),
                Resource::View(&tmp_h.view),
            ],
        );
        let [tw, th] = tmp_h_rect.size();
        dispatch_groups(
            target.compute_pass(),
            &k_h,
            &g_h,
            off_h,
            [th.div_ceil(64), tw.div_ceil(seg_h as u32), 1],
        );
    }

    // Pass 2: Coalesced O(1) vertical sliding-window box blur fused with unsharp mask.
    let unsharp_out = target.allocate(unsharp_rect, 1.0)?;
    let seg_v = (2 * look.r_box + 1).clamp(96, 192);
    let u_v = write_uniform(
        unsharp_rect,
        tmp_h_rect,
        input.rect,
        tmp_h.origin,
        input.origin,
        look,
        input.alpha,
        seg_v,
        has_flicker,
    );
    let off_v = gpu::push_uniform(&rt, &u_v);
    let [uw, uh] = unsharp_rect.size();
    let (k_v, wg_x) =
        if look.r_box <= MAX_RING_R && target.format() == wgpu::TextureFormat::Rgba32Float {
            (passes.box_v_unsharp_ring()?, uw.div_ceil(32))
        } else {
            (passes.box_v_unsharp()?, uw.div_ceil(64))
        };
    let g_v = rt.bind_group(
        &k_v,
        &[
            Resource::Uniform,
            Resource::View(&tmp_h.view),
            Resource::View(&input.view),
            Resource::View(&unsharp_out.view),
        ],
    );
    dispatch_groups(
        target.compute_pass(),
        &k_v,
        &g_v,
        off_v,
        [wg_x, uh.div_ceil(seg_v as u32), 1],
    );

    if !has_flicker {
        return Ok(unsharp_out);
    }

    // Pass 3: Optional vertical 3-tap Reduce Flicker filter.
    let out = target.allocate(out_rect, 1.0)?;
    let u_f = write_uniform(
        out_rect,
        unsharp_rect,
        input.rect,
        unsharp_out.origin,
        input.origin,
        look,
        ImageAlpha::Premultiplied,
        1,
        false,
    );
    let off_f = gpu::push_uniform(&rt, &u_f);
    let k_f = passes.reduce_flicker()?;
    let g_f = rt.bind_group(
        &k_f,
        &[
            Resource::Uniform,
            Resource::View(&unsharp_out.view),
            Resource::View(&out.view),
        ],
    );
    gpu::dispatch(target.compute_pass(), &k_f, &g_f, &[off_f], out_rect.size());
    Ok(out)
}

impl TargetEffect for Unsharp {
    fn encode(
        &self,
        target: &mut dyn EffectTarget,
        params: &EffectParams<'_>,
        input: &GpuImage,
        output_roi: IRect,
    ) -> Result<GpuImage, RenderError> {
        let look = self.look(params);
        in_texel_space(target, params, input, output_roi, |target, input, roi| {
            render_unsharp(target, &look, input, roi)
        })
    }
}

impl Effect for Unsharp {
    fn def(&self) -> &EffectDef {
        &self.def
    }

    fn filters_transformed_vectors(&self, _instance: &RenderEffect) -> bool {
        true
    }

    fn near_in_parts(&self) -> bool {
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
        let rx = if look.unsharp_noop() { 0 } else { look.r_box };
        let ry = rx + i32::from(look.flicker != 1);
        IRect::new(
            output_roi.x0.saturating_sub(rx),
            output_roi.y0.saturating_sub(ry),
            output_roi.x1.saturating_add(rx),
            output_roi.y1.saturating_add(ry),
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

impl Effect for BccUnsharpMask {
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

impl TargetEffect for BccUnsharpMask {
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
            label: Some("test.bcc_unsharp.in"),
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

    fn make_rgba16f_image(
        gpu: &Arc<bae_gpu::GpuContext>,
        rect: IRect,
        tex_size: [u32; 2],
        pixel_scale: f64,
        pixels: &[[f32; 4]],
    ) -> GpuImage {
        let [w, h] = tex_size;
        let tex = gpu.device().create_texture(&wgpu::TextureDescriptor {
            label: Some("test.bcc_unsharp.in16"),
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

    fn readback_rgba32f(gpu: &Arc<bae_gpu::GpuContext>, img: &GpuImage) -> Vec<[f32; 4]> {
        let [w, h] = img.texel_size();
        let bytes_per_row = (w * 16).div_ceil(256) * 256;
        let buf = gpu.device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("test.bcc_unsharp.readback"),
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

    fn readback_rgba16f(gpu: &Arc<bae_gpu::GpuContext>, img: &GpuImage) -> Vec<[f32; 4]> {
        let [w, h] = img.texel_size();
        let bytes_per_row = (w * 8).div_ceil(256) * 256;
        let buf = gpu.device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("test.bcc_unsharp.readback16"),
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

    #[allow(clippy::too_many_arguments)]
    fn render_on_gpu(
        gpu: &Arc<bae_gpu::GpuContext>,
        unsharp: &BccUnsharpMask,
        instance: &RenderEffect,
        layer_bounds: IRect,
        scale: f64,
        float_store: bool,
        in_pixels: &[[f32; 4]],
        in_rect: IRect,
        in_tex_size: [u32; 2],
        out_roi: IRect,
    ) -> Vec<[f32; 4]> {
        let fmt = if float_store {
            wgpu::TextureFormat::Rgba32Float
        } else {
            wgpu::TextureFormat::Rgba16Float
        };
        let mut target = Standalone::new(gpu.clone(), fmt);
        let input = if float_store {
            make_rgba32f_image(gpu, in_rect, in_tex_size, 1.0 / scale, in_pixels)
        } else {
            make_rgba16f_image(gpu, in_rect, in_tex_size, 1.0 / scale, in_pixels)
        };
        let mut ep = EffectParams::new(instance);
        ep.layer_bounds = layer_bounds;
        ep.scale = scale;
        ep.float = float_store;
        ep.whole = !float_store;
        let out = target
            .render(unsharp, &ep, &input, out_roi)
            .expect("render bcc_unsharp");
        target.finish().expect("finish");
        if float_store {
            readback_rgba32f(gpu, &out)
        } else {
            readback_rgba16f(gpu, &out)
        }
    }

    #[test]
    fn stand_in_resolves_supported_and_rejects_unsupported() {
        let def = controls::tests::bcc_unsharp_plugin();
        let unsharp = BccUnsharpMask::of(&def).expect("stand-in");
        let path: bae_model::PrimPath = "/comp/layers/l1/effects/e1".parse().unwrap();

        let ok = RenderEffect {
            path: path.clone(),
            effect: "BCC3Unsharp Mask".into(),
            enabled: true,
            params: vec![
                (2, Value::Float(12.0)),
                (3, Value::Float(12.0)),
                (4, Value::Float(0.0)),
                (5, Value::Int(1)),
                (6, Value::Float(0.0)),
                (7, Value::Int(1)),
                (11010069, Value::Vec2([1080.0, 1080.0])),
                (956, Value::Vec2([1080.0, 1080.0])),
            ],
        };
        let resolved = unsharp.resolve_alias_by_keys(&ok, &mut |_| Vec::new());
        assert_eq!(resolved.as_ref().map(|(_, r)| r.effect.as_str()), Some(ID));

        let with_pc = RenderEffect {
            path,
            effect: "BCC3Unsharp Mask".into(),
            enabled: true,
            params: vec![(11010055, Value::Int(2))],
        };
        assert!(
            unsharp
                .resolve_alias_by_keys(&with_pc, &mut |_| Vec::new())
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
    fn gpu_roi_invariance_and_half_quarter_scale() {
        let Ok(gpu) = bae_gpu::GpuContext::new_headless(Default::default()) else {
            return;
        };
        let def = controls::tests::bcc_unsharp_plugin();
        let unsharp = BccUnsharpMask::of(&def).expect("stand-in");
        let path: bae_model::PrimPath = "/comp/layers/l1/effects/e1".parse().unwrap();
        let full = IRect::new(0, 0, 160, 160);

        let mut pixels = vec![[0.0_f32; 4]; 160 * 160];
        for y in 0..160usize {
            for x in 0..160usize {
                let edge = if x >= 80 { 0.8 } else { 0.2 };
                let wave = 0.1 * ((x as f32 * 0.25).sin() * (y as f32 * 0.2).cos());
                let r = (edge + wave).clamp(0.0, 1.0);
                let g = (0.5 + 0.3 * ((y as f32) / 159.0 - 0.5)).clamp(0.0, 1.0);
                let b = if (x / 8 + y / 8) % 2 == 0 { 0.7 } else { 0.3 };
                let a = if x < 16 {
                    x as f32 / 15.0
                } else if x > 140 && y > 120 {
                    0.5
                } else {
                    1.0
                };
                pixels[y * 160 + x] = [r * a, g * a, b * a, a];
            }
        }

        // Test tiled H path (R=12 -> r_box=14), sliding H path (R=120 -> r_box=140), and Reduce Flicker.
        for (radius, flicker) in [(12.0_f64, 1i64), (12.0, 2), (120.0, 1), (40.0, 3)] {
            for float_store in [false, true] {
                let inst = RenderEffect {
                    path: path.clone(),
                    effect: ID.into(),
                    enabled: true,
                    params: vec![
                        (2, Value::Float(radius)),
                        (3, Value::Float(80.0)),
                        (4, Value::Float(5.0)),
                        (5, Value::Int(1)),
                        (7, Value::Int(flicker)),
                    ],
                };
                let full_out = render_on_gpu(
                    &gpu,
                    &unsharp,
                    &inst,
                    full,
                    1.0,
                    float_store,
                    &pixels,
                    full,
                    [160, 160],
                    full,
                );

                for crop in [IRect::new(28, 32, 100, 112), IRect::new(0, 0, 56, 48)] {
                    let ep = EffectParams::new(&inst);
                    let needed = unsharp.0.input_roi(&ep, crop).intersect(&full);
                    let [nw, nh] = needed.size();
                    let mut cropped_in = Vec::with_capacity((nw * nh) as usize);
                    for y in needed.y0..needed.y1 {
                        for x in needed.x0..needed.x1 {
                            cropped_in.push(pixels[(y as usize) * 160 + (x as usize)]);
                        }
                    }
                    let crop_out = render_on_gpu(
                        &gpu,
                        &unsharp,
                        &inst,
                        full,
                        1.0,
                        float_store,
                        &cropped_in,
                        needed,
                        [nw, nh],
                        crop,
                    );
                    let [cw, ch] = crop.size();
                    let tol = if !float_store { 0.0 } else { 1e-4 };
                    for cy in 0..ch {
                        for cx in 0..cw {
                            let a = crop_out[(cy * cw + cx) as usize];
                            let b = full_out
                                [((crop.y0 as u32 + cy) * 160 + (crop.x0 as u32 + cx)) as usize];
                            for ch_i in 0..4 {
                                if tol == 0.0 {
                                    assert_eq!(
                                        a[ch_i].to_bits(),
                                        b[ch_i].to_bits(),
                                        "R={radius} rf={flicker} f32={float_store} crop={crop:?} ({cx},{cy}) ch={ch_i}: {a:?} vs {b:?}"
                                    );
                                } else {
                                    assert!(
                                        (a[ch_i] - b[ch_i]).abs() <= tol,
                                        "R={radius} rf={flicker} f32={float_store} crop={crop:?} ({cx},{cy}) ch={ch_i}: {a:?} vs {b:?}"
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }

        // Half and quarter resolution (`params.scale = 0.5 / 0.25`): step-edge sharpening
        // footprint scales proportionally with `params.scale`.
        let inst_scale = RenderEffect {
            path,
            effect: ID.into(),
            enabled: true,
            params: vec![
                (2, Value::Float(12.0)),
                (3, Value::Float(100.0)),
                (4, Value::Float(0.0)),
            ],
        };
        for (scale, dim, expected_reach) in [(0.5_f64, 80u32, 7usize), (0.25_f64, 40u32, 3usize)] {
            let mut step = vec![[0.2_f32, 0.2, 0.2, 1.0]; (dim * dim) as usize];
            let mid = (dim / 2) as usize;
            for y in 0..dim as usize {
                for x in mid..dim as usize {
                    step[y * dim as usize + x] = [0.8, 0.8, 0.8, 1.0];
                }
            }
            let out_roi = IRect::from_size(dim, dim);
            let out = render_on_gpu(
                &gpu,
                &unsharp,
                &inst_scale,
                full,
                scale,
                true,
                &step,
                full,
                [dim, dim],
                out_roi,
            );
            let row = mid * dim as usize;
            // Inside reach on bright side is sharpened above 0.8; beyond reach returns to 0.8.
            assert!(
                out[row + mid][0] > 1.0,
                "scale={scale}: edge not sharpened: {}",
                out[row + mid][0]
            );
            assert!(
                (out[row + mid + expected_reach - 1][0] - 0.8).abs() > 0.05,
                "scale={scale}: expected sharpening at +{}: {}",
                expected_reach - 1,
                out[row + mid + expected_reach - 1][0]
            );
            assert!(
                (out[row + mid + expected_reach][0] - 0.8).abs() < 1e-5,
                "scale={scale}: expected unsharpened beyond +{expected_reach}: {}",
                out[row + mid + expected_reach][0]
            );
        }
    }

    #[test]
    fn gpu_matches_offline_reference_pack() {
        let Ok(ref_dir) = std::env::var("BAE_BCC_UNSHARP_REF_DIR") else {
            return;
        };
        let Ok(gpu) = bae_gpu::GpuContext::new_headless(Default::default()) else {
            return;
        };
        let ref_path = std::path::Path::new(&ref_dir);
        let manifest_str =
            std::fs::read_to_string(ref_path.join("manifest.json")).expect("read manifest.json");
        let manifest: serde_json::Value =
            serde_json::from_str(&manifest_str).expect("parse manifest.json");

        let read_bin = |rel: &str| -> Vec<[f32; 4]> {
            let bytes = std::fs::read(ref_path.join(rel)).expect("read bin");
            bytes
                .as_chunks::<16>()
                .0
                .iter()
                .map(|c| {
                    [
                        f32::from_le_bytes(c[0..4].try_into().unwrap()),
                        f32::from_le_bytes(c[4..8].try_into().unwrap()),
                        f32::from_le_bytes(c[8..12].try_into().unwrap()),
                        f32::from_le_bytes(c[12..16].try_into().unwrap()),
                    ]
                })
                .collect()
        };

        let mut plates = std::collections::HashMap::new();
        for p in manifest["plates"].as_array().unwrap() {
            let name = p["name"].as_str().unwrap().to_owned();
            let bin = p["bin_file"].as_str().unwrap();
            plates.insert(name, read_bin(bin));
        }

        let vis_dir = std::env::var("BAE_BCC_UNSHARP_VIS_DIR").ok();
        if let Some(ref vd) = vis_dir {
            std::fs::create_dir_all(vd).expect("create vis dir");
        }

        let def = controls::tests::bcc_unsharp_plugin();
        let unsharp = BccUnsharpMask::of(&def).expect("stand-in");
        let path: bae_model::PrimPath = "/comp/layers/l1/effects/e1".parse().unwrap();
        let rect = IRect::from_size(512, 512);

        let mut worst_8u = 0.0_f64;
        let mut worst_32f = 0.0_f64;
        let mut sum_8u = 0.0_f64;
        let mut sum_32f = 0.0_f64;
        let mut count_8u = 0usize;
        let mut count_32f = 0usize;

        for case in manifest["cases"].as_array().unwrap() {
            let id = case["id"].as_str().unwrap();
            let plate = case["plate"].as_str().unwrap();
            let depth = case["depth"].as_str().unwrap();
            let is_f32 = depth == "32f";
            let expected = read_bin(case["bin_file"].as_str().unwrap());
            let input = &plates[plate];

            let mut params = Vec::new();
            if let Some(map) = case["params_override"].as_object() {
                for (k, v) in map {
                    let pid: u32 = k.split(':').next().unwrap().parse().unwrap();
                    let val = if let Some(i) = v.as_i64() {
                        Value::Int(i)
                    } else {
                        Value::Float(v.as_f64().unwrap())
                    };
                    params.push((pid, val));
                }
            }
            let inst = RenderEffect {
                path: path.clone(),
                effect: "BCC3Unsharp Mask".into(),
                enabled: true,
                params,
            };
            let (fx, ours) = unsharp
                .resolve_alias_by_keys(&inst, &mut |_| Vec::new())
                .unwrap_or_else(|| panic!("case {id} unexpectedly fell back"));
            assert_eq!(fx.def().match_name, ID);

            let got = render_on_gpu(
                &gpu,
                &unsharp,
                &ours,
                rect,
                1.0,
                is_f32,
                input,
                rect,
                [512, 512],
                rect,
            );

            let mut sum_rgb = 0.0_f64;
            let mut max_rgb = 0.0_f64;
            let mut sum_a = 0.0_f64;
            let mut max_a = 0.0_f64;
            for (g, e) in got.iter().zip(&expected) {
                let dr = f64::from((g[0] - e[0]).abs());
                let dg = f64::from((g[1] - e[1]).abs());
                let db = f64::from((g[2] - e[2]).abs());
                let da = f64::from((g[3] - e[3]).abs());
                sum_rgb += (dr + dg + db) / 3.0;
                max_rgb = max_rgb.max(dr.max(dg).max(db));
                sum_a += da;
                max_a = max_a.max(da);
            }
            let n = expected.len() as f64;
            let mean_255 = (sum_rgb / n) * 255.0;
            let max_255 = max_rgb * 255.0;
            let a_mean_255 = (sum_a / n) * 255.0;
            let a_max_255 = max_a * 255.0;
            eprintln!(
                "REF {id:28} | {depth:3} | rgb_mean={mean_255:8.5} max={max_255:8.4} | a_mean={a_mean_255:8.5} max={a_max_255:8.4}"
            );

            if is_f32 {
                worst_32f = worst_32f.max(mean_255);
                sum_32f += mean_255;
                count_32f += 1;
            } else {
                worst_8u = worst_8u.max(mean_255);
                sum_8u += mean_255;
                count_8u += 1;
            }

            assert!(
                mean_255 <= 0.5,
                "case {id} ({depth}) mean_255={mean_255:.5} exceeded 0.5/255"
            );
            assert!(
                a_mean_255 <= 0.1,
                "case {id} ({depth}) a_mean_255={a_mean_255:.5} exceeded 0.1/255"
            );

            if let Some(ref vd) = vis_dir
                && !id.starts_with("psf_")
            {
                write_triptych_png(
                    &std::path::Path::new(vd).join(format!("{id}.png")),
                    512,
                    512,
                    &expected,
                    &got,
                );
            }
        }

        eprintln!(
            "SUMMARY: 8u ({count_8u} cases) avg={:.5}/255 worst={worst_8u:.5}/255 | 32f ({count_32f} cases) avg={:.5}/255 worst={worst_32f:.5}/255",
            sum_8u / count_8u as f64,
            sum_32f / count_32f as f64,
        );
    }

    fn write_triptych_png(
        out_path: &std::path::Path,
        w: u32,
        h: u32,
        expected: &[[f32; 4]],
        got: &[[f32; 4]],
    ) {
        // Side-by-side: [Reference | BAE GPU | 10x Amplified Abs Diff]
        let out_w = w * 3;
        let mut rgba = vec![0u8; (out_w * h * 4) as usize];
        let to_u8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        for y in 0..h {
            for x in 0..w {
                let idx = (y * w + x) as usize;
                let e = expected[idx];
                let g = got[idx];
                let d = [
                    (e[0] - g[0]).abs() * 10.0,
                    (e[1] - g[1]).abs() * 10.0,
                    (e[2] - g[2]).abs() * 10.0,
                    1.0,
                ];
                for (panel, px) in [e, g, d].into_iter().enumerate() {
                    let ox = (y * out_w + panel as u32 * w + x) as usize * 4;
                    rgba[ox] = to_u8(px[0]);
                    rgba[ox + 1] = to_u8(px[1]);
                    rgba[ox + 2] = to_u8(px[2]);
                    rgba[ox + 3] = if panel == 2 { 255 } else { to_u8(px[3]) };
                }
            }
        }
        let file = std::fs::File::create(out_path).expect("create vis png");
        let mut enc = png::Encoder::new(file, out_w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().expect("png header");
        writer.write_image_data(&rgba).expect("png data");
    }

    #[test]
    fn gpu_bench_4k() {
        if std::env::var("BAE_BCC_UNSHARP_BENCH").is_err() {
            return;
        }
        let Ok(gpu) = bae_gpu::GpuContext::new_headless(Default::default()) else {
            return;
        };
        let def = controls::tests::bcc_unsharp_plugin();
        let unsharp = BccUnsharpMask::of(&def).expect("stand-in");
        let path: bae_model::PrimPath = "/comp/layers/l1/effects/e1".parse().unwrap();
        let rect = IRect::from_size(3840, 2160);
        let pixels = vec![[0.45_f32, 0.35, 0.25, 1.0]; 3840 * 2160];

        let configs: &[(&str, Vec<(u32, Value)>)] = &[
            (
                "R=12 Amt=12 Off",
                vec![(2, Value::Float(12.0)), (3, Value::Float(12.0))],
            ),
            (
                "Default R=1 Amt=50 Off",
                vec![(2, Value::Float(1.0)), (3, Value::Float(50.0))],
            ),
            (
                "R=30 Amt=100 Off",
                vec![(2, Value::Float(30.0)), (3, Value::Float(100.0))],
            ),
            (
                "R=60 Amt=100 Off (sliding)",
                vec![(2, Value::Float(60.0)), (3, Value::Float(100.0))],
            ),
            (
                "R=12 + Flicker 1-2-1",
                vec![
                    (2, Value::Float(12.0)),
                    (3, Value::Float(12.0)),
                    (7, Value::Int(2)),
                ],
            ),
        ];

        for (label, params) in configs {
            let inst = RenderEffect {
                path: path.clone(),
                effect: ID.into(),
                enabled: true,
                params: params.clone(),
            };
            for (depth_label, fmt, float_store) in [
                ("16f/8u", wgpu::TextureFormat::Rgba16Float, false),
                ("32f", wgpu::TextureFormat::Rgba32Float, true),
            ] {
                let mut target = Standalone::new(gpu.clone(), fmt);
                let input = if float_store {
                    make_rgba32f_image(&gpu, rect, [3840, 2160], 1.0, &pixels)
                } else {
                    make_rgba16f_image(&gpu, rect, [3840, 2160], 1.0, &pixels)
                };
                let mut ep = EffectParams::new(&inst);
                ep.layer_bounds = rect;
                ep.scale = 1.0;
                ep.float = float_store;
                ep.whole = !float_store;

                // Warmup 3 iterations
                for _ in 0..3 {
                    let _ = target.render(&unsharp, &ep, &input, rect).expect("warmup");
                    target.finish().expect("finish warmup");
                }
                let mut times = Vec::with_capacity(11);
                for _ in 0..11 {
                    let t0 = std::time::Instant::now();
                    let _ = target.render(&unsharp, &ep, &input, rect).expect("bench");
                    target.finish().expect("finish bench");
                    times.push(t0.elapsed().as_secs_f64() * 1000.0);
                }
                times.sort_by(f64::total_cmp);
                let med = times[times.len() / 2];
                let min = times[0];

                // Pipelined GPU throughput (10 frames submitted back-to-back, single sync).
                let t_pipe = std::time::Instant::now();
                for _ in 0..10 {
                    let _ = target.render(&unsharp, &ep, &input, rect).expect("pipe");
                    target.submit();
                }
                gpu.wait_idle().expect("pipe idle");
                let pipe_ms = t_pipe.elapsed().as_secs_f64() * 1000.0 / 10.0;

                eprintln!(
                    "BENCH 4K {label:28} | {depth_label:6} | pipe={pipe_ms:6.3} ms  sync_med={med:6.3} ms  sync_min={min:6.3} ms"
                );
            }
        }
    }
}
