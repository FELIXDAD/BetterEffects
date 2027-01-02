//! An effect reads the first 17 x 5 depth pass through a real runner, then
//! renders two more frames using the same comp list and channel reader.
mod install;
use bae_aex_host::ipc::Moment;
use bae_aex_host::ipc::{
    CompLayer, Depth, ExrFrame, Footage, Frame, FrameContext, FrameTime, LayerFacts, LayerInfo,
    LayerKind, Rect, Runner, SourceItem,
};
use bae_aex_host::layers::CompList;
use exr::prelude::{Image, SpecificChannels, Vec2, WritableImage as _};
use std::path::Path;

#[test]
fn three_frames_from_an_exr_depth_channel_match_every_sample() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("test.exr");
    let channels = SpecificChannels::build()
        .with_channel("Z")
        .with_channel("R")
        .with_pixel_fn(|pos: Vec2<usize>| ((pos.1 * 17 + pos.0) as f32, 0f32));
    Image::from_channels((17, 5), channels)
        .write()
        .to_file(&file)
        .unwrap();
    check(dir.path(), file, [17, 5], Probe::Ramp);
}

#[test]
fn reverse_mapped_moments_preserve_integer_ids_and_interleave_vectors() {
    let dir = tempfile::tempdir().unwrap();
    let file = |n| dir.path().join(format!("Depth{n:04}.exr"));
    for n in 0..3 {
        planes(&file(n), [17, 5], n == 1);
    }
    check(dir.path(), file(0), [17, 5], Probe::Sequence);
}

#[test]
fn the_measured_even_and_odd_pass_lists_keep_every_component_and_stride() {
    for (size, time) in [([16, 4], 0), ([9, 3], 1)] {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("passes.exr");
        planes(&file, size, false);
        check(dir.path(), file, size, Probe::Still(time));
    }
}

fn planes(file: &Path, [w, h]: [u32; 2], middle: bool) {
    use exr::prelude::{AnyChannel, AnyChannels, Encoding, FlatSamples, Layer, LayerAttributes};
    let len = (w * h) as usize;
    let planes = [
        ("A", 1.),
        ("B", 0.),
        ("G", 0.5),
        ("Motion.X", 2.),
        ("Motion.Y", -1.),
        ("Normal.X", 0.5),
        ("Normal.Y", -0.5),
        ("Normal.Z", 0.),
        ("R", 0.25),
        ("Z", 42.5),
    ];
    let mut channels: Vec<_> = planes
        .into_iter()
        .map(|(name, value)| {
            let samples = if name == "Z" && middle {
                (0..len).map(|p| 55. + p as f32).collect()
            } else {
                vec![value; len]
            };
            AnyChannel::new(name, FlatSamples::F32(samples))
        })
        .collect();
    let ids = if middle {
        (3200..3200 + len as u32).collect()
    } else {
        vec![16_777_217; len]
    };
    channels.push(AnyChannel::new("ObjectID", FlatSamples::U32(ids)));
    Image::from_layer(Layer::new(
        (w as usize, h as usize),
        LayerAttributes::default(),
        Encoding::FAST_LOSSLESS,
        AnyChannels::sort(channels.into()),
    ))
    .write()
    .to_file(file)
    .unwrap();
}

enum Probe {
    Ramp,
    Sequence,
    Still(i32),
}

fn check(dir: &Path, file: std::path::PathBuf, [width, height]: [u32; 2], probe: Probe) {
    let plugin = install::install(dir, "reads_depth", false);
    let mut runner = Runner::start_for(Path::new(install::RUNNER), &plugin).unwrap();
    runner.load(&plugin, 0).unwrap();
    bae_aex::effect::enable_channels(&mut runner);
    let sequence = matches!(probe, Probe::Sequence);
    let footage = Footage {
        file: file.to_string_lossy().into_owned(),
        exr: Some(std::sync::Arc::new(ExrFrame {
            file,
            frame: sequence.then_some(1),
            range: None,
            alphabetical: false,
        })),
        ..Default::default()
    };
    let facts = LayerFacts {
        source: Some(SourceItem {
            kind: "footage".into(),
            size: [width, height],
            footage: Some(footage),
            ..Default::default()
        }),
        ..Default::default()
    };
    let layer = CompLayer {
        id: 1,
        start: 0.0,
        in_point: 0.0,
        out_point: 1.0,
        stretch: 1.0,
        adjustment: false,
        three_d: false,
        kind: LayerKind::Av,
        to_world: None,
        effects: Vec::new(),
        streams: Vec::new(),
        facts: Some(facts),
        tree: None,
        text_outlines: Vec::new(),
        nested: None,
        keys: None,
        definitions: Vec::new(),
    };
    let frame = Frame {
        width,
        height,
        origin: [0, 0],
        depth: Depth::Eight,
        scale: 1.0,
        output: Rect::sized(width, height),
        asked: None,
        layer: LayerInfo {
            start: 0.0,
            in_point: 0.0,
            out_point: 1.0,
            stretch: 1.0,
            draft: false,
            pixel_aspect: 1.0,
            duration: 1.0,
            adjustment: false,
            three_d: false,
            solid: false,
            bounds: [0.0, 0.0, f64::from(width), f64::from(height)],
            comp_background: [0.0; 3],
            to_world: None,
            kind: LayerKind::Av,
            id: 1,
        },
        linear: false,
    };

    let mut context = FrameContext::default();
    if sequence {
        for (time, index) in [(0.0, 2), (0.08, 0)] {
            let mut at = layer.clone();
            let exr = at
                .facts
                .as_mut()
                .unwrap()
                .source
                .as_mut()
                .unwrap()
                .footage
                .as_mut()
                .unwrap()
                .exr
                .as_mut()
                .unwrap();
            std::sync::Arc::make_mut(exr).frame = Some(index);
            context.moments.push(Moment {
                time,
                layers: vec![at],
                masks: Vec::new(),
            });
        }
    }
    let layers = CompList::new(vec![layer], if sequence { 0.04 } else { 0. });
    let input = vec![0; Depth::Eight.world_bytes(width, height)];
    for time in 0..if matches!(probe, Probe::Ramp) { 3 } else { 1 } {
        let at = match probe {
            Probe::Sequence => FrameTime {
                time: 1024,
                step: 1024,
                scale: 25600,
            },
            Probe::Still(time) => FrameTime {
                time,
                step: 1,
                scale: 8,
            },
            Probe::Ramp => FrameTime {
                time,
                step: 1,
                scale: 30,
            },
        };
        let pixels = runner
            .render(1, at, &[], frame, &input, &[], &layers, &context)
            .expect("read the depth plane");
        for (y, row) in pixels
            .chunks_exact(Depth::Eight.row_bytes(width))
            .enumerate()
        {
            for (x, pixel) in row
                .as_chunks::<4>()
                .0
                .iter()
                .take(width as usize)
                .enumerate()
            {
                let v = if matches!(probe, Probe::Still(_)) {
                    42
                } else {
                    (y * 17 + x) as u8 + if sequence { 55 } else { 0 }
                };
                assert_eq!(*pixel, [255, v, v, v], "frame {time} at ({x},{y})");
            }
        }
    }
}
