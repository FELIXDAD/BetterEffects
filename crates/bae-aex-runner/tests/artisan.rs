//! Run the same ordinary and interactive registrations as the AE probe.
mod install;

use bae_aex_host::ipc::Runner;
use install::{RUNNER, install};
use std::path::Path;

/// Install the same test binary for the separate compositor test process.
#[test]
#[ignore = "requires an empty BAE_ARTISAN_FIXTURE directory"]
fn install_artisan_for_the_compositor() {
    let dir = std::path::PathBuf::from(std::env::var_os("BAE_ARTISAN_FIXTURE").unwrap());
    std::fs::create_dir_all(&dir).unwrap();
    assert!(std::fs::read_dir(&dir).unwrap().next().is_none());
    let plugin = install(&dir, "artisan", true);
    std::fs::write(dir.join("examiner-folder.txt"), dir.to_str().unwrap()).unwrap();
    std::fs::write(dir.join("textures"), b"1").unwrap();
    std::fs::write(dir.join("pair-view"), b"1").unwrap();
    std::fs::write(dir.join("plugin"), plugin.to_str().unwrap()).unwrap();
}

#[test]
fn discovery_reports_both_renderers_without_menu_or_idle_hooks() {
    let dir = tempfile::tempdir().unwrap();
    let plugin = install(dir.path(), "artisan", true);
    std::fs::write(
        dir.path().join("examiner-folder.txt"),
        dir.path().to_str().unwrap(),
    )
    .unwrap();
    let mut runner = Runner::start(Path::new(RUNNER)).unwrap();
    let found = runner.stay(&plugin, 0).unwrap();
    let log = std::fs::read_to_string(dir.path().join("answers.tsv")).unwrap();
    let order: Vec<_> = log
        .lines()
        .map(|line| {
            let mut fields = line.split('\t');
            let role = fields.next().unwrap();
            let event = fields.next().unwrap();
            assert_eq!(fields.nth(1), Some("0"));
            (role, event)
        })
        .collect();
    assert_eq!(
        order,
        [
            ("scene", "GlobalSetup"),
            ("scene", "Register"),
            ("view", "GlobalSetup"),
            ("view", "Register"),
        ]
    );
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
    let samples: Vec<_> = log
        .lines()
        .filter(|v| v.contains("\tCachedPixel\t"))
        .collect();
    assert_eq!(samples.len(), 1);
    assert!(samples[0].ends_with("\t0\t[255, 0, 0, 255]"));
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
    // No answer from the renderer keeps the caller's own transform.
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

// AE 26.2.1, a 65 by 33 composition at 24 fps. Exercise the callbacks
// through the plug-in, including a texture and its separately placed result.
#[test]
fn scene_probe_observes_bin_geometry_receipts_and_the_two_source_pixels() {
    use bae_aex_host::canvas::{Bin, Draw, Layer, Picture, Scene, Space, Transform};
    use bae_aex_host::ipc::{Depth, IDENTITY, LayerInfo, LayerKind, Rect};

    let dir = tempfile::tempdir().unwrap();
    let plugin = install(dir.path(), "artisan", true);
    std::fs::write(
        dir.path().join("examiner-folder.txt"),
        dir.path().to_str().unwrap(),
    )
    .unwrap();
    std::fs::write(dir.path().join("textures"), b"1").unwrap();
    std::fs::write(dir.path().join("identity"), b"1").unwrap();
    let entries = Runner::start(Path::new(RUNNER))
        .unwrap()
        .stay(&plugin, 0)
        .unwrap()
        .artisans
        .unwrap();
    let mut child = Runner::start_for(Path::new(RUNNER), &plugin).unwrap();
    child
        .open_artisan(
            &plugin,
            entries.iter().find(|r| !r.interactive).unwrap(),
            Default::default(),
        )
        .unwrap();

    let mut world = IDENTITY;
    world[3] = [1.5, 7.5, 5., 1.];
    let mut flat = world;
    flat[3][2] = 0.;
    let layer = Layer {
        info: LayerInfo {
            start: 0.,
            in_point: 0.,
            out_point: 1.,
            duration: 1.,
            stretch: 1.,
            draft: false,
            pixel_aspect: 1.,
            adjustment: false,
            three_d: true,
            solid: true,
            bounds: [0., 0., 31., 17.],
            comp_background: [0.; 3],
            to_world: Some(world),
            kind: LayerKind::Av,
            id: 29,
        },
        flat: Some(flat),
        parent: None,
        matte: None,
        source_time: 0.25,
        opacity: 1.,
        active: true,
        effects: 0,
        flatten: false,
        keys: [Some(51), Some(52)],
    };
    let mut camera = layer.clone();
    camera.info.kind = LayerKind::Camera;
    camera.info.id = 30;
    camera.info.solid = false;
    let mut scene = Scene {
        bins: vec![Bin {
            three_d: true,
            layers: vec![0],
        }],
        layers: vec![layer, camera],
        time: 6144,
        roi: Rect {
            left: 0,
            top: 0,
            right: 65,
            bottom: 33,
        },
        bits: 8,
        downsample: [1; 2],
        ..Default::default()
    };
    scene.comp.frame_rate = [24576, 1024];
    scene.comp.shutter = [135., -60.];
    scene.comp.motion_blur = true;
    scene.comp.width = 65;
    scene.comp.height = 33;
    scene.comp.id = 48;
    let matrix = child
        .artisan_transform(Transform {
            scene: scene.clone(),
            spaces: [Space::Layer, Space::World],
            layer: 0,
            camera: Some(1),
            view_time: 6144,
            matrix: world,
        })
        .unwrap();
    assert_ne!(world, IDENTITY);
    assert_eq!(matrix, IDENTITY);
    scene.time = 5120;
    let output = Picture {
        index: 0,
        whole: true,
        size: [65, 33],
        origin: [0; 2],
    };
    let draw = Draw {
        scene,
        depth: Depth::Eight,
        inputs: vec![
            Picture {
                whole: false,
                size: [31, 17],
                ..output
            },
            output,
        ],
        output,
    };
    let layout = draw.layout().unwrap();
    let memory = child.frame_memory(layout.len).unwrap();
    for (range, color) in layout
        .others
        .iter()
        .zip([[255u8, 41, 7, 0], [255, 0, 29, 57]])
    {
        // SAFETY: disjoint mapped inputs, still exclusively held by this caller.
        unsafe {
            memory
                .ptr
                .add(range.start)
                .copy_from_nonoverlapping(color.as_ptr(), 4)
        };
    }
    child.draw_artisan(draw, memory.id).unwrap();
    let log = std::fs::read_to_string(dir.path().join("answers.tsv")).unwrap();
    let mut lines = log.lines().filter(|l| l.starts_with("scene\t"));
    for (action, expected) in [
        ("AEGP_GetInstanceContextFromQueryContext", ""),
        ("AEGP_QueryXformGetComp", ""),
        ("AEGP_QueryXformGetLayer", ""),
        ("AEGP_QueryXformGetCamera", ""),
        (
            "AEGP_QueryXformGetTransformTime",
            "value: 6144, scale: 24576",
        ),
        ("AEGP_QueryXformGetViewTime", "value: 6144, scale: 24576"),
        (
            "Transform",
            "err=0,0 A_Matrix4 { mat: [[0.0, 0.0, 0.0, 0.0]",
        ),
        ("ReturnTransform", ""),
        ("FrameSetup", ""),
        ("AEGP_GetGlobalContextFromInstanceContext", ""),
        ("AEGP_GetGlobalData", "0"),
        ("AEGP_GetInstanceData", ""),
        ("AEGP_GetInstanceContextFromRenderContext", ""),
        ("AEGP_GetRenderData", "0"),
        ("Render", ""),
        ("Bins", "1"),
        ("InitialBinType", "1"),
        ("Progress", "0"),
        ("Layers", "1"),
        (
            "Time",
            "A_Time { value: 5120, scale: 24576 } A_Time { value: 1024, scale: 24576 }",
        ),
        ("ROI", "top: 0, left: 0, bottom: 33, right: 65"),
        ("Field", "0"),
        ("Blank", "0"),
        ("AEGP_GetCamera", ""),
        (
            "Shutter",
            "A_Time { value: 1781760, scale: 8847360 } A_Time { value: 138240, scale: 8847360 }",
        ),
        ("Downsample", "xS: 1, yS: 1"),
        ("SetDownsample", "xS: 3, yS: 2"),
        ("ChangedDownsample", "xS: 3, yS: 2"),
        ("RestoreDownsample", "xS: 1, yS: 1"),
        ("Layer", "0 "),
        ("AEGP_GetTopLayerFromLayerContext", ""),
        ("AEGP_GetTrackMatteContext", "0x0"),
        ("AEGP_ArtisanMustRenderAsLayer", "0"),
        ("AEGP_GetNumberOfSoftwareEffects", "-1"),
        ("Sublayer", " -1"),
        ("AEGP_GetRenderLayerToWorldXform", "[1.5, 7.5, 5.0, 1.0]"),
        (
            "AEGP_GetRenderLayerToWorldXform2D3D",
            "[1.5, 7.5, 0.0, 1.0]",
        ),
        (
            "AEGP_GetRenderLayerBounds",
            "top: 0, left: 0, bottom: 17, right: 31",
        ),
        ("AEGP_GetRenderOpacity", "1.0"),
        ("AEGP_IsRenderLayerActive", "1"),
        ("AEGP_MapCompToLayerTime", "value: 6144, scale: 24576"),
        ("LayerHandle", ""),
        ("Generated", ""),
        ("ReceiptStatus", "1"),
        ("DisposeReceipt", "Generated"),
        ("PlacedReceipt", ""),
        ("ReturnReceiptPixels", "PlacedReceipt"),
        ("ReceiptStatus", "1"),
        ("DisposeReceipt", "PlacedReceipt"),
        ("TextureReceipt", ""),
        ("ReturnReceiptPixels", "TextureReceipt"),
        ("ReceiptStatus", "1"),
        ("DisposeReceipt", "TextureReceipt"),
        ("Texture", ""),
        ("InputPixel", "Texture [255, 41, 7, 0]"),
        ("Release", "Texture"),
        ("Whole", ""),
        ("InputPixel", "Whole [255, 0, 29, 57]"),
        ("Release", "Whole"),
        ("LayerID", "29"),
        ("Comp", ""),
        ("Target", ""),
        ("World", "65x33 stride=320 type=1 err=0,0"),
        ("SelectBin", "0"),
        ("BinType", "1"),
        ("BinLayers", "1"),
        ("LayerProgress", "1"),
        ("Progress", "1"),
        ("Rendered", ""),
        ("FrameSetdown", ""),
    ] {
        let line = lines
            .find(|v| v.split('\t').nth(1) == Some(action))
            .unwrap_or_else(|| panic!("missing {action} in {log}"));
        let mut fields = line.split('\t').skip(3);
        assert_eq!(fields.next(), Some("0"), "{line}");
        let got = fields.next().unwrap();
        assert!(
            if expected.is_empty() {
                !matches!(got, "0" | "0x0" | "")
            } else if expected.parse::<i32>().is_ok() {
                got == expected
            } else {
                got.contains(expected)
            },
            "{line} expected {expected}"
        );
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
