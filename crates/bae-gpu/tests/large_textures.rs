//! A large texture takes memory of its own size from the graphics card, and gives it back
//! when it goes (`OWN_BLOCK` in `vendor/wgpu-hal/BAE-PATCH.md`).
#![cfg(windows)]

use bae_gpu::{testing::shared_context, wgpu};

/// A picture of 6822 × 3843 in half floats: in blocks of 256 MiB a fifth of each is left,
/// too little for another.
const WIDTH: u32 = 6822;
const HEIGHT: u32 = 3843;
const BYTES: u64 = WIDTH as u64 * HEIGHT as u64 * 8;

#[test]
fn large_textures_take_what_they_are_and_give_it_back() {
    let Some(gpu) = shared_context() else { return };
    let device = gpu.device();
    let Some(report) = device.generate_allocator_report() else {
        return;
    };
    let before = report.total_reserved_bytes;
    let reserved = || {
        let report = device.generate_allocator_report().unwrap();
        report.total_reserved_bytes.saturating_sub(before)
    };
    let texture = |_| {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some("a large picture"),
            size: wgpu::Extent3d {
                width: WIDTH,
                height: HEIGHT,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        })
    };
    let textures: Vec<wgpu::Texture> = (0..3).map(texture).collect();
    let (taken, needed) = (reserved(), 3 * BYTES);
    assert!(
        (needed..needed / 20 * 21).contains(&taken),
        "{} MiB taken for {}",
        taken >> 20,
        needed >> 20
    );
    drop(textures);
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    assert!(reserved() < BYTES, "{} MiB are kept", reserved() >> 20);
}
