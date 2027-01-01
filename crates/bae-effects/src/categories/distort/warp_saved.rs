//! Draw a saved solution in one pass. No detector, smoothing pass or history.
use crate::{
    EffectTarget, blur,
    common::{STORED, premultiplied},
    effects::image_grid,
    gpu::{self, Binding, KernelKey, KernelSource, Resource, UniformWriter},
    params::Params,
    target::in_texel_space,
};
use bae_gpu::{BufferInit as _, wgpu};
use bae_model::{
    Value,
    effect::stabilizer::saved::{self, Frame},
};
use bae_render::{GpuImage, IRect, RenderError};
use glam::{DMat2, DMat3, DVec2};

const LABEL: &str = "bae.effects.warp.saved";
const BYTES: usize = 144;

pub(super) struct Map {
    frame: Frame,
    inverse: DMat3,
    layer: IRect,
    centre: DVec2,
    crop: DVec2,
    scale: DVec2,
    zoom: f64,
    clip: bool,
}

impl Map {
    pub(super) fn at(v: Params<'_>) -> Option<Self> {
        let p = v.p;
        let time = p
            .effect
            .param(saved::SOURCE_TIME)
            .and_then(Value::as_time)?;
        let frame = saved::frame(p.effect.param(saved::STATE)?, time)?;
        let [a, b, c, d] = frame.corners.map(DVec2::from);
        // Project the unit square onto the four saved corners.
        let basis = DMat2::from_cols(b - d, c - d);
        if basis.determinant().abs() < 1e-8 {
            return None;
        }
        let g = basis.inverse() * (a - b - c + d);
        let forward = DMat3::from_cols(
            (b - a + g.x * b).extend(g.x),
            (c - a + g.y * c).extend(g.y),
            a.extend(1.),
        );
        if forward.determinant().abs() < 1e-8 {
            return None;
        }
        let inverse = forward.inverse();
        let size = DVec2::from(frame.size.map(f64::from));
        let layer = if p.layer_bounds.is_empty() {
            IRect::from_size(frame.size[0], frame.size[1])
        } else {
            image_grid::layer_rect(p)
        };
        let scale = DVec2::new(f64::from(layer.width()), f64::from(layer.height())) / size;
        let [lo, hi] = frame.crop.map(|xy| DVec2::from(xy.map(f64::from)));
        // Crop includes both end pixels. AE centres the solved image on the
        // saved box even in Stabilize Only, where the box does not clip it.
        let centre = DVec2::from(frame.origin) + (lo + hi) * 0.5 - DVec2::splat(0.5);
        let crop = hi - lo + DVec2::ONE;
        let framing = v.popup(22);
        let clip = matches!(framing, 2 | 3);
        let mut zoom = v.f(16) / 100.;
        if framing == 3 {
            let auto = ((size + DVec2::ONE) / crop).max_element();
            zoom *= (auto * (1. - v.f(3) / 100.)).min(v.f(4) / 100.).max(1.);
        }
        Some(Self {
            frame,
            inverse,
            layer,
            centre,
            crop,
            scale,
            zoom,
            clip,
        })
    }

    pub(super) fn bounds(&self, input: IRect) -> IRect {
        if self.clip {
            return input;
        }
        let layer = self.layer;
        let mid = DVec2::new(
            f64::from(layer.x0) + f64::from(layer.width()) * 0.5,
            f64::from(layer.y0) + f64::from(layer.height()) * 0.5,
        );
        let pad = self.scale * (self.frame.max_shift + 1.) * self.zoom;
        self.frame.corners.iter().fold(input, |bounds, &corner| {
            let p = mid + (DVec2::from(corner) - self.centre) * self.scale * self.zoom;
            bounds.union(&IRect::new(
                (p.x - pad.x).floor() as i32,
                (p.y - pad.y).floor() as i32,
                (p.x + pad.x).ceil() as i32,
                (p.y + pad.y).ceil() as i32,
            ))
        })
    }

    pub(super) fn draw(
        &self,
        target: &mut dyn EffectTarget,
        v: Params<'_>,
        input: &GpuImage,
        roi: IRect,
    ) -> Result<GpuImage, RenderError> {
        in_texel_space(target, v.p, input, roi, |target, input, roi| {
            let rt = gpu::runtime(target.gpu());
            let format = target.format();
            let key = KernelKey {
                owner: LABEL.into(),
                entry: "main".into(),
                variant: gpu::format_key(format),
            };
            let kernel = rt.kernel(&key, || {
                Ok(KernelSource {
                    label: LABEL,
                    wgsl: [STORED, crate::wgsl!("warp_saved.wgsl")]
                        .concat()
                        .replace("WORKING_FORMAT", blur::format_name(format)?),
                    entry: "main",
                    bindings: vec![
                        (0, Binding::Uniform(BYTES as u32)),
                        (1, Binding::Texture),
                        (2, Binding::ReadBuffer),
                        (3, Binding::Storage(format)),
                    ],
                    workgroup: [8, 8, 1],
                })
            })?;
            let input = premultiplied(target, input)?;
            let out = target.allocate(roi, input.pixel_scale)?;
            let offsets = rt.device.buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(LABEL),
                contents: &self.frame.offsets,
                usage: wgpu::BufferUsages::STORAGE,
            });
            let mut u = UniformWriter::with_size(BYTES);
            u.i32s(0, &image_grid::rect4(input.rect))
                .i32s(16, &image_grid::rect4(roi))
                .i32s(32, &image_grid::rect4(self.layer))
                .f32s(48, &self.centre.as_vec2().to_array())
                .f32s(56, &self.crop.as_vec2().to_array())
                .f32s(64, &self.scale.as_vec2().to_array())
                .f32(72, self.zoom as f32)
                .u32(76, u32::from(self.clip))
                .u32(80, self.frame.grid[0])
                .u32(84, self.frame.grid[1])
                .u32(88, v.p.store() as u32);
            for (i, col) in self.inverse.to_cols_array_2d().iter().enumerate() {
                u.f32s(96 + i * 16, &col.map(|x| x as f32));
            }
            let at = gpu::push_uniform(&rt, &u);
            let group = rt.bind_group(
                &kernel,
                &[
                    Resource::Uniform,
                    Resource::View(&input.view),
                    Resource::Buffer(&offsets),
                    Resource::View(&out.view),
                ],
            );
            gpu::dispatch(target.compute_pass(), &kernel, &group, &[at], roi.size());
            Ok(out)
        })
    }
}
