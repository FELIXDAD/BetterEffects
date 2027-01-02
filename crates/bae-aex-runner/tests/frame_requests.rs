//! Exercise the public editor IPC with an installed effect and inspect its own log.
mod install;
use bae_aex_host::ipc::{
    CompInfo, Dialog, DialogAction, FrameContext, FrameTime, ItemView, LayerInfo, LayerKind, Runner,
};
use bae_aex_host::params::ParamValue;
use bae_aex_host::ui::{Interface, UiEvent, UiEventKind};
use std::fs;
use std::path::Path;

fn request(revision: u64, [width, height]: [u32; 2]) -> Dialog {
    let mut context = FrameContext {
        comp: Some(CompInfo {
            id: 13,
            name: "Frame checks".into(),
            width,
            height,
            frame_rate: [25, 1],
            duration: 1.,
            pixel_aspect: 1.,
            downsample: 1,
            ..Default::default()
        }),
        ..Default::default()
    };
    context.animation.document = revision;
    Dialog {
        action: DialogAction::Event(UiEvent {
            screen_origin: None,
            param: 1,
            panel: 1,
            over: None,
            kind: UiEventKind::Draw,
            frame: [0, 0, 110, 28],
            scale: 1.,
            interface: Interface::DARK,
            point: [0, 0],
            clicks: 0,
            modifiers: Default::default(),
        }),
        instance: 1,
        disabled: false,
        owner: 0,
        at: FrameTime {
            time: 0,
            step: 1,
            scale: 25,
        },
        layer: LayerInfo {
            start: 0.,
            in_point: 0.,
            out_point: 1.,
            stretch: 1.,
            draft: false,
            pixel_aspect: 1.,
            duration: 1.,
            adjustment: false,
            three_d: false,
            solid: true,
            bounds: [0., 0., f64::from(width), f64::from(height)],
            comp_background: [0.; 3],
            to_world: None,
            kind: LayerKind::Av,
            id: 1,
        },
        values: vec![ParamValue::None],
        controls: Default::default(),
        comp: vec![],
        context,
    }
}

fn probe(mode: &str, revisions: &[u64]) -> String {
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path();
    install::install_as(dir, "frame_requests", "Requests", "BAE Frame Requests");
    fs::write(dir.join("examiner-folder.txt"), dir.to_str().unwrap()).unwrap();
    fs::write(dir.join("frame-mode.txt"), mode).unwrap();
    let file = dir.join(if cfg!(windows) {
        "Requests.aex"
    } else {
        "Requests.plugin"
    });
    let mut runner = Runner::start_for(Path::new(install::RUNNER), &file).unwrap();
    let mut reads = Vec::new();
    let size = match mode {
        "item" => [240, 144],
        "layer" => [120, 72],
        _ => [12, 9],
    };
    let [width, height] = size.map(|n| n as usize);
    for &revision in revisions {
        let result = runner.dialog_with_frames(
            file.clone(),
            0,
            request(revision, size),
            |_, _, view| {
                let mut pixels = [255_u8, 0, 0, 255].repeat(width * height);
                if let Some(ItemView::Composition { draft, guides }) = view {
                    reads.push((draft, guides));
                    if guides {
                        for p in pixels[..width * 4].as_chunks_mut::<4>().0 {
                            p.copy_from_slice(&[255, 255, 0, 0]);
                        }
                    }
                    pixels[4 * (width * (height / 2) + width / 2)..][..4]
                        .copy_from_slice(&[255, 0, 255, 0]);
                }
                Some((size, pixels))
            },
            &mut |_, _| None,
            &mut |_| (Err("unexpected script".into()), 0),
        );
        if let Err(err) = result {
            panic!(
                "{mode}: {err:?}\n{}",
                fs::read_to_string(dir.join("answers.tsv")).unwrap_or_default()
            );
        }
    }
    let log = fs::read_to_string(dir.join("answers.tsv")).unwrap();
    if let Some(destination) = std::env::var_os("BAE_FRAME_LOGS") {
        fs::write(Path::new(&destination).join(format!("{mode}.tsv")), &log).unwrap();
    }
    assert!(!log.contains("draw failed"), "{log}");
    if mode == "item" {
        assert_eq!(
            reads,
            [
                (false, false),
                (true, false),
                (true, true),
                (false, false),
                (false, true)
            ]
            .repeat(2),
            "{log}"
        );
    }
    log
}

fn redraws(mode: &str) -> String {
    let log = probe(mode, &[51, 51, 52]);
    let calls = log
        .lines()
        .filter(|l| l.starts_with(&format!("frame\t{mode}\t")))
        .collect::<Vec<_>>();
    let mut expected = Vec::new();
    for (i, present) in [false, true, true, false, true].into_iter().enumerate() {
        for (n, purpose) in [41, 41, 42, 43, 44, 45].into_iter().enumerate() {
            expected.push(format!(
                "frame\t{mode}\t{}\t0\tn={n} purpose={purpose} present={present}",
                i + 1
            ));
        }
    }
    assert_eq!(calls, expected, "{log}");
    let samples = log
        .lines()
        .filter(|l| l.starts_with("frame\tpixels\t"))
        .collect::<Vec<_>>();
    let mut expected = Vec::new();
    for draw in [2, 3, 5] {
        for n in 0..6 {
            let mut pixels = [[255, 0, 0, 255]; 5];
            let size = if mode == "item" {
                pixels[4] = [255, 0, 255, 0];
                if matches!(n, 3 | 5) {
                    pixels[..2].fill([255, 255, 0, 0]);
                }
                "240x144"
            } else {
                "120x72"
            };
            expected.push(format!(
                "frame\tpixels\t{draw}\t0\tn={n} {size} argb={pixels:?}"
            ));
        }
    }
    assert_eq!(samples, expected, "{log}");
    assert!(
        log.lines()
            .filter(|l| l.starts_with("frame\tworld\t"))
            .all(|l| l.ends_with("\t0\tpresent=true checkin=0")),
        "{log}"
    );
    log
}

#[test]
fn item_options_and_receipts_follow_the_five_measured_draws() {
    let log = redraws("item");
    for (setting, values) in [
        ("FieldRender", &[0, 1, 2][..]),
        ("RenderGuideLayers", &[1, 0]),
        ("RenderQuality", &[0, 1]),
    ] {
        for value in values {
            let entry = format!("AEGP_Set{setting}\t1\t0\tset={value} get=0 read={value}");
            assert!(log.contains(&entry), "{log}");
        }
    }
}

#[test]
fn layer_requests_are_recorded_separately_from_items() {
    redraws("layer");
}

#[test]
fn disposing_options_before_delivery_keeps_both_receipts_in_order() {
    let log = probe("callbacks", &[51]);
    let mut calls = log.lines().filter(|l| l.starts_with("frame\t"));
    let mut next = |prefix: &str| {
        let line = calls.next().unwrap_or_else(|| panic!("{log}"));
        line.strip_prefix(prefix)
            .unwrap_or_else(|| panic!("{line}\n{log}"))
            .to_owned()
    };
    assert_eq!(next("frame\tmanager\t1\t0\t"), "present=true");
    assert_eq!(next("frame\tsynchronous\t1\t0\t"), "present=true");
    assert!(next("frame\tpixels\t1\t0\t").starts_with("n=0 12x9 argb="));
    assert_eq!(next("frame\tworld\t1\t0\t"), "present=true checkin=0");
    let a = next("frame\tsubmitted\t1\t0\tid=");
    let b = next("frame\tsubmitted\t1\t0\tid=");
    let (a, thread) = a.split_once(" cancel=false thread=").unwrap();
    let (b, second) = b.split_once(" cancel=true thread=").unwrap();
    assert_eq!(thread, second);
    assert_ne!(a, b);
    assert_eq!(next("frame\tcancel\t1\t0\t"), b);
    assert_eq!(next("frame\tdisposed\t1\t0\t"), "");
    assert_eq!(
        next("frame\tready\t1\t0\t"),
        format!("id={a} cancelled=0 checkin=0 thread={thread}")
    );
    assert_eq!(
        next("frame\tready\t1\t517\t"),
        format!("id={b} cancelled=1 checkin=0 thread={thread}")
    );
    assert!(calls.next().is_none(), "{log}");
}
