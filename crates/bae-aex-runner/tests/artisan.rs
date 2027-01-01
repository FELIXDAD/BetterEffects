//! Run the same ordinary and interactive registrations as the AE probe.
mod install;

use bae_aex_host::ipc::Runner;
use install::{RUNNER, install};
use std::path::Path;

#[test]
fn discovery_reports_both_renderers_without_menu_or_idle_hooks() {
    let dir = tempfile::tempdir().unwrap();
    let plugin = install(dir.path(), "artisan", true);
    let mut runner = Runner::start(Path::new(RUNNER)).unwrap();
    let found = runner.stay(&plugin, 0).unwrap();
    assert!(found.commands.is_empty());
    assert!(!found.idle);
    // Inspect the public cache record: returning success alone is not discovery.
    let saved = serde_json::to_value(&found).unwrap();
    let renderers = saved["artisans"].as_array().expect("renderer descriptions");
    for (key, name, interactive) in [
        ("BAE Test Scene", "BAE Scene", false),
        ("BAE Test View", "BAE View", true),
    ] {
        let r = renderers.iter().find(|r| r["match_name"] == key).unwrap();
        assert_eq!(r["name"], name);
        assert_eq!(r["interactive"], interactive);
        assert_eq!(r["api"], serde_json::json!([1, 0]));
        assert_eq!(r["version"], serde_json::json!([1, 3]));
        assert_eq!(r["query"], true);
        let expected = found
            .artisans
            .as_ref()
            .unwrap()
            .iter()
            .find(|r| r.match_name == key)
            .unwrap();
        let mut selected = Runner::start_for(Path::new(RUNNER), &plugin).unwrap();
        selected
            .open_artisan(&plugin, expected, Default::default())
            .unwrap();
        assert!(selected.artisan_dialog(false).is_err());
        let mut user = Runner::start_for_user(Path::new(RUNNER), &plugin).unwrap();
        user.open_artisan(&plugin, expected, Default::default())
            .unwrap();
        assert_eq!(user.artisan_dialog(true).unwrap(), None);
        let options = user.artisan_dialog(false).unwrap();
        if interactive {
            assert_eq!(options, None);
        } else {
            let bytes = options.unwrap();
            assert_eq!(bytes, b"BAE3DR01\x01");
            let mut reopened = Runner::start_for_user(Path::new(RUNNER), &plugin).unwrap();
            reopened
                .open_artisan(&plugin, expected, bytes.into())
                .unwrap();
            assert_eq!(
                reopened.artisan_dialog(false).unwrap().unwrap(),
                b"BAE3DR01\x00"
            );
        }
        let mut wrong = expected.clone();
        wrong.version[1] += 1;
        let mut stale = Runner::start_for(Path::new(RUNNER), &plugin).unwrap();
        assert!(
            stale
                .open_artisan(&plugin, &wrong, Default::default())
                .is_err()
        );
    }
}

#[test]
fn guest_can_offer_a_suite_after_registering_both_renderers() {
    use bae_aex_host::general::General;
    use bae_aex_host::params::ParamKind;
    use std::sync::Arc;

    let dir = tempfile::tempdir().unwrap();
    let guest = install(dir.path(), "offers_suite", true);
    let effect = install(dir.path(), "asks_for_suites", false);
    let names = Some(vec!["BAE Doubling Suite 1".to_string()]);
    Arc::new(General::new(vec![(guest, names)], Box::new(|_| Vec::new()))).install();
    let mut runner = Runner::start_for(Path::new(RUNNER), &effect).unwrap();
    let found = runner.describe(&effect).unwrap();
    // The effect calls the borrowed suite during setup and uses the
    // answer as its initial slider value. The provider aborts on error.
    let info = found[0].as_ref().unwrap();
    assert!(matches!(
        info.params[0].kind,
        ParamKind::IntSlider { default: 41, .. }
    ));
}

fn interactive_scene() -> bae_aex_host::canvas::Draw {
    use bae_aex_host::canvas::{Bin, Draw, Picture, Scene, Viewport};
    let mut scene = Scene {
        view: Some(Viewport {
            size: [80, 60],
            origin: [-7, 9],
            scale: [1.5f32.to_bits(), 1f32.to_bits()],
            fallow: [11, 22, 33, 255],
            checker: true,
            frozen: false,
            colors: [[0; 4], [255; 4]],
            cell: 8,
            channel: 4,
            exposure: (-1.5f32).to_bits(),
            transform: Some(44),
            lines: vec![bae_aex_host::canvas::Mark {
                kind: 0,
                points: [1., 2., 19., 22.].map(f32::to_bits),
                color: [0, 255, 0, 255],
                width: 2f32.to_bits(),
            }],
        }),
        bins: vec![Bin {
            three_d: false,
            layers: vec![],
        }],
        downsample: [1; 2],
        ..Default::default()
    };
    scene.comp.frame_rate = [24000, 1001];
    scene.comp.id = 48;
    Draw {
        scene,
        inputs: vec![],
        depth: bae_aex_host::ipc::Depth::Eight,
        output: Picture {
            index: 0,
            whole: true,
            size: [33, 17],
            origin: [0; 2],
        },
    }
}

#[test]
fn interactive_renderer_writes_blue_through_the_viewport_buffer() {
    let dir = tempfile::tempdir().unwrap();
    let plugin = install(dir.path(), "artisan", true);
    let list = Runner::start(Path::new(RUNNER))
        .unwrap()
        .stay(&plugin, 0)
        .unwrap();
    let entries = list.artisans.unwrap();
    let view = entries.iter().find(|r| r.interactive).unwrap();
    let mut child = Runner::start_for(Path::new(RUNNER), &plugin).unwrap();
    child
        .open_artisan(&plugin, view, Default::default())
        .unwrap();
    for frame in 0..2 {
        let mut draw = interactive_scene();
        draw.scene.time = frame * 1001;
        let layout = draw.layout().unwrap();
        let memory = child.frame_memory(layout.len).unwrap();
        child.draw_artisan(draw, memory.id).unwrap();
        // SAFETY: completed frame, first ARGB pixel in the current mapping.
        let pixel = unsafe { std::slice::from_raw_parts(memory.ptr.add(layout.output.start), 4) };
        assert_eq!(pixel, [255, 0, 0, 255]);
    }
    let mut export = interactive_scene();
    export.scene.view = None;
    let memory = child.frame_memory(export.layout().unwrap().len).unwrap();
    assert!(child.draw_artisan(export, memory.id).is_err());
}

#[test]
fn interactive_draws_controls_between_prepare_and_swap() {
    let dir = tempfile::tempdir().unwrap();
    let plugin = install(dir.path(), "artisan", true);
    std::fs::write(
        dir.path().join("examiner-folder.txt"),
        dir.path().to_str().unwrap(),
    )
    .unwrap();
    let entries = Runner::start(Path::new(RUNNER))
        .unwrap()
        .stay(&plugin, 0)
        .unwrap()
        .artisans
        .unwrap();
    let view = entries.iter().find(|r| r.interactive).unwrap();
    let mut child = Runner::start_for(Path::new(RUNNER), &plugin).unwrap();
    child
        .open_artisan(&plugin, view, Default::default())
        .unwrap();
    for frame in 0..3 {
        let mut draw = interactive_scene();
        draw.scene.time = frame * 1001;
        if frame == 2 {
            draw.output.size[0] += 1;
            draw.scene.view.as_mut().unwrap().lines.clear();
        }
        let memory = child.frame_memory(draw.layout().unwrap().len).unwrap();
        child.draw_artisan(draw, memory.id).unwrap();
    }
    let log = std::fs::read_to_string(dir.path().join("answers.tsv")).unwrap();
    let mut lines = log.lines();
    for _ in 0..2 {
        for (action, value) in [
            ("Clear", ""),
            ("Frozen", "0"),
            ("DrawProcs", ""),
            ("Prepare", "80,60 -7,9 1.5,1"),
            ("Color", "0,1,0,1"),
            ("Pen", "2,2"),
            ("Move", "1,2"),
            ("Line", "19,22"),
            ("Unprepare", ""),
            ("Swap", ""),
        ] {
            let entry = lines
                .find(|v| v.split('\t').nth(1) == Some(action))
                .unwrap_or_else(|| panic!("missing {action}"));
            assert!(entry.contains(&format!("\t0\t{value}")), "{entry}");
        }
    }
    assert!(lines.all(|v| !v.contains("\tDrawProcs\t")));
    let hits: Vec<_> = log
        .lines()
        .filter(|v| v.contains("\tViewport\t"))
        .map(|v| !v.ends_with("cached=0"))
        .collect();
    assert_eq!(hits, [false, true, false]);
}

#[test]
fn renderer_writes_the_shared_destination_in_each_depth() {
    use bae_aex_host::canvas::{Bin, Draw, Picture, Scene, Space, Transform};
    use bae_aex_host::ipc::Depth;
    let dir = tempfile::tempdir().unwrap();
    let plugin = install(dir.path(), "artisan", true);
    let list = Runner::start(Path::new(RUNNER))
        .unwrap()
        .stay(&plugin, 0)
        .unwrap();
    let entries = list.artisans.unwrap();
    let ordinary = entries.iter().find(|r| !r.interactive).unwrap();
    let mut child = Runner::start_for(Path::new(RUNNER), &plugin).unwrap();
    child
        .open_artisan(&plugin, ordinary, Default::default())
        .unwrap();
    let mut scene = Scene::default();
    scene.comp.id = 48;
    scene.comp.frame_rate = [24000, 1001];
    let mut matrix = [[0.; 4]; 4];
    matrix[3] = [32., -4., 1., 1.];
    // The test renderer reads and returns the original matrix.
    assert_eq!(
        child
            .artisan_transform(Transform {
                scene,
                layer: 0,
                camera: None,
                spaces: [Space::Layer, Space::Screen],
                view_time: 1001,
                matrix,
            })
            .unwrap(),
        matrix
    );
    for depth in [Depth::Eight, Depth::Sixteen, Depth::Float] {
        let mut scene = Scene::default();
        scene.bins.push(Bin {
            three_d: true,
            layers: vec![],
        });
        scene.comp.id = 48;
        scene.comp.frame_rate = [24000, 1001];
        scene.downsample = [2, 2];
        let draw = Draw {
            scene,
            depth,
            inputs: vec![],
            output: Picture {
                index: 0,
                whole: false,
                size: [33, 17],
                origin: [0; 2],
            },
        };
        let layout = draw.layout().unwrap();
        let memory = child.frame_memory(layout.len).unwrap();
        child.draw_artisan(draw, memory.id).unwrap();
        let offset = layout.output.start + depth.row_bytes(33) * 16 + depth.pixel_bytes() * 32;
        // SAFETY: draw has completed and the child still owns this mapping.
        let pixel =
            unsafe { std::slice::from_raw_parts(memory.ptr.add(offset), depth.pixel_bytes()) };
        let one = match depth {
            Depth::Eight => vec![255],
            Depth::Sixteen => 32768u16.to_ne_bytes().to_vec(),
            Depth::Float => 1.0f32.to_ne_bytes().to_vec(),
        };
        let zero = vec![0; one.len()];
        assert_eq!(pixel, [&one[..], &zero, &one, &zero].concat());
    }
}

#[test]
fn isolated_artisan_stops_on_lost_or_wedged_draw_and_reopens_cleanly() {
    use bae_aex_host::ipc::{Patience, RunnerError};
    use std::time::{Duration, Instant};
    let dir = tempfile::tempdir().unwrap();
    let plugin = install(dir.path(), "artisan", true);
    let entries = Runner::start(Path::new(RUNNER))
        .unwrap()
        .stay(&plugin, 0)
        .unwrap()
        .artisans
        .unwrap();
    for renderer in entries.iter() {
        let marker = if renderer.interactive {
            b"TEST-WAIT"
        } else {
            b"TEST-EXIT"
        };
        let open = |options: Vec<u8>| {
            let mut child = Runner::start_for(Path::new(RUNNER), &plugin).unwrap();
            child
                .open_artisan(&plugin, renderer, options.into())
                .unwrap();
            child
        };
        let mut failed = open(marker.to_vec());
        let limit = Duration::from_millis(450);
        failed.set_patience(Patience {
            min: limit,
            every: Duration::from_millis(50),
            limit,
            unwatched: limit,
            ..Patience::FRAME
        });
        let frame = || {
            let mut draw = interactive_scene();
            if !renderer.interactive {
                draw.scene.view = None;
                draw.scene.bins[0].three_d = true;
            }
            draw
        };
        let layout = frame().layout().unwrap();
        let memory = failed.frame_memory(layout.len).unwrap();
        let began = Instant::now();
        let error = failed.draw_artisan(frame(), memory.id).unwrap_err();
        assert!(began.elapsed() < Duration::from_secs(5));
        assert!(matches!(error, RunnerError::Crashed(_)), "{error:?}");
        assert!(!failed.alive());
        if renderer.interactive {
            assert!(began.elapsed() >= limit);
        }
        assert!(failed.draw_artisan(frame(), memory.id).is_err());
        let mut fresh = open(Vec::new());
        let memory = fresh.frame_memory(layout.len).unwrap();
        fresh.draw_artisan(frame(), memory.id).unwrap();
        // SAFETY: the successful call owns a fresh mapping of this layout.
        let pixel = unsafe { std::slice::from_raw_parts(memory.ptr.add(layout.output.start), 4) };
        let expected = if renderer.interactive {
            [255, 0, 0, 255]
        } else {
            [255, 0, 255, 0]
        };
        assert_eq!(pixel, expected);
    }
}
