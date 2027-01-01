//! A single triangle, with black outside the viewer's aperture. No scene renderer.

use bae_gpu::{GpuContext, wgpu};
use bae_ui_motion::{ExtendedDisplay, transmit::Frame};

fn space_id(space: Option<ExtendedDisplay>) -> f32 {
    match space {
        None => 0.0,
        Some(ExtendedDisplay::LinearSrgb) => 1.0,
        Some(ExtendedDisplay::DisplayP3) => 2.0,
    }
}

fn fit([w, h]: [u32; 2], aspect: f32, rect: [f32; 4]) -> [f32; 4] {
    let (w, h) = (w as f32, h as f32);
    let width = w.min(h * aspect);
    let height = h.min(w / aspect);
    let [l, t, r, b] = rect.map(|f| f.clamp(0.0, 1.0));
    let x = 0.5 * (w - width) + l * width;
    let y = 0.5 * (h - height) + t * height;
    [
        x,
        y,
        ((r - l) * width).min(w - x),
        ((b - t) * height).min(h - y),
    ]
}

pub(super) struct Blit {
    pub format: wgpu::TextureFormat,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    params: wgpu::Buffer,
}

impl Blit {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let label = Some("bae.transmit");
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label,
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("../../ui/display.wgsl"),
                    include_str!("blit.wgsl")
                )
                .into(),
            ),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label,
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let layout = pipeline.get_bind_group_layout(0);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label,
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            format,
            pipeline,
            layout,
            sampler,
            params,
        }
    }

    pub fn draw(
        &self,
        gpu: &GpuContext,
        target: &wgpu::TextureView,
        out: Option<ExtendedDisplay>,
        white: f32,
        frame: &Frame,
    ) {
        let device = gpu.device();
        let queue = gpu.queue();
        let mut encoder = device.create_command_encoder(&Default::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        if let Frame::Picture {
            image,
            space,
            aspect,
            rect,
            ..
        } = frame
        {
            let size = target.texture().size();
            let [x, y, w, h] = fit([size.width, size.height], *aspect, *rect);
            let params = [
                space_id(*space),
                space_id(out),
                white,
                u8::from(self.format.is_srgb()) as f32,
            ];
            queue.write_buffer(&self.params, 0, params.map(f32::to_ne_bytes).as_flattened());
            let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&image.view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: self.params.as_entire_binding(),
                    },
                ],
            });
            if w > 0.0 && h > 0.0 {
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, &bindings, &[]);
                pass.set_viewport(x, y, w, h, 0.0, 1.0);
                pass.draw(0..3, 0..1);
            }
        }
        drop(pass);
        queue.submit([encoder.finish()]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bae_gpu::{transfer, viewport::ViewportTexture};

    #[test]
    fn fit_uses_the_comp_aperture_even_with_a_cropped_texture() {
        let full = [0., 0., 1., 1.];
        assert_eq!(fit([600, 400], 1., full), [100., 0., 400., 400.]);
        assert_eq!(fit([400, 600], 2., full), [0., 200., 400., 200.]);
        assert_eq!(
            fit([400, 600], 2., [0.25, 0.5, 0.75, 1.]),
            [100., 300., 200., 100.]
        );
    }

    #[test]
    fn transmit_has_black_bars_and_preserves_top_left_and_display_white() {
        let Some(gpu) = bae_gpu::testing::shared_context() else {
            return;
        };
        let device = gpu.device();
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut desc = wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: 2,
                height: 2,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        };
        let data = [255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 0, 0, 0, 0];
        let texture = transfer::create_texture_with_data(&gpu, &desc, &data).unwrap();
        let picture = Frame::Picture {
            image: ViewportTexture {
                view: texture.create_view(&Default::default()),
                size: [2, 2],
                format,
                filter: wgpu::FilterMode::Linear,
                generation: 1,
            },
            space: None,
            aspect: 1.,
            rect: [0., 0., 1., 1.],
            lease: None,
        };
        desc.size.width = 4;
        desc.usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC;
        let target = device.create_texture(&desc);
        let show = Blit::new(device, format);
        let view = target.create_view(&Default::default());
        show.draw(&gpu, &view, None, 1., &picture);
        let pixels = transfer::read_texture(&gpu, &target).unwrap();
        assert_eq!(pixels.pixel(0, 0), [0, 0, 0, 255]);
        assert_eq!(pixels.pixel(1, 0), [255, 0, 0, 255]);
        assert_eq!(pixels.pixel(2, 0), [0, 255, 0, 255]);
        assert_eq!(pixels.pixel(1, 1), [0, 0, 255, 255]);
        assert_eq!(pixels.pixel(2, 1), [0, 0, 0, 255]);
        assert_eq!(pixels.pixel(3, 1), [0, 0, 0, 255]);
        desc.format = wgpu::TextureFormat::Rgba16Float;
        let hdr = device.create_texture(&desc);
        Blit::new(device, desc.format).draw(
            &gpu,
            &hdr.create_view(&Default::default()),
            Some(ExtendedDisplay::LinearSrgb),
            2.,
            &picture,
        );
        let hdr = transfer::read_texture(&gpu, &hdr).unwrap();
        assert_eq!(&hdr.pixel(1, 0)[..2], &0x4000_u16.to_le_bytes());
        show.draw(&gpu, &view, None, 1., &Frame::Black);
        assert_eq!(
            transfer::read_texture(&gpu, &target).unwrap().pixel(1, 0),
            [0, 0, 0, 255]
        );
    }
}
