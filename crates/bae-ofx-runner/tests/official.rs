//! Run against unmodified ASWF 1.5.1 Examples/Basic and Examples/Invert.
//! Put Gain.ofx and Invert.ofx under OFX_EXAMPLES, then use --ignored.
use bae_aex_host::ipc::{Depth, Frame, FrameTime, LayerInfo, Rect, Runner};
use bae_aex_host::params::ParamValue;
use std::path::{Path, PathBuf};

const W: u32 = 317;
const H: u32 = 184;

fn fixture() -> Frame {
    Frame {
        width: W,
        height: H,
        origin: [0; 2],
        depth: Depth::Eight,
        scale: 1.,
        output: Rect::sized(W, H),
        asked: None,
        linear: false,
        layer: LayerInfo {
            start: 0.,
            in_point: 0.,
            out_point: 1.,
            duration: 1.,
            stretch: 1.,
            pixel_aspect: 1.,
            draft: false,
            adjustment: false,
            three_d: false,
            solid: false,
            bounds: [0., 0., W.into(), H.into()],
            comp_background: [0.; 3],
            to_world: None,
            kind: Default::default(),
            id: 1,
        },
    }
}

fn save(name: &str, data: &[u8]) {
    if let Some(dir) = std::env::var_os("OFX_PROOFS") {
        let mut ppm = format!("P6\n{W} {H}\n255\n").into_bytes();
        for row in data.chunks_exact(Depth::Eight.row_bytes(W)) {
            for argb in row.as_chunks::<4>().0.iter().take(W as usize) {
                ppm.extend_from_slice(&argb[1..]);
            }
        }
        std::fs::write(PathBuf::from(dir).join(format!("{name}.ppm")), ppm).unwrap();
    }
}

#[test]
#[ignore = "requires ASWF examples"]
fn official_effects_over_the_shared_frame_protocol() {
    let dir = PathBuf::from(std::env::var_os("OFX_EXAMPLES").unwrap());
    let f = fixture();
    let mut input = vec![0; f.input_len()];
    let stride = f.depth.row_bytes(W);
    for (y, row) in input.chunks_exact_mut(stride).enumerate() {
        for (x, p) in row
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .take(W as usize)
            .enumerate()
        {
            let stripe = if (x / 32 + y / 32) % 2 == 0 { 44 } else { 132 };
            p.copy_from_slice(&[
                255,
                (x * 255 / W as usize) as u8,
                (y * 255 / H as usize) as u8,
                stripe,
            ]);
        }
    }
    save("Input", &input);
    for name in ["Gain", "Invert"] {
        let path = dir.join(format!("{name}.ofx"));
        let mut runner = Runner::start(Path::new(env!("CARGO_BIN_EXE_bae-ofx-runner"))).unwrap();
        let info = runner.describe(&path).unwrap().remove(0).unwrap();
        let def = info.native.as_ref().unwrap();
        eprintln!("{name}: {} ({:?})", def.match_name, def.plugin);
        assert!(def.match_name.ends_with("/Filter"));
        let loaded = runner.load(&path, 0).unwrap();
        assert_eq!(loaded.native, info.native);
        let mut values = vec![ParamValue::None; info.params.len()];
        if name == "Gain" {
            let i = def
                .params
                .iter()
                .position(|p| p.match_name.as_deref() == Some("scale"))
                .unwrap();
            values[i] = ParamValue::Float(0.5);
        }
        let at = FrameTime {
            time: 4,
            step: 1,
            scale: 24,
        };
        let comp = Default::default();
        let ctx = Default::default();
        let plan = runner.bounds(1, at, &values, f, &comp, &ctx).unwrap();
        assert_eq!(plan.bounds, f.output);
        let output = runner
            .render(1, at, &values, f, &input, &[], &comp, &ctx)
            .unwrap();
        save(name, output);
        for (a, b) in input.chunks_exact(stride).zip(output.chunks_exact(stride)) {
            for (&source, &result) in a[..4 * W as usize].iter().zip(b) {
                if name == "Invert" {
                    assert_eq!(result, 255 - source);
                } else {
                    assert!(result.abs_diff(source / 2) <= 1, "{source} -> {result}");
                }
            }
        }
        runner.forget(1).unwrap();
    }
}
