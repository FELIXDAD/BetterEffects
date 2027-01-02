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
    check(dir.path(), file, false);
}

#[test]
fn reverse_mapped_moments_preserve_integer_ids_and_interleave_vectors() {
    use exr::prelude::{AnyChannel, AnyChannels, Encoding, FlatSamples, Layer, LayerAttributes};
    let dir = tempfile::tempdir().unwrap();
    let file = |n| dir.path().join(format!("Depth{n:04}.exr"));
    for n in 0..3 {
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
                let samples = if name == "Z" && n == 1 {
                    (0..85).map(|p| 55. + p as f32).collect()
                } else {
                    vec![value; 85]
                };
                AnyChannel::new(name, FlatSamples::F32(samples))
            })
            .collect();
        let ids = if n == 1 {
            (3200..3285).collect()
        } else {
            vec![16_777_217; 85]
        };
        channels.push(AnyChannel::new("ObjectID", FlatSamples::U32(ids)));
        Image::from_layer(Layer::new(
            (17, 5),
            LayerAttributes::default(),
            Encoding::FAST_LOSSLESS,
            AnyChannels::sort(channels.into()),
        ))
        .write()
        .to_file(file(n))
        .unwrap();
    }
    check(dir.path(), file(0), true);
}

fn check(dir: &Path, file: std::path::PathBuf, sequence: bool) {
    let plugin = install::install(dir, "reads_depth", false);
    let mut runner = Runner::start_for(Path::new(install::RUNNER), &plugin).unwrap();
    runner.load(&plugin, 0).unwrap();
    bae_aex::effect::enable_channels(&mut runner);
    let (width, height) = (17, 5);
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
    for time in 0..if sequence { 1 } else { 3 } {
        let at = if sequence {
            FrameTime {
                time: 1024,
                step: 1024,
                scale: 25600,
            }
        } else {
            FrameTime {
                time,
                step: 1,
                scale: 30,
            }
        };
        let pixels = runner
            .render(1, at, &[], frame, &input, &[], &layers, &context)
            .expect("read the depth plane");
        for (y, row) in pixels
            .chunks_exact(Depth::Eight.row_bytes(width))
            .enumerate()
        {
            for (x, pixel) in row.as_chunks::<4>().0.iter().take(17).enumerate() {
                let v = (y * 17 + x) as u8 + if sequence { 55 } else { 0 };
                assert_eq!(*pixel, [255, v, v, v], "frame {time} at ({x},{y})");
            }
        }
    }
}
