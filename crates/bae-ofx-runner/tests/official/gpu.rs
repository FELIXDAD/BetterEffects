use super::*;
use bae_aex_host::ipc::FrameContext;

#[test]
#[ignore = "requires tests/opencl.cpp and a system OpenCL implementation"]
fn opencl_queue_and_float_frame() {
    verify_device("OpenCL.ofx");
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires tests/device.cpp built as Objective-C++ and a Metal device"]
fn metal_command_queue_and_float_frame() {
    verify_device("Metal.ofx");
}

#[cfg(windows)]
#[test]
#[ignore = "requires tests/device.cpp and the NVIDIA driver"]
fn cuda_stream_and_float_frame() {
    verify_device("CUDA.ofx");
}

fn verify_device(file: &str) {
    let path = PathBuf::from(std::env::var_os("OFX_EXAMPLES").unwrap()).join(file);
    let exe = test_runner();
    let mut runner = Runner::start_for(exe, &path).unwrap();
    let info = runner.load(&path, 0).unwrap();
    assert!(info.native.unwrap().gpu && info.caps.gpu_render_f32);
    let mut f = fixture();
    f.depth = Depth::Float;
    let ctx = FrameContext {
        native_rgba: true,
        ..Default::default()
    };
    let at = FrameTime {
        time: 4,
        step: 1,
        scale: 24,
    };
    let comp = Default::default();
    runner.bounds(1, at, &[], f, &comp, &ctx).unwrap();
    let mut input = vec![0; f.input_len()];
    for (i, p) in input.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        p.copy_from_slice(&(i as f32 * 0.125).to_ne_bytes());
    }
    let result = runner
        .render(1, at, &[], f, &input, &[], &comp, &ctx)
        .unwrap();
    assert_eq!(result.len(), input.len());
    for (v, want) in result[..16]
        .as_chunks::<4>()
        .0
        .iter()
        .zip([0.75f32, 0.5, 0.25, 1.])
    {
        assert_eq!(*v, want.to_ne_bytes());
    }
    assert!(result[16..] == input[16..]);
}

#[test]
#[ignore = "requires tests/opencl.cpp built with TEST_CPU_FALLBACK and an OpenCL ICD"]
fn failed_gpu_frame_retries_on_cpu_after_the_queue_finishes() {
    let path = PathBuf::from(std::env::var_os("OFX_EXAMPLES").unwrap()).join("Retry.ofx");
    let exe = test_runner();
    let mut runner = Runner::start_for(exe, &path).unwrap();
    let info = runner.load(&path, 0).unwrap();
    assert!(info.caps.gpu_render_f32);
    let mut f = fixture();
    f.depth = Depth::Float;
    let ctx = FrameContext {
        native_rgba: true,
        ..Default::default()
    };
    let at = FrameTime {
        time: 4,
        step: 1,
        scale: 24,
    };
    let comp = Default::default();
    let row = f.depth.row_bytes(f.width);
    let mut pixels = vec![0u8; f.input_len()];
    for (j, bytes) in pixels.chunks_exact_mut(row).enumerate() {
        for p in bytes[..f.width as usize * 16].as_chunks_mut::<16>().0 {
            for (dst, v) in p
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip([j as f32, 0.25, 0.5, 0.75])
            {
                dst.copy_from_slice(&v.to_ne_bytes());
            }
        }
    }
    let out = runner
        .render(1, at, &[], f, &pixels, &[], &comp, &ctx)
        .unwrap();
    let y = (f.height as usize - 1) * row;
    for (p, v) in pixels[y..y + 16]
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip([0.625f32, 0.375, 0.125, 0.5])
    {
        p.copy_from_slice(&v.to_ne_bytes());
    }
    for (a, b) in out.chunks_exact(row).zip(pixels.chunks_exact(row)) {
        let n = f.width as usize * 16;
        assert_eq!(&a[..n], &b[..n]);
    }
}
