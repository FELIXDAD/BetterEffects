//! Run against unmodified ASWF 1.5.1 Examples/Basic and Examples/Invert.
//! Put Gain.ofx and Invert.ofx under OFX_EXAMPLES, then use --ignored.
use bae_aex_host::ipc::{Depth, Frame, FrameTime, LayerInfo, Rect, Runner};
use bae_aex_host::params::ParamValue;
use std::path::{Path, PathBuf};

// Desktop tests exercise the packaged dual-mode executable via --ofx.
fn test_runner() -> &'static Path {
    static RUNNER: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    RUNNER.get_or_init(|| {
        std::env::var_os("BAE_OFX_TEST_RUNNER")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_bae-ofx-runner")))
    })
}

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
        let mut runner = Runner::start_for(test_runner(), &path).unwrap();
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
#[ignore = "requires the remaining ASWF 1.5.1 Examples built as NAME.ofx"]
fn remaining_examples_and_negotiated_formats() {
    let dir = PathBuf::from(std::env::var_os("OFX_EXAMPLES").unwrap());
    let exe = test_runner();
    let mut required = vec!["ChoiceParams", "DepthConverter", "Rectangle"];
    if std::env::var_os("OFX_REQUIRE_GL").is_some() {
        required.push("OpenGL");
    }
    for name in [
        "ChoiceParams",
        "ColourSpace",
        "DepthConverter",
        "Rectangle",
        "Custom",
        "DrawSuite",
        "Overlay",
        "OpenGL",
        "Test",
    ] {
        let path = dir.join(format!("{name}.ofx"));
        let mut scanner = Runner::start_for(exe, &path).unwrap();
        let list = match scanner.describe(&path) {
            Ok(list) => list,
            Err(error) => {
                eprintln!("{name} discovery: {error}");
                continue;
            }
        };
        for (index, item) in list.into_iter().enumerate() {
            let info = match item {
                Ok(info) => info,
                Err(error) => {
                    eprintln!("{name} #{index} declined: {error}");
                    continue;
                }
            };
            let def = info.native.unwrap();
            eprintln!(
                "{name} #{index} {} ({} controls)",
                def.match_name,
                info.params.len()
            );
            let mut runner = Runner::start_for(exe, &path).unwrap();
            let mut f = fixture();
            f.scale = 0.5;
            f.layer.bounds = [0., 0., f64::from(W) * 2., f64::from(H) * 2.];
            f.layer.pixel_aspect = 1.5;
            let values: Vec<_> = def
                .params
                .iter()
                .map(|p| match p.match_name.as_deref() {
                    Some("red_choice") => ParamValue::Choice(3),
                    Some("green_choice") => ParamValue::Choice(1),
                    Some("blue_choice") => ParamValue::Arbitrary(b"blue_0.5".to_vec()),
                    Some("depth") => ParamValue::Choice(3),
                    // 1.5.1 writes the colour defaults into corner2 as well.
                    // Give both corners explicitly in half-resolution panel pixels.
                    Some("corner1") => ParamValue::Point([80., 46.]),
                    Some("corner2") => ParamValue::Point([237., 138.]),
                    Some("colour") => ParamValue::Color([1., 0., 0., 1.]),
                    _ => ParamValue::None,
                })
                .collect();
            let input = [255, 88, 40, 100].repeat(f.input_len() / 4);
            let at = FrameTime {
                time: 4,
                step: 1,
                scale: 24,
            };
            let (comp, ctx) = (Default::default(), Default::default());
            if name == "ChoiceParams" {
                use bae_aex_host::ipc::{Dialog, DialogAction};
                use bae_model::Value;
                let mut editor = Runner::start_for(exe, &path).unwrap();
                let dialog = Dialog {
                    action: DialogAction::Added,
                    disabled: false,
                    instance: 1,
                    owner: 0,
                    at,
                    layer: f.layer,
                    values: values.clone(),
                    controls: Default::default(),
                    comp: vec![],
                    context: Default::default(),
                };
                let result = editor
                    .dialog(
                        path.clone(),
                        index as u32,
                        dialog,
                        |_, _| None,
                        &mut |_, _| None,
                        &mut |_| unreachable!(),
                    )
                    .unwrap();
                let choice = |name| {
                    let slot = 1 + def
                        .params
                        .iter()
                        .position(|p| p.match_name.as_deref() == Some(name))
                        .unwrap() as u32;
                    result.controls[&slot].keyed_choices.as_ref().unwrap()
                };
                assert_eq!(
                    choice("green_choice")[1],
                    ("Green: some".into(), Value::Int(3))
                );
                assert_eq!(
                    choice("blue_choice")[1],
                    ("Blue: some".into(), Value::String("blue_0.5".into()))
                );
            }
            let mut run = || -> Result<Vec<u8>, bae_aex_host::ipc::RunnerError> {
                runner.load(&path, index as u32)?;
                runner.bounds(1, at, &values, f, &comp, &ctx)?;
                Ok(runner
                    .render(1, at, &values, f, &input, &[], &comp, &ctx)?
                    .to_vec())
            };
            match run() {
                Ok(data) => {
                    let middle = f.depth.row_bytes(W) * (H as usize / 2) + (W as usize / 2) * 4;
                    let center = &data[middle..middle + 4];
                    eprintln!(
                        "{name} #{index}: corner {:?}, center {center:?}",
                        &data[..4]
                    );
                    let expected = match name {
                        "ChoiceParams" => [255u8, 88, 0, 50],
                        "DepthConverter" => {
                            // ASWF 1.5.1 DepthConverter::pixelAddress advances the
                            // *source* by x scalar components, then writes four.
                            // Verify the exact unmodified example over every pixel,
                            // including all four offsets, after byte -> float -> byte.
                            let rgba = [88, 40, 100, 255];
                            for row in data.chunks_exact(f.depth.row_bytes(W)) {
                                for (x, p) in
                                    row.as_chunks::<4>().0.iter().take(W as usize).enumerate()
                                {
                                    assert_eq!(
                                        *p,
                                        [3, 0, 1, 2].map(|i| rgba[(x + i) % 4]),
                                        "x={x}"
                                    );
                                }
                            }
                            required.retain(|n| *n != name);
                            continue;
                        }
                        "Rectangle" | "OpenGL" => [255, 255, 0, 0],
                        _ => continue,
                    };
                    assert!(
                        center
                            .iter()
                            .zip(expected)
                            .all(|(&x, y)| x.abs_diff(y) <= 1),
                        "{name} {center:?}"
                    );
                    required.retain(|n| *n != name);
                }
                Err(error) => eprintln!("{name} #{index} render: {error}"),
            }
        }
    }
    assert!(
        required.is_empty(),
        "Missing required CPU examples {required:?}"
    );
}

#[test]
#[ignore = "requires tests/probe.cpp built as Probe.ofx"]
fn instance_changes_return_edits_and_enabled_state() {
    use bae_aex_host::ipc::{Dialog, DialogAction};
    use bae_model::Value;
    use std::time::{Duration, Instant};
    let path = PathBuf::from(std::env::var_os("OFX_EXAMPLES").unwrap()).join("Probe.ofx");
    let mut runner = Runner::start_for(test_runner(), &path).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let marker = temp.path().join("frame");
    let draw = {
        let path = path.clone();
        let prefix = marker.to_str().unwrap().as_bytes().to_vec();
        move |mode, value| {
            let mut worker = Runner::start_for(test_runner(), &path).unwrap();
            worker.load(&path, 0).unwrap();
            let mut frame = fixture();
            frame.output = Rect::sized(1, 1);
            let at = FrameTime {
                time: 4,
                step: 1,
                scale: 24,
            };
            let values = [
                ParamValue::Int(mode),
                ParamValue::Float(value),
                ParamValue::Arbitrary(prefix.clone()),
                ParamValue::Layer(0),
            ];
            let input = vec![0; frame.input_len()];
            let out = worker
                .render(
                    5,
                    at,
                    &values,
                    frame,
                    &input,
                    &[],
                    &Default::default(),
                    &Default::default(),
                )
                .unwrap();
            out[..4].to_vec()
        }
    };
    let in_flight = std::thread::spawn({
        let draw = draw.clone();
        move || draw(5, 0.25)
    });
    let start = Instant::now();
    while !marker.with_extension("ready").exists() {
        assert!(start.elapsed() < Duration::from_secs(8));
        std::thread::sleep(Duration::from_millis(5));
    }
    let mut next = None;
    let mut controls = Default::default();
    for mode in [4, 0] {
        let dialog = Dialog {
            action: DialogAction::Changed(1),
            disabled: false,
            instance: 5,
            owner: 0,
            at: FrameTime {
                time: 4,
                step: 1,
                scale: 24,
            },
            layer: fixture().layer,
            values: vec![
                ParamValue::Int(mode),
                ParamValue::Float(0.5),
                ParamValue::Arbitrary(vec![255, 0, 128]),
                ParamValue::Layer(0),
            ],
            controls,
            comp: vec![],
            context: Default::default(),
        };
        let result = runner
            .dialog(
                path.clone(),
                0,
                dialog,
                |_, _| None,
                &mut |_, _| None,
                &mut |_| unreachable!(),
            )
            .unwrap();
        assert_eq!(result.controls[&2].disabled, mode == 4);
        if mode == 4 {
            assert_eq!(result.controls[&2].name, "Automatic");
            if let Value::Float(value) = &result.values[0].1 {
                next = Some(*value);
            }
            std::fs::write(marker.with_extension("edited"), b"done").unwrap();
            assert_eq!(
                result.values,
                [
                    (2, Value::Float(0.75)),
                    (3, Value::Bytes(vec![128, 0, 255].into()))
                ]
            );
        } else {
            assert!(result.values.is_empty());
        }
        controls = result.controls;
    }
    assert_eq!(in_flight.join().unwrap(), [255, 64, 0, 0]);
    assert_eq!(draw(6, next.unwrap()), [255, 191, 0, 0]);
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
        let mut runner = Runner::start_for(test_runner(), &path).unwrap();
        let info = runner.load(&path, 0).unwrap();
        assert_eq!(info.params.len(), 4);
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
            ParamValue::None,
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
        (other(4, LayerTime { time: 4, scale: 24 }), &b[..]),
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

#[path = "official/overlays.rs"]
mod overlays;

#[path = "official/gpu.rs"]
mod gpu;
