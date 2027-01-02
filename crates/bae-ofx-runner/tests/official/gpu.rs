use super::*;
use bae_aex_host::ipc::FrameContext;

#[test]
#[ignore = "requires tests/opencl.cpp and a system OpenCL implementation"]
fn opencl_queue_and_float_frame() {
    let path = PathBuf::from(std::env::var_os("OFX_EXAMPLES").unwrap()).join("OpenCL.ofx");
    let exe = Path::new(env!("CARGO_BIN_EXE_bae-ofx-runner"));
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
    for (i, p) in input.chunks_exact_mut(4).enumerate() {
        p.copy_from_slice(&(i as f32 * 0.125).to_ne_bytes());
    }
    let result = runner
        .render(1, at, &[], f, &input, &[], &comp, &ctx)
        .unwrap();
    assert_eq!(result.len(), input.len());
    for (v, want) in result[..16].chunks_exact(4).zip([0.75f32, 0.5, 0.25, 1.]) {
        assert_eq!(v, want.to_ne_bytes());
    }
    assert!(result[16..] == input[16..]);
}
