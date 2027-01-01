//! Marching-squares topology and dash coverage stay on the device. Each
//! lattice edge has one vertex id shared by the two adjacent cells.
use crate::{
    EffectTarget,
    effects::image_grid,
    gpu::{self, Binding, Kernel, KernelKey, KernelSource, Resource, UniformWriter},
    params::Params,
};
use bae_gpu::wgpu;
use bae_render::{GpuImage, IRect, RenderError};
use std::{hash::BuildHasher, sync::Arc};

const LABEL: &str = "bae.effects.vegas.trace";
const UNIFORM: u32 = 176;
const STAGES: [&str; 7] = [
    "initialize",
    "connect",
    "trace",
    "count_blocks",
    "rank_blocks",
    "raster",
    "composite",
];

fn kernel(
    rt: &gpu::Runtime,
    stage: &'static str,
    format: wgpu::TextureFormat,
) -> Result<Arc<Kernel>, RenderError> {
    let composite = stage == "composite";
    // Only the final pass writes the working texture.
    let format = if composite {
        format
    } else {
        wgpu::TextureFormat::Rgba16Float
    };
    rt.kernel(
        &KernelKey {
            owner: LABEL.into(),
            entry: stage.into(),
            variant: gpu::format_key(format),
        },
        || {
            let mut bindings = vec![(0, Binding::Uniform(UNIFORM))];
            if composite {
                bindings.extend([
                    (8, Binding::ReadWriteBuffer),
                    (9, Binding::Texture),
                    (10, Binding::Storage(format)),
                ]);
            } else {
                bindings.push((1, Binding::Texture));
                let last = if stage == "raster" { 8 } else { 7 };
                bindings.extend((2..=last).map(|slot| (slot, Binding::ReadWriteBuffer)));
            }
            let workgroup = if matches!(stage, "count_blocks" | "rank_blocks") {
                [64, 1, 1]
            } else {
                [8, 8, 1]
            };
            Ok(KernelSource {
                label: LABEL,
                entry: stage,
                bindings,
                workgroup,
                wgsl: [
                    image_grid::CHANNEL_MATH,
                    crate::common::STORED,
                    crate::wgsl!("../../../shaders/image_grid.wgsl"),
                    crate::wgsl!("dash.wgsl"),
                    crate::wgsl!("contour.wgsl"),
                ]
                .concat()
                .replace("WORKING_FORMAT", crate::blur::format_name(format)?),
            })
        },
    )
}
pub(super) fn prewarm(rt: &gpu::Runtime, format: wgpu::TextureFormat) -> Result<(), RenderError> {
    for stage in STAGES {
        kernel(rt, stage, format)?;
    }
    Ok(())
}

// Preserve pixel resolution up to the device's storage binding limit. On
// larger images the threshold field uses the finest grid that fits.
pub(super) fn grid_size([w, h]: [u32; 2], limit: u64) -> [u32; 2] {
    let scale = ((limit as f64) / (8. * f64::from(w) * f64::from(h)))
        .sqrt()
        .min(1.);
    [
        (f64::from(w) * scale).floor() as u32,
        (f64::from(h) * scale).floor() as u32,
    ]
}
pub(super) fn render(
    target: &mut dyn EffectTarget,
    v: Params<'_>,
    input: &GpuImage,
    roi: IRect,
    rect: IRect,
    field: &wgpu::Texture,
    field_key: Option<u64>,
) -> Result<GpuImage, RenderError> {
    let rt = gpu::runtime(target.gpu());
    let grid = image_grid::grid_scale(v.p, input);
    let size = [field.width(), field.height()];
    let words = 2 * u64::from(size[0]) * u64::from(size[1]);
    let blocks = words.div_ceil(256) as u32;
    // Compare the key on the GPU, in submission order. A CPU hit at encoding
    // time could see another encoder's path by the time raster runs.
    let previous = rt.scratch("Vegas last trace", 8);
    let parent = rt.scratch("Vegas component roots", 4 * words);
    let links = rt.scratch("Vegas path links", 4 * words);
    let arcs = rt.scratch("Vegas arc lengths", 4 * words);
    let lengths = rt.scratch("Vegas contour lengths", 4 * words);
    let rank_bytes = 4 * (1 + u64::from(blocks + blocks.div_ceil(256)));
    let ranks = rt.scratch("Vegas contour counts", rank_bytes);
    let output = target.allocate(image_grid::pixel_rect(roi, grid), grid)?;
    let field_view = field.create_view(&Default::default());
    let format = target.format();
    let mut u = UniformWriter::with_size(UNIFORM as usize);
    image_grid::image_coords(&mut u, 0, input, grid);
    let mid = v.f(40).clamp(0.001, 0.999);
    let a = v.f(36);
    let b = v.f(42);
    let gradient = [a, (a + (b - a) * mid + v.f(38)).clamp(0., 1.), b, mid].map(|x| x as f32);
    let flags = u32::from(v.popup(26) == 1)
        | (u32::from(v.popup(48) == 2) << 1)
        | (u32::from(v.b(32)) << 2);
    u.i32s(48, &[rect.x0, rect.y0])
        .u32(56, size[0])
        .u32(60, size[1])
        .f32s(
            64,
            &[
                rect.width() as f32 / size[0] as f32,
                rect.height() as f32 / size[1] as f32,
            ],
        )
        .f32(72, (v.f(20).clamp(0.5, 100.) / grid) as f32)
        .f32(76, v.f(22) as f32)
        .f32s(80, &gradient)
        .f32s(96, &super::color(v, 18))
        .f32(112, (v.f(30) / 360.) as f32)
        .f32(116, v.f(24).clamp(0., 1.) as f32)
        .f32(120, (v.f(16).clamp(0., 5.) / grid) as f32)
        .u32(124, v.f(28).round().clamp(1., 250.) as u32)
        .u32(128, super::vegas::style(v))
        .u32(132, flags)
        .u32(136, if v.popup(44) == 2 { v.f(46) as u32 } else { 0 })
        .u32(140, v.f(34) as u32)
        .u32(144, blocks)
        .u32(148, v.p.store() as u32)
        .i32s(152, &[roi.x0, roi.y0]);
    // The buffers grow independently. Replacing even one invalidates the
    // trace. The shared key stays in the same fixed-size buffer throughout.
    let sizes = [&parent, &links, &arcs, &lengths, &ranks].map(|b| b.size());
    let key = field_key.map_or(0, |id| {
        rustc_hash::FxBuildHasher.hash_one((id, &u.bytes[48..72], &u.bytes[120..124], sizes))
    });
    u.u32(160, key as u32).u32(164, (key >> 32) as u32);
    let field_resources = [
        Resource::Uniform,
        Resource::View(&field_view),
        Resource::Buffer(&parent),
        Resource::Buffer(&links),
        Resource::Buffer(&arcs),
        Resource::Buffer(&lengths),
        Resource::Buffer(&ranks),
        Resource::Buffer(&previous),
    ];
    // Resolve every pipeline before touching a cached path. Interactive
    // renders can return early while a kernel compiles in the background.
    let stages = STAGES
        .into_iter()
        .map(|name| kernel(&rt, name, format).map(|pipeline| (name, pipeline)))
        .collect::<Result<Vec<_>, _>>()?;
    let (trace, [raster, composite]) = stages.split_last_chunk::<2>().unwrap();
    let record = |target: &mut dyn EffectTarget,
                  (name, pipeline): &(&str, Arc<Kernel>),
                  resources: &[Resource<'_>],
                  offset,
                  size| {
        let group = rt.bind_group(pipeline, resources);
        let mut pass = target
            .encoder()
            .begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some(name),
                timestamp_writes: None,
            });
        gpu::dispatch(&mut pass, pipeline, &group, &[offset], size);
    };
    let offset = gpu::push_uniform(&rt, &u);
    for stage in trace {
        let extent = match stage.0 {
            "count_blocks" => [blocks.div_ceil(256), 1],
            "rank_blocks" => [blocks, 1],
            _ => size,
        };
        record(target, stage, &field_resources, offset, extent);
    }
    let max_rows = (rt.device.limits().max_storage_buffer_binding_size
        / (4 * u64::from(roi.width())))
    .min(u64::from(roi.height())) as i32;
    let coverage = rt.scratch(
        "Vegas stroke coverage",
        4 * u64::from(roi.width()) * u64::from(max_rows.max(0) as u32),
    );
    let mut y = roi.y0;
    while y < roi.y1 {
        let stripe = IRect::new(roi.x0, y, roi.x1, (y + max_rows).min(roi.y1));
        target
            .encoder()
            .clear_buffer(&coverage, 0, Some(4 * stripe.area()));
        u.i32s(32, &image_grid::rect4(stripe));
        let offset = gpu::push_uniform(&rt, &u);
        let mut raster_resources = field_resources.to_vec();
        raster_resources.push(Resource::Buffer(&coverage));
        record(target, raster, &raster_resources, offset, size);
        record(
            target,
            composite,
            &[
                Resource::Uniform,
                Resource::Buffer(&coverage),
                Resource::View(&input.view),
                Resource::View(&output.view),
            ],
            offset,
            stripe.size(),
        );
        y = stripe.y1;
    }
    Ok(output)
}
