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

#[test]
#[ignore = "requires tests/probe.cpp built as Probe.ofx"]
fn other_times_two_inputs_cancel_crash_and_timeout() {
    use bae_aex_host::ipc::{
        FrameContext, LayerTime, OtherFrame, ParamCurve, ParamKey, ParamKeys, Patience, RunnerError,
    };
    use bae_model::{Keyframe, Time};
    use std::{
        sync::Arc,
        time::{Duration, Instant},
    };
    let path = PathBuf::from(std::env::var_os("OFX_EXAMPLES").unwrap()).join("Probe.ofx");
    let start = || {
        let mut runner =
            Runner::start_for(Path::new(env!("CARGO_BIN_EXE_bae-ofx-runner")), &path).unwrap();
        let info = runner.load(&path, 0).unwrap();
        assert_eq!(info.params.len(), 3);
        runner.set_patience(Patience {
            min: Duration::from_secs(2),
            limit: Duration::from_secs(3),
            unwatched: Duration::from_secs(3),
            every: Duration::from_millis(25),
            ..Patience::FRAME
        });
        runner
    };
    let mut runner = start();
    let mut f = fixture();
    f.output = Rect {
        left: 2,
        top: 3,
        right: 7,
        bottom: 7,
    };
    let at = FrameTime {
        time: 4,
        step: 1,
        scale: 24,
    };
    let mut ctx = FrameContext::default();
    let keys = vec![
        ParamKey {
            time: 0.,
            value: ParamValue::Float(0.),
            hold: false,
        },
        ParamKey {
            time: 8. / 24.,
            value: ParamValue::Float(1.),
            hold: false,
        },
    ];
    ctx.animation.params.push(ParamKeys {
        param: 1,
        keys,
        expression: None,
        samples: vec![],
        curve: Some(ParamCurve {
            keys: vec![
                (Time::ZERO, Keyframe::linear(0.)),
                (Time::from_seconds(8. / 24.), Keyframe::linear(1.)),
            ],
            spatial: false,
            s: 1.,
        }),
    });
    let args = |mode| {
        [
            ParamValue::Int(mode),
            ParamValue::Float(0.5),
            ParamValue::Layer(2),
        ]
    };
    let comp = Default::default();
    let plan = runner.bounds(1, at, &args(0), f, &comp, &ctx).unwrap();
    let previous = LayerTime { time: 3, scale: 24 };
    assert_eq!(plan.times, [(0, previous)]);
    let other = |param, at| OtherFrame {
        param,
        at,
        origin: f.origin,
        width: W,
        height: H,
        render: None,
    };
    let input = vec![0; f.input_len()];
    let a = [255, 17, 0, 0].repeat(f.input_len() / 4);
    let b = [255, 0, 91, 0].repeat(f.input_len() / 4);
    let others = [
        (other(0, previous), &a[..]),
        (other(3, LayerTime { time: 4, scale: 24 }), &b[..]),
    ];
    let render = |runner: &mut Runner, mode| {
        runner
            .render(1, at, &args(mode), f, &input, &others, &comp, &ctx)
            .map(|p| p.to_vec())
    };
    let check = |runner: &mut Runner| {
        let out = render(runner, 0).unwrap();
        for row in out.chunks_exact(f.depth.row_bytes(5)) {
            for p in &row.as_chunks::<4>().0[..5] {
                assert_eq!(*p, [255, 17, 91, 64]);
            }
        }
    };
    check(&mut runner);
    runner.set_wanted(Some(Arc::new(|| false)));
    assert!(matches!(
        render(&mut runner, 1),
        Err(RunnerError::Superseded)
    ));
    runner.set_wanted(None);
    check(&mut runner);
    assert!(matches!(
        render(&mut runner, 2),
        Err(RunnerError::Crashed(_))
    ));
    let mut hanging = start();
    let clock = Instant::now();
    let err = render(&mut hanging, 3).unwrap_err();
    assert!(err.timed_out(), "{err}");
    assert!(clock.elapsed() < Duration::from_secs(10));
    check(&mut start());
}
