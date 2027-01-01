//! An effect on an adjustment layer that samples its backdrop beyond the comp
//! (CC Scale Wipe with an off-centre Center) sees what layers below drew out there
//! (Motion Tile's tiles), as AE does — not black past the comp's edges.

mod common;

use std::path::Path;

use bae_model::{PrimPath, Time, Value};
use bae_render::{
    FootageRef, LayerContent, RenderComp, RenderLayer, RenderRequest, Renderer, RendererConfig,
};
use common::{Pixels, context, instance};
use glam::DAffine2;

fn write_texture(path: &Path) {
    let (w, h) = (1920u32, 1080u32);
    let mut encoder = png::Encoder::new(
        std::io::BufWriter::new(std::fs::File::create(path).unwrap()),
        w,
        h,
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            data.extend([(x * 255 / w) as u8, (y * 255 / h) as u8, 120, 255]);
        }
    }
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&data)
        .unwrap();
}

#[test]
fn scale_wipe_on_an_adjustment_layer_keeps_the_tiles_around_the_comp() {
    let Some(gpu) = context() else { return };
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("texture.png");
    write_texture(&file);

    let mut defs = bae_model::EffectRegistry::new();
    let mut renderer = Renderer::with_config(
        gpu.clone(),
        RendererConfig {
            frame_cache_bytes: 0,
            layer_cache: false,
            ..Default::default()
        },
    );
    bae_effects::register(&mut defs, renderer.effects_mut());

    let footage_layer = || {
        let footage = FootageRef {
            asset: PrimPath::new("/assets/texture").unwrap(),
            name: "texture".into(),
            psd_layer: None,
            file_revision: 0,
            file: Some(file.clone()),
            size: Some([1920, 1080]),
            alphabetical: false,
            range: None,
            source_time: Time::ZERO,
            sequence: None,
            blend: None,
            pass: None,
            proxy_of: None,
            color: Default::default(),
        };
        let mut l = RenderLayer::new(
            PrimPath::new("/comps/main/layers/footage").unwrap(),
            LayerContent::Footage(footage),
        );
        l.transform = DAffine2::IDENTITY;
        l
    };
    let tiles = || {
        instance(
            "ADBE Tile",
            vec![
                (6, Value::Bool(true)),
                (4, Value::Float(400.0)),
                (5, Value::Float(400.0)),
            ],
        )
    };
    let wipe = |stretch: f64, center: [f64; 2]| {
        instance(
            "CC Scale Wipe",
            vec![
                (1, Value::Float(stretch)),
                (2, Value::Vec2(center)),
                (3, Value::Float(50.0)),
            ],
        )
    };

    let mut draw = |stretch: Option<f64>, center: [f64; 2]| {
        let mut pic = footage_layer();
        pic.effects = vec![tiles()];
        let mut comp = RenderComp::new(PrimPath::new("/comps/main").unwrap(), 1920, 1080);
        if let Some(s) = stretch {
            let mut adj = RenderLayer::new(
                PrimPath::new("/comps/main/layers/adj").unwrap(),
                LayerContent::Solid {
                    color: [0.0, 0.0, 0.0, 1.0],
                    width: 1920,
                    height: 1080,
                },
            );
            adj.adjustment = true;
            adj.transform = DAffine2::IDENTITY;
            adj.effects = vec![wipe(s, center)];
            comp.layers = vec![adj, pic];
        } else {
            comp.layers = vec![pic];
        }
        let frame = renderer
            .render_frame(&comp, &RenderRequest::full())
            .unwrap();
        Pixels::download(&gpu, &frame.image)
    };

    let total = (1920 * 1080) as usize;
    let non_black = |p: &Pixels| p.data.iter().filter(|c| c[3] > 0.5).count();

    let ground = draw(None, [0.0, 0.0]);
    assert_eq!(non_black(&ground), total, "tiles alone fill the comp");

    for (stretch, center) in [
        (-0.96, [1859.8, 58.7]),
        (-1.6, [1859.8, 58.7]),
        (0.8, [60.0, 1020.0]),
    ] {
        let got = draw(Some(stretch), center);
        let good = non_black(&got);
        assert!(
            good * 100 >= total * 99,
            "stretch {stretch} center {center:?}: {good}/{total} non-black pixels on the adjustment layer (black corners leaked)"
        );
    }
}
#[test]
fn scale_wipe_on_the_layer_itself_after_tiles_and_motion_keeps_no_black_edges() {
    let Some(gpu) = context() else { return };
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("texture.png");
    write_texture(&file);
    let mut defs = bae_model::EffectRegistry::new();
    let mut renderer = Renderer::with_config(
        gpu.clone(),
        RendererConfig {
            frame_cache_bytes: 0,
            layer_cache: false,
            ..Default::default()
        },
    );
    bae_effects::register(&mut defs, renderer.effects_mut());

    let tiles = || {
        instance(
            "ADBE Tile",
            vec![
                (6, Value::Bool(true)),
                (4, Value::Float(400.0)),
                (5, Value::Float(400.0)),
            ],
        )
    };
    for (move_to, deg, stretch) in [
        ([240.0, 40.0], -20.0, -0.96),
        ([-300.0, -180.0], 35.0, -1.2),
    ] {
        let footage = FootageRef {
            asset: PrimPath::new("/assets/texture").unwrap(),
            name: "texture".into(),
            psd_layer: None,
            file_revision: 0,
            file: Some(file.clone()),
            size: Some([1920, 1080]),
            alphabetical: false,
            range: None,
            source_time: Time::ZERO,
            sequence: None,
            blend: None,
            pass: None,
            proxy_of: None,
            color: Default::default(),
        };
        let mut l = RenderLayer::new(
            PrimPath::new("/comps/main/layers/footage").unwrap(),
            LayerContent::Footage(footage),
        );
        l.transform = DAffine2::IDENTITY;
        l.effects = vec![
            tiles(),
            instance(
                "ADBE Geometry2",
                vec![(2, Value::Vec2(move_to)), (5, Value::Float(deg))],
            ),
            instance(
                "CC Scale Wipe",
                vec![
                    (1, Value::Float(stretch)),
                    (2, Value::Vec2([1859.8, 58.7])),
                    (3, Value::Float(50.0)),
                ],
            ),
        ];
        let mut comp = RenderComp::new(PrimPath::new("/comps/main").unwrap(), 1920, 1080);
        comp.layers = vec![l];
        let f = renderer
            .render_frame(&comp, &RenderRequest::full())
            .unwrap();
        let p = Pixels::download(&gpu, &f.image);
        let total = (1920 * 1080) as usize;
        let opaque = p.data.iter().filter(|c| c[3] > 0.5).count();
        eprintln!(
            "same layer motion=({move_to:?}, {deg}) stretch={stretch}: opaque={opaque}/{total}"
        );
        assert!(
            opaque * 100 >= total * 98,
            "only {opaque}/{total} opaque on layer itself"
        );
    }
}
