//! Drive installed measurement effects without synthesizing system input.
mod install;

use bae_aex_host::ipc::{Dialog, DialogAction, FrameTime, LayerInfo, LayerKind, Runner};
use bae_aex_host::params::ParamValue;
use bae_aex_host::ui::{Interface, Modifiers, UiEvent, UiEventKind};
use std::path::{Path, PathBuf};

fn installed(dir: &Path, example: &str) -> PathBuf {
    install::install_as(dir, example, "Ask", "BAE Input Checks");
    let file = dir.join(if cfg!(windows) {
        "Ask.aex"
    } else {
        "Ask.plugin"
    });
    std::fs::write(dir.join("examiner-folder.txt"), dir.to_str().unwrap()).unwrap();
    file
}

fn solid(width: u32, height: u32) -> LayerInfo {
    LayerInfo {
        start: 0.,
        in_point: 0.,
        out_point: 1.,
        duration: 1.,
        stretch: 1.,
        draft: false,
        pixel_aspect: 1.,
        adjustment: false,
        three_d: false,
        solid: true,
        bounds: [0., 0., f64::from(width), f64::from(height)],
        comp_background: [0.; 3],
        to_world: None,
        kind: LayerKind::Av,
        id: 1,
    }
}

#[test]
fn the_batch_table_is_present_with_six_empty_slots_across_both_interfaces() {
    use bae_aex_host::ipc::{Depth, Frame, Rect};
    use bae_aex_host::layers::CompList;
    let dir = tempfile::tempdir().unwrap();
    let file = installed(dir.path(), "sampling_answers");
    let mut runner = Runner::start_for(Path::new(install::RUNNER), &file).unwrap();
    runner.load(&file, 0).unwrap();
    let (width, height) = (48, 32);
    let at = FrameTime {
        time: 0,
        scale: 25600,
        step: 1024,
    };
    let layers = CompList::new(Vec::new(), 0.);
    for depth in [Depth::Eight, Depth::Sixteen] {
        let frame = Frame {
            width,
            height,
            depth,
            origin: [0, 0],
            scale: 1.,
            output: Rect::sized(width, height),
            asked: None,
            layer: solid(width, height),
            linear: false,
        };
        let pixel = match depth {
            Depth::Eight => vec![255, 51, 102, 204],
            Depth::Sixteen => [32768u16, 6554, 13107, 26214]
                .into_iter()
                .flat_map(u16::to_ne_bytes)
                .collect(),
            Depth::Float => unreachable!(),
        };
        let input = pixel.repeat(depth.world_bytes(width, height) / pixel.len());
        let output = runner
            .render(1, at, &[], frame, &input, &[], &layers, &Default::default())
            .unwrap();
        assert_eq!(output, input);
    }
    let log = std::fs::read_to_string(dir.path().join("answers.tsv")).unwrap();
    assert_eq!(
        log.lines()
            .filter(|line| !line.starts_with("PF_PlatData\t"))
            .collect::<Vec<_>>(),
        include_str!("examiner/ae-batch-26.2.1.tsv")
            .lines()
            .collect::<Vec<_>>()
    );
}

#[test]
fn deprecated_platform_queries_return_the_measured_error_and_no_address() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("probe-platform"), []).unwrap();
    let file = installed(dir.path(), "sampling_answers");
    let mut runner = Runner::start_for(Path::new(install::RUNNER), &file).unwrap();
    runner.load(&file, 0).unwrap();
    let log = std::fs::read_to_string(dir.path().join("answers.tsv")).unwrap();
    for field in ["RES_REFNUM", "SP_PLUG_REF"] {
        let line = format!("PF_PlatData\t{field}\tsetup\t516\tempty");
        assert!(log.lines().any(|entry| entry == line), "{log}");
    }
}

#[test]
fn a_control_publishes_text_color_and_a_single_refresh_for_a_click() {
    let dir = tempfile::tempdir().unwrap();
    let file = installed(dir.path(), "port_answers");
    let mut runner = Runner::start_for(Path::new(install::RUNNER), &file).unwrap();
    let mut event = |kind| {
        let dialog = Dialog {
            action: DialogAction::Event(UiEvent {
                screen_origin: None,
                param: 1,
                panel: 1,
                over: None,
                kind,
                frame: [0, 0, 160, 40],
                scale: 1.,
                interface: Interface::DARK,
                point: [80, 20],
                clicks: 2,
                modifiers: Modifiers {
                    shift: true,
                    ..Default::default()
                },
            }),
            disabled: false,
            instance: 1,
            owner: 0,
            at: FrameTime {
                time: 0,
                scale: 25600,
                step: 1024,
            },
            layer: solid(160, 40),
            values: vec![ParamValue::None],
            controls: Default::default(),
            comp: vec![],
            context: Default::default(),
        };
        runner
            .dialog(
                file.clone(),
                0,
                dialog,
                |_, _| None,
                &mut |_, _| None,
                &mut |_| (Err("no active project".into()), 0),
            )
            .unwrap()
    };
    event(UiEventKind::Hover);
    let click = event(UiEventKind::Click);
    let ui = click.ui.unwrap();
    assert!(ui.handled && ui.drag && click.refresh);
    let info = ui.info.unwrap();
    assert_eq!(info.color, Some([32, 128, 200, 255]));
    assert_eq!(info.lines, ["BAE", "Input"]);
    let motion = event(UiEventKind::Drag { last: false });
    assert!(motion.ui.unwrap().drag);
    let release = event(UiEventKind::Drag { last: true });
    assert!(!release.refresh && !release.ui.unwrap().drag);
    let key = event(UiEventKind::Key(81));
    assert!(!key.ui.unwrap().handled && !key.refresh);
    let log = std::fs::read_to_string(dir.path().join("answers.tsv")).unwrap();
    let pointer: Vec<_> = log
        .lines()
        .filter_map(|line| line.strip_prefix("PF_EventExtra\t2\t"))
        .filter(|s| matches!(s.split('\t').next(), Some("9" | "2" | "3")))
        .collect();
    assert_eq!(pointer.len(), 4, "{log}");
    for (row, tag, field) in [
        (pointer[0], "9", "cursor=80,20"),
        (pointer[1], "2", "last=0"),
        (pointer[2], "3", "last=0"),
        (pointer[3], "3", "last=1"),
    ] {
        assert!(row.starts_with(tag) && row.contains(field), "{row}");
    }
    for token in [
        "comp=37x19@1 layer=41x23@2 preview=43x29@3",
        "info_draw_text\ttwo rows\tclick\t0",
        "info_draw_color\t32 128 200\tclick\t0",
        "count=2",
        "key=81",
    ] {
        assert!(log.contains(token), "{token} not found in {log}");
    }
}

#[test]
fn empty_arbitrary_default_is_flattened_without_inventing_a_value() {
    use bae_aex_host::input::Worker;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("empty-default"), []).unwrap();
    let file = installed(dir.path(), "arbitrary_answers");
    let mut keys = Worker::start_for(Path::new(install::RUNNER), &file).unwrap();
    let labels = ["BAE Arbitrary Answers #1".into(), "A #2".into()];
    let seven = bae_model::Bytes::from(vec![7]);
    let data = serde_json::json!([25, 320, 180, 1, [[6. / 25., seven], [23. / 25., seven]]]);
    let text = keys.key_column(0, 81, &labels, data).unwrap();
    assert!(
        text.as_str()
            .unwrap()
            .contains("\r\n\t6\t#007\r\n\t23\t#007\r\n")
    );
    let log = std::fs::read_to_string(dir.path().join("answers.tsv")).unwrap();
    // The effect accepts a null default and reports BAD_CALLBACK_PARAM
    // when it is asked to flatten that handle. Existing keys still print.
    let rows = log.lines().map(str::trim_end).take(3).collect::<Vec<_>>();
    let measured = include_str!("examiner/ae-empty-26.2.1.tsv");
    assert_eq!(rows, measured.lines().take(3).collect::<Vec<_>>(), "{log}");
    assert!(!log.contains("PF_Arbitrary\t81\t0\t"), "{log}");
}

/// Replay the two mouse gestures from AE without injecting OS input.
/// Only compare the observed payload, not the host clock or global event IDs.
#[test]
fn the_viewer_drag_and_stationary_layer_click_match_the_recorded_events() {
    use bae_aex_host::ui::{HANDLES, Over, Window};
    let expected = include_str!("examiner/ae-ports-26.2.1.tsv");
    let dir = tempfile::tempdir().unwrap();
    let file = installed(dir.path(), "port_answers");
    let mut runner = Runner::start_for(Path::new(install::RUNNER), &file).unwrap();
    let mut send = |window, kind, point| {
        let comp = window == Window::Comp;
        let panel = if comp { 1 } else { 2 };
        let request = Dialog {
            action: DialogAction::Event(UiEvent {
                screen_origin: None,
                param: HANDLES,
                panel,
                over: Some(Over {
                    window,
                    to_comp: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                    middle: [160., 90.],
                    to_frame: [0.5, 0., 0., 0.5, 0., 0.],
                }),
                kind,
                frame: if comp {
                    [-359, -194, 520, 285]
                } else {
                    [-359, -189, 520, 280]
                },
                scale: 1.,
                interface: Interface::DARK,
                point,
                clicks: 1,
                modifiers: Modifiers::default(),
            }),
            disabled: false,
            instance: panel,
            owner: 0,
            at: FrameTime {
                time: 0,
                scale: 25600,
                step: 1024,
            },
            layer: solid(320, 180),
            values: vec![ParamValue::None],
            controls: Default::default(),
            comp: vec![],
            context: Default::default(),
        };
        let result = runner
            .dialog(
                file.clone(),
                0,
                request,
                |_, _| None,
                &mut |_, _| None,
                &mut |_| (Err("no active project".into()), 0),
            )
            .unwrap();
        let reply = result.ui.unwrap();
        assert!(!reply.never);
        if kind == UiEventKind::Click {
            assert!(reply.drag && reply.handled && result.refresh);
        } else if let UiEventKind::Drag { last } = kind {
            assert_eq!(reply.drag, !last);
        }
    };
    for window in [Window::Comp, Window::Layer] {
        let comp = window == Window::Comp;
        send(window, UiEventKind::Draw, [0, 0]);
        if comp {
            send(window, UiEventKind::Idle, [0, 0]);
        }
        let start = if comp { [31, 21] } else { [41, 32] };
        send(window, UiEventKind::Hover, start);
        send(window, UiEventKind::Click, start);
        send(window, UiEventKind::Drag { last: false }, start);
        if comp {
            for i in 1..=20 {
                let p = [31 + 91 * i / 20, 21 + 50 * i / 20];
                send(window, UiEventKind::Drag { last: false }, p);
            }
        }
        send(
            window,
            UiEventKind::Drag { last: true },
            if comp { [122, 71] } else { start },
        );
    }
    let log = std::fs::read_to_string(dir.path().join("answers.tsv")).unwrap();
    let presses = |text: &str| {
        text.lines()
            .filter_map(|line| {
                let mut cells = line.strip_prefix("PF_EventExtra\t")?.splitn(4, '\t');
                let (window, tag, code, data) =
                    (cells.next()?, cells.next()?, cells.next()?, cells.next()?);
                if !matches!(tag, "2" | "3") {
                    return None;
                }
                let properties: Vec<_> = data
                    .split_whitespace()
                    .filter(|s| !s.starts_with("ticks=") && !s.starts_with("seq="))
                    .collect();
                Some(format!("{window} {tag} {code} {}", properties.join(" ")))
            })
            .collect::<Vec<_>>()
    };
    let reference = presses(expected);
    assert_eq!(reference.len(), 26);
    assert_eq!(presses(&log), reference, "{log}");
    for line in expected.lines().filter(|line| {
        line.starts_with("PF_REGISTER_UI\t")
            || line.contains("\tclick\t")
            || line.starts_with("PF_EventExtra\t0\t4\t")
            || line.starts_with("PF_EventExtra\t1\t4\t")
    }) {
        let row = line.strip_suffix('-').unwrap_or(line);
        assert!(
            log.lines().any(|actual| actual == row),
            "{line} not in {log}"
        );
    }
    assert!(
        log.contains("PF_EventExtra\t0\t7\t0\tflags=0 sample=0 "),
        "{log}"
    );
}

#[test]
fn comparing_an_edit_uses_two_private_copies_and_releases_the_three_temporaries() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("supervise"), []).unwrap();
    let file = installed(dir.path(), "arbitrary_answers");
    let mut runner = Runner::start_for(Path::new(install::RUNNER), &file).unwrap();
    let mut edit = |value| {
        let request = Dialog {
            action: DialogAction::Changed(1),
            disabled: false,
            instance: 1,
            owner: 0,
            at: FrameTime {
                time: 0,
                scale: 25600,
                step: 1024,
            },
            layer: solid(320, 180),
            values: vec![value],
            controls: Default::default(),
            comp: vec![],
            context: Default::default(),
        };
        runner
            .dialog(
                file.clone(),
                0,
                request,
                |_, _| None,
                &mut |_, _| None,
                &mut |_| (Err("no active project".into()), 0),
            )
            .unwrap()
            .values
    };
    assert_eq!(
        edit(ParamValue::None),
        [(1, bae_model::Value::Bytes(vec![7].into()))]
    );
    assert!(edit(ParamValue::Arbitrary(vec![7])).is_empty());
    let log = std::fs::read_to_string(dir.path().join("answers.tsv")).unwrap();
    let calls = log
        .lines()
        .filter_map(|line| line.strip_prefix("PF_Arbitrary\t81\t"))
        .map(|body| {
            let mut cells = body.split('\t');
            let op = cells.next().unwrap();
            assert_eq!(cells.next(), Some("0"), "{body}");
            op
        })
        .collect::<Vec<_>>();
    // AE 26.2.1: copy, query size, flatten, release. Every comparison
    // observed in the two-key project had the same six-call subsequence.
    assert!(calls.windows(4).any(|s| s == ["2", "3", "4", "1"]), "{log}");
    let comparisons = calls.iter().filter(|&&op| op == "7").count();
    assert_eq!(comparisons, 1, "{log}");
    assert!(
        calls
            .windows(6)
            .any(|s| s == ["2", "2", "7", "1", "1", "1"]),
        "{log}"
    );
}
