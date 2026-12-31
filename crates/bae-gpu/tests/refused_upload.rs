//! A device that refuses a texture still gives back a handle. Never pass that
//! handle to a copy, even with the non-panicking callback of a release build.
//! The artificial DX12 budget applies to this test process only.

use bae_gpu::{GpuContext, GpuContextDescriptor, GpuError, transfer, wgpu};

#[test]
fn a_refused_upload_never_reaches_the_queue() {
    let descriptor = GpuContextDescriptor {
        panic_on_uncaptured_error: false,
        ..GpuContextDescriptor::default().with_env()
    };
    let ctx = match GpuContext::new_headless(descriptor) {
        Ok(ctx) => ctx,
        Err(GpuError::NoAdapter { .. }) if std::env::var_os("BAE_REQUIRE_GPU").is_none() => return,
        Err(e) => panic!("{e}"),
    };
    // DX12 can reject a real allocation without exhausting the machine.
    // On other backends an invalid mip count gives the same invalid handle.
    #[cfg(windows)]
    let limited = ctx.adapter_info().backend == wgpu::Backend::Dx12;
    #[cfg(not(windows))]
    let limited = false;
    let size = wgpu::Extent3d {
        width: 3840,
        height: 2160,
        depth_or_array_layers: 1,
    };
    let data = vec![0; 3840 * 2160 * 4];
    let desc = wgpu::TextureDescriptor {
        label: Some("bae.media.upload"),
        size,
        mip_level_count: u32::from(limited),
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    };
    #[cfg(windows)]
    if limited {
        bae_gpu::pretend_small_card(1 << 20, 0);
        // Outlive the allocator's cached budget.
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let _local = bae_gpu::OnlyOnTheCard::begin();
    let before = bae_gpu::out_of_memory_errors();
    let here = bae_gpu::Faults::begin();
    let result = transfer::create_texture_with_data(&ctx, &desc, &data);
    let refused = bae_gpu::out_of_memory_errors() - before;
    eprintln!(
        "backend={:?} oom={refused} errors={} returned_error={}",
        ctx.adapter_info().backend,
        here.count(),
        result.is_err()
    );
    assert_eq!(refused, u64::from(limited));
    assert!(result.is_err(), "an invalid texture escaped the upload");
    assert_eq!(here.count(), 1, "the refused handle was used again");
}
