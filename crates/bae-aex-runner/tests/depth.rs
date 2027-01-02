//! An effect reads the first 17 x 5 depth pass through a real runner, then
//! renders two more frames using the same comp list and channel reader.
mod install;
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
    let plugin = install::install(dir.path(), "reads_depth", false);
    let mut runner = Runner::start_for(Path::new(install::RUNNER), &plugin).unwrap();
    runner.load(&plugin, 0).unwrap();
    bae_aex::effect::enable_channels(&mut runner);
    let (width, height) = (17, 5);
    let footage = Footage {
        file: file.to_string_lossy().into_owned(),
        exr: Some(Box::new(ExrFrame {
            file,
            frame: None,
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

    let layers = CompList::new(vec![layer], 0.);
    let input = vec![0; Depth::Eight.world_bytes(width, height)];
    for time in 0..3 {
        let at = FrameTime {
            time,
            step: 1,
            scale: 30,
        };
        let pixels = runner
            .render(
                1,
                at,
                &[],
                frame,
                &input,
                &[],
                &layers,
                &FrameContext::default(),
            )
            .expect("read the depth plane");
        for (y, row) in pixels
            .chunks_exact(Depth::Eight.row_bytes(width))
            .enumerate()
        {
            for (x, pixel) in row.as_chunks::<4>().0.iter().take(17).enumerate() {
                let v = (y * 17 + x) as u8;
                assert_eq!(*pixel, [255, v, v, v], "frame {time} at ({x},{y})");
            }
        }
    }
}
