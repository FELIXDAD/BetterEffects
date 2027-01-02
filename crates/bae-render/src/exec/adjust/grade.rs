//! Float readback of the actual mix and coverage passes. The small test uses
//! measured samples. With GRADE_EXR_DIR, also compare every channel of every
//! pixel to raw RGB float planes extracted from the reference EXRs.
use super::*;
use bae_gpu::transfer::{create_texture_with_data, read_texture};
const TABLE: &str = include_str!("../../../../../docs/reference/resolve/interaction/mixer.csv");
type Rgb = [f32; 3];

#[test]
fn grade_float_ports_and_windows() {
    let dir = std::env::var_os("GRADE_EXR_DIR").map(std::path::PathBuf::from);
    let Some(ctx) = bae_gpu::testing::shared_context() else {
        assert!(dir.is_none(), "GPU required for the full-frame comparison");
        return;
    };
    let samples: Vec<_> = TABLE
        .lines()
        .skip(1)
        .map(|row| {
            let mut f = row.split(',');
            let name = f.next().unwrap();
            let mut read = || f.next().unwrap().parse::<f32>().unwrap();
            (
                name,
                read() as usize,
                read() as usize,
                read(),
                [read(), read(), read()],
            )
        })
        .collect();
    let (width, height) = if dir.is_some() { (1920, 1080) } else { (6, 1) };
    let floats = |name: &str| {
        let bytes = std::fs::read(dir.as_ref().unwrap().join(format!("{name}.f32"))).unwrap();
        bytes
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
            .collect::<Vec<_>>()
    };
    let mask = if dir.is_some() {
        floats("mask")
    } else {
        samples[..6].iter().map(|s| s.3).collect()
    };
    assert_eq!(mask.len(), width * height);
    let source = |x: usize, y: usize| {
        if y < 540 {
            [79., 135., 187.].map(|v| v / 255.)
        } else {
            [(x / 120) as f32 / 15.; 3]
        }
    };
    let x: Vec<Rgb> = (0..width * height)
        .map(|i| {
            if dir.is_some() {
                source(i % width, i / width)
            } else {
                source(samples[i].1, samples[i].2)
            }
        })
        .collect();
    let format = wgpu::TextureFormat::Rgba32Float;
    let desc = wgpu::TextureDescriptor {
        label: Some("grade-fixture"),
        size: wgpu::Extent3d {
            width: width as u32,
            height: height as u32,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    };
    let texture = |colors: &[[f32; 4]]| {
        GpuImage::from_texture(
            create_texture_with_data(&ctx, &desc, bytemuck::cast_slice(colors)).unwrap(),
            ImageAlpha::Premultiplied,
        )
    };
    let image = |func: fn(Rgb) -> Rgb| {
        texture(
            &x.iter()
                .map(|&v| {
                    let [r, g, b] = func(v);
                    [r, g, b, 1.]
                })
                .collect::<Vec<_>>(),
        )
    };
    let matte = texture(&mask.iter().map(|&m| [m; 4]).collect::<Vec<_>>());
    let orig = image(|v| v);
    fn a([r, g, b]: Rgb) -> Rgb {
        [r * 0.85 + 0.03, g * 0.65 + 0.20, b * 0.75 + 0.14]
    }
    fn b([r, g, b]: Rgb) -> Rgb {
        [r * 0.61 + 0.25, g * 0.87 + 0.07, b * 0.77 + 0.03]
    }
    let left = image(a);
    let right = image(b);
    let third = image(|[r, g, b]| [r * 0.70 + 0.23, g * 0.79 + 0.08, b * 0.68 + 0.10]);
    let serial = image(|v| b(a(v)));
    let mut pipelines = None;
    let device = ctx.device();
    let mut pass = |base: &GpuImage, over: &GpuImage, mode: Option<u8>| {
        let result =
            GpuImage::from_texture(device.create_texture(&desc), ImageAlpha::Premultiplied);
        let mut encoder = device.create_command_encoder(&Default::default());
        let cover = if mode.is_some() { &orig } else { &matte };
        encode(
            &mut pipelines,
            device,
            mode.map(|n| -2. - f32::from(n)),
            &mut encoder,
            format,
            &result,
            ([base, over, cover], None),
        );
        ctx.queue().submit([encoder.finish()]);
        result
    };
    let under = pass(&left, &third, Some(0));
    for (name, mode) in [
        ("serial", None),
        ("p2", Some(0)),
        ("p3", Some(0)),
        ("l0", Some(1)),
        ("l1", Some(2)),
        ("l2", Some(3)),
        ("l3", Some(4)),
        ("l4", Some(5)),
    ] {
        let d = if name == "p3" { &under } else { &left };
        let full = if name == "serial" {
            serial.clone()
        } else {
            pass(d, &right, mode)
        };
        for (tag, actual) in [
            (name.to_owned(), full.clone()),
            (format!("{name}m"), pass(d, &full, None)),
        ] {
            let expected: Vec<f32> = if dir.is_some() {
                floats(&tag)
            } else {
                samples
                    .iter()
                    .filter(|s| s.0 == tag)
                    .flat_map(|s| s.4)
                    .collect()
            };
            assert_eq!(expected.len(), width * height * 3);
            let result = read_texture(&ctx, &actual.texture).unwrap();
            let rgba: &[f32] = bytemuck::cast_slice(&result.data);
            assert_eq!(rgba.len(), width * height * 4);
            let mut max = 0.0f32;
            for (p, q) in rgba.chunks_exact(4).zip(expected.chunks_exact(3)) {
                for j in 0..3 {
                    let err = (p[j] - q[j]).abs();
                    assert!(err.is_finite());
                    max = max.max(err);
                }
            }
            eprintln!("{tag} {width}x{height} max abs {max:e}");
            assert!(max < 1e-5, "{tag} {max}");
        }
    }
}
