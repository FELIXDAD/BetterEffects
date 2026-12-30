//! Each sampler of a shader is the one that was bound to it.
//!
//! On D3D12 `vendor/wgpu-hal` has shaders name samplers by register and keeps one place in the
//! sampler heap for each list of samplers in use (`vendor/wgpu-hal/BAE-PATCH.md`): so two groups,
//! the same samplers in another order, and places that are given back and taken again.

use bae_gpu::wgpu;
use wgpu::util::DeviceExt as _;

const SHADER: &str = "
@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var first: sampler;
@group(0) @binding(2) var<storage, read_write> out: array<f32, 6>;
@group(0) @binding(5) var second: sampler;
@group(1) @binding(0) var third: sampler;
@group(1) @binding(1) var depth: texture_depth_2d;
@group(1) @binding(2) var nearer: sampler_comparison;

@compute @workgroup_size(1)
fn main() {
    let inside = vec2(0.6, 0.5);
    let outside = vec2(1.1, 0.5);
    out[0] = textureSampleLevel(picture, first, inside, 0.0).r;
    out[1] = textureSampleLevel(picture, second, inside, 0.0).r;
    out[2] = textureSampleLevel(picture, third, inside, 0.0).r;
    out[3] = textureSampleLevel(picture, third, outside, 0.0).r;
    out[4] = textureSampleCompareLevel(depth, nearer, inside, 0.25);
    out[5] = textureSampleCompareLevel(depth, nearer, inside, 0.75);
}
";

/// What each reads of a picture of two pixels, 0 and 1, and of a depth of 0.5.
const LINEAR: f32 = 0.7;
const NEAREST: f32 = 1.0;
const REPEATED: [f32; 2] = [1.0, 0.0];

#[test]
fn a_shader_reads_with_the_samplers_bound_to_it() {
    let Some(gpu) = bae_gpu::testing::shared_context() else {
        return;
    };
    let device = gpu.device();
    let pixels = |format, usage| wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: 2,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: usage | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    };
    let picture = device
        .create_texture_with_data(
            gpu.queue(),
            &pixels(
                wgpu::TextureFormat::R8Unorm,
                wgpu::TextureUsages::TEXTURE_BINDING,
            ),
            wgpu::util::TextureDataOrder::LayerMajor,
            &[0, 255],
        )
        .create_view(&Default::default());
    let depth = device
        .create_texture(&pixels(
            wgpu::TextureFormat::Depth32Float,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        ))
        .create_view(&Default::default());
    let sampler = |filter, address, compare| {
        device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: filter,
            min_filter: filter,
            address_mode_u: address,
            compare,
            ..Default::default()
        })
    };
    use wgpu::{AddressMode::*, FilterMode::*};
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("samplers"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("samplers"),
        layout: None,
        module: &module,
        entry_point: Some("main"),
        compilation_options: Default::default(),
        cache: None,
    });
    let size = 6 * 4;
    let out = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });

    let read = |first: &wgpu::Sampler, second: &wgpu::Sampler| {
        let third = sampler(Nearest, Repeat, None);
        let nearer = sampler(Nearest, ClampToEdge, Some(wgpu::CompareFunction::Less));
        let entry = |binding, resource| wgpu::BindGroupEntry { binding, resource };
        let groups = [
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    entry(0, wgpu::BindingResource::TextureView(&picture)),
                    entry(1, wgpu::BindingResource::Sampler(first)),
                    entry(2, out.as_entire_binding()),
                    entry(5, wgpu::BindingResource::Sampler(second)),
                ],
            }),
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &pipeline.get_bind_group_layout(1),
                entries: &[
                    entry(0, wgpu::BindingResource::Sampler(&third)),
                    entry(1, wgpu::BindingResource::TextureView(&depth)),
                    entry(2, wgpu::BindingResource::Sampler(&nearer)),
                ],
            }),
        ];
        let back = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0.5),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&pipeline);
            for (index, group) in groups.iter().enumerate() {
                pass.set_bind_group(index as u32, group, &[]);
            }
            pass.dispatch_workgroups(1, 1, 1);
        }
        encoder.copy_buffer_to_buffer(&out, 0, &back, 0, size);
        gpu.queue().submit([encoder.finish()]);
        back.slice(..)
            .map_async(wgpu::MapMode::Read, |r| r.unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let read = back.slice(..).get_mapped_range().unwrap();
        read.as_chunks::<4>()
            .0
            .iter()
            .map(|four| f32::from_le_bytes(*four))
            .collect::<Vec<_>>()
    };

    let close = |read: &[f32], wanted: [f32; 6]| {
        assert!(
            read.iter().zip(wanted).all(|(a, b)| (a - b).abs() < 0.01),
            "read {read:?}, not {wanted:?}"
        );
    };
    let [inside, outside] = REPEATED;
    for turn in 0..3 {
        let linear = sampler(Linear, ClampToEdge, None);
        let nearest = sampler(Nearest, ClampToEdge, None);
        close(
            &read(&linear, &nearest),
            [LINEAR, NEAREST, inside, outside, 1.0, 0.0],
        );
        close(
            &read(&nearest, &linear),
            [NEAREST, LINEAR, inside, outside, 1.0, 0.0],
        );
        // The same sampler twice.
        close(
            &read(&linear, &linear),
            [LINEAR, LINEAR, inside, outside, 1.0, 0.0],
        );
        assert_eq!(gpu.uncaptured_error_count(), 0, "turn {turn}");
    }
}

/// D3D12 has room for 2048 samplers. A list of them that nobody uses any more leaves its place.
#[test]
fn samplers_that_are_gone_leave_room() {
    let Some(gpu) = bae_gpu::testing::shared_context() else {
        return;
    };
    let device = gpu.device();
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: None,
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::NonFiltering),
            count: None,
        }],
    });
    for turn in 0..5000 {
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            lod_max_clamp: 1.0 + turn as f32,
            ..Default::default()
        });
        drop(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Sampler(&sampler),
            }],
        }));
        if turn % 500 == 499 {
            device.poll(wgpu::PollType::Poll).unwrap();
        }
    }
    assert_eq!(gpu.uncaptured_error_count(), 0);
}
