//! Still pictures stay on the GPU as small as they can be kept: 8 bits per channel as
//! the file has them, without what is transparent around them. What an effect gets of
//! one is all of it in half floats, as ever: what repeats, tiles or outlines a layer's
//! edges draws the same bits.

mod common;

use std::path::Path;
use std::sync::Arc;

use bae_model::{EffectDef, ParamKind, PrimPath, Time, Value};
use bae_render::input::TrackMatte;
use bae_render::testing::{read_pixels, with_pictures_kept_whole};
use bae_render::{
    BitDepth, Effect, EffectParams, EncodeContext, FootageRef, GpuImage, IRect, ImageAlpha,
    LayerContent, RenderComp, RenderEffect, RenderError, RenderLayer, RenderPurpose, RenderRequest,
    Renderer, RendererConfig, Resolution, TrackMatteMode,
};
use common::instance;
use glam::{DAffine2, DVec2};

const PICTURE: [u32; 2] = [240, 160];

/// A mottled spot with soft edges (`soft`), or one cut out hard.
fn write(path: &Path, soft: bool) {
    let mut encoder = png::Encoder::new(
        std::io::BufWriter::new(std::fs::File::create(path).unwrap()),
        PICTURE[0],
        PICTURE[1],
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut data = Vec::new();
    for y in 0..PICTURE[1] {
        for x in 0..PICTURE[0] {
            let far = ((f64::from(x) - 90.0) / 60.0).hypot((f64::from(y) - 70.0) / 45.0);
            let alpha = ((1.0 - far) * 4.0).clamp(0.0, 1.0) * 255.0;
            let alpha = if soft {
                alpha
            } else {
                f64::from(u8::from(alpha > 0.0)) * 255.0
            };
            data.extend([(x * 7 + y) as u8, (y * 5) as u8, (x ^ y) as u8, alpha as u8]);
        }
    }
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&data)
        .unwrap();
}

fn picture(name: &str, file: &Path) -> RenderLayer {
    let path = PrimPath::new(&format!("/comps/main/layers/{name}")).unwrap();
    let footage = FootageRef {
        asset: PrimPath::new("/assets/picture").unwrap(),
        name: "picture".into(),
        psd_layer: None,
        file_revision: 0,
        file: Some(file.to_owned()),
        size: None,
        alphabetical: false,
        range: None,
        source_time: Time::ZERO,
        sequence: None,
        blend: None,
        pass: None,
        proxy_of: None,
        color: Default::default(),
    };
    RenderLayer::new(path, LayerContent::Footage(footage))
}

fn renderer(gpu: &Arc<bae_gpu::GpuContext>) -> Renderer {
    let config = RendererConfig {
        frame_cache_bytes: 0,
        layer_cache: false,
        ..RendererConfig::default()
    };
    let mut renderer = Renderer::with_config(gpu.clone(), config);
    bae_effects::register(
        &mut bae_model::EffectRegistry::new(),
        renderer.effects_mut(),
    );
    renderer
}

#[test]
fn effects_get_all_of_a_picture() {
    let Some(gpu) = common::context() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let (mut whole, mut kept) = (renderer(&gpu), renderer(&gpu));
    let mut check = |what: &str, comp: &RenderComp| {
        for resolution in [Resolution::Full, Resolution::Half] {
            for depth in [BitDepth::Bpc8, BitDepth::Bpc16, BitDepth::Float32] {
                let request = RenderRequest {
                    resolution,
                    depth,
                    // (With the pipelines for each blend mode.)
                    purpose: RenderPurpose::Final,
                    ..RenderRequest::full()
                };
                let draw = |renderer: &mut Renderer| {
                    let frame = renderer.render_frame(comp, &request).unwrap();
                    assert!(frame.warnings.is_empty(), "{what}: {:?}", frame.warnings);
                    read_pixels(&gpu, &frame.image).unwrap()
                };
                let before = with_pictures_kept_whole(|| draw(&mut whole));
                let now = draw(&mut kept);
                assert!(before.iter().any(|p| p[3] > 0.0), "{what}: nothing to see");
                let other = before.iter().zip(&now).filter(|(a, b)| a != b).count();
                assert_eq!(other, 0, "{what}, {resolution:?}, {depth:?}: other pixels");
            }
        }
    };
    for soft in [true, false] {
        let file = dir.path().join(format!("{soft}.png"));
        write(&file, soft);
        let comp = |layers: Vec<RenderLayer>| {
            let main = PrimPath::new("/comps/main").unwrap();
            let mut comp = RenderComp::new(main, 260, 180);
            comp.layers = layers;
            comp
        };
        let placed = |change: &dyn Fn(&mut RenderLayer)| {
            let mut layer = picture("a", &file);
            layer.transform = DAffine2::from_translation(DVec2::new(12.0, 9.0));
            change(&mut layer);
            layer
        };
        let effect = |layer: &RenderLayer, name: &str, params: Vec<(u32, Value)>| RenderEffect {
            path: layer.path.child("fx").unwrap(),
            ..instance(name, params)
        };
        for name in [
            "ADBE Gaussian Blur 2",
            "ADBE Box Blur2",
            "ADBE Tile",
            "ADBE Mirror",
            "ADBE Offset",
            "ADBE Drop Shadow",
            "ADBE Glo2",
            "ADBE Geometry2",
            "ADBE Turbulent Displace",
            "ADBE Fill",
            "ADBE Simple Choker",
            "ADBE Easy Levels2",
        ] {
            let layer = placed(&|l| l.effects = vec![effect(l, name, Vec::new())]);
            check(name, &comp(vec![layer]));
        }
        // Repeat Edge Pixels: what is there at the picture's edges, which is nothing.
        let layer = placed(&|l| {
            let params = vec![(1, Value::Float(30.0)), (3, Value::Bool(true))];
            l.effects = vec![effect(l, "ADBE Gaussian Blur 2", params)];
        });
        check("a blur that repeats the edges", &comp(vec![layer]));
        // Shadow, stroke, inner glow.
        let styled = placed(&|l| {
            l.layer_styles = Some(RenderEffect {
                path: l.path.child("layer_styles").unwrap(),
                effect: bae_model::layer_styles::RENDER_ID.into(),
                enabled: true,
                params: [100, 400, 900].map(|id| (id, Value::Bool(true))).to_vec(),
            });
        });
        check("layer styles", &comp(vec![styled]));
        // Through its own silhouette, moved.
        let mut through = placed(&|l| {
            l.track_matte = Some(TrackMatte {
                layer: 1,
                mode: TrackMatteMode::Alpha,
            });
            l.effects = vec![effect(
                l,
                "ADBE Gaussian Blur 2",
                vec![(1, Value::Float(8.0))],
            )];
        });
        let mut matte = picture("matte", &file);
        matte.transform = DAffine2::from_translation(DVec2::new(40.0, 20.0));
        matte.visible = false;
        check(
            "behind a matte",
            &comp(vec![through.clone(), matte.clone()]),
        );
        through.effects.clear();
        check("behind a matte, as it is", &comp(vec![through, matte]));
    }
}

/// CC Glass, Blobbylize, Plastic and Hair make their bump map of the colours a file has, those
/// under its transparent pixels as well (AE 26.2.1: with other colours there the picture is
/// another one, and where only the alpha has an edge there is none in the glass).
#[test]
fn bump_maps_are_made_of_all_the_colours_of_a_file() {
    let Some(gpu) = common::context() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    // The same colours everywhere they show; under the transparent pixels their own, or green.
    let file = |name: &str, green: bool, opaque: bool| {
        let path = dir.path().join(name);
        let (w, h) = (PICTURE[0] as usize, PICTURE[1] as usize);
        let mut data = Vec::new();
        for (y, x) in (0..h).flat_map(|y| (0..w).map(move |x| (y, x))) {
            let inside = (40..200).contains(&x) && (30..130).contains(&y);
            let colour = match green && !inside {
                true => [0, 255, 0],
                false => [(x / 2 + 60) as u8, 90, (y + 40) as u8],
            };
            data.extend(colour);
            data.push(if inside || opaque { 255 } else { 0 });
        }
        let out = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
        let mut encoder = png::Encoder::new(out, PICTURE[0], PICTURE[1]);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&data).unwrap();
        writer.finish().unwrap();
        path
    };
    let (own, green) = (
        file("own.png", false, false),
        file("green.png", true, false),
    );
    let whole = file("whole.png", false, true);
    let draw = |name: &str, file: &Path| {
        let mut comp = RenderComp::new(PrimPath::new("/comps/main").unwrap(), 240, 160);
        let mut layer = picture("a", file);
        // The bump map is the layer itself, as when the effect is put on.
        let own = Value::PrimRef(layer.path.clone());
        let def = common::builtin(name).registered_def();
        let maps = (def.params.iter()).filter(|p| matches!(p.kind, ParamKind::Layer));
        layer.effects = vec![RenderEffect {
            path: layer.path.child("fx").unwrap(),
            ..instance(name, maps.map(|p| (p.id, own.clone())).collect())
        }];
        comp.layers = vec![layer];
        let request = RenderRequest {
            purpose: RenderPurpose::Final,
            ..RenderRequest::full()
        };
        let frame = renderer(&gpu).render_frame(&comp, &request).unwrap();
        assert!(frame.warnings.is_empty(), "{name}: {:?}", frame.warnings);
        read_pixels(&gpu, &frame.image).unwrap()
    };
    for name in ["CC Glass", "CC Blobbylize", "CC Plastic", "CC Hair"] {
        let (own, green) = (draw(name, &own), draw(name, &green));
        let far = |a: &[[f32; 4]], b: &[[f32; 4]], x: usize| {
            let (a, b) = (a[80 * 240 + x], b[80 * 240 + x]);
            a.iter()
                .zip(b)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0, f32::max)
        };
        let most = (40..200).map(|x| far(&own, &green, x)).fold(0.0, f32::max);
        assert!(most > 0.02, "{name}: the green is not seen ({most})");
        // Hairs grow over the edges, and Blobbylize draws from beyond them.
        if name == "CC Glass" || name == "CC Plastic" {
            let whole = draw(name, &whole);
            let most = (60..180).map(|x| far(&own, &whole, x)).fold(0.0, f32::max);
            assert!(most < 0.02, "{name}: an edge in the bump map ({most})");
        }
    }
}

/// A bump map made of its own layer, chosen or left as it is when the effect is put on: the
/// file is read once for the picture and the map. (A 4K sequence took twice as long.)
#[test]
fn a_bump_map_does_not_read_its_file_again() {
    use bae_media::{AlphaOutput, FrameRequest, OpenOptions};
    let Some(gpu) = common::context() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    for name in ["CC Glass", "CC Blobbylize", "CC Plastic"] {
        for chosen in [false, true] {
            let file = dir.path().join(format!("{name} {chosen}.png"));
            write(&file, false);
            let mut comp = RenderComp::new(PrimPath::new("/comps/main").unwrap(), 240, 160);
            let mut layer = picture("a", &file);
            let own = Value::PrimRef(layer.path.clone());
            let def = common::builtin(name).registered_def();
            let maps = (def.params.iter()).filter(|p| matches!(p.kind, ParamKind::Layer));
            let maps = maps.filter(|_| chosen).map(|p| (p.id, own.clone()));
            layer.effects = vec![RenderEffect {
                path: PrimPath::new("/comps/main/layers/a/effects/fx").unwrap(),
                ..instance(name, maps.collect())
            }];
            comp.layers = vec![layer];
            let mut renderer = renderer(&gpu);
            let request = RenderRequest {
                purpose: RenderPurpose::Final,
                ..RenderRequest::full()
            };
            let frame = renderer.render_frame(&comp, &request).unwrap();
            assert!(frame.warnings.is_empty(), "{name}: {:?}", frame.warnings);
            let library = bae_render::footage::shared_media_library(&gpu).unwrap();
            let read = |alpha_output, compact| {
                let request = FrameRequest {
                    alpha_output,
                    compact,
                    ..FrameRequest::new(0)
                };
                library.is_decoded(&file, &OpenOptions::default(), &request, Time::ZERO)
            };
            assert!(
                read(AlphaOutput::Straight, false),
                "{name}, {chosen}: the map"
            );
            for compact in [false, true] {
                let twice = read(AlphaOutput::Premultiplied, compact);
                assert!(!twice, "{name}, {chosen}: read again without the colours");
            }
        }
    }
}

/// CC Ball Action has a ball where every pixel of the middle half of its cell is whole (AE
/// 26.2.1, all 1590 of a picture with soft edges); one that is a step of 8 bits below takes it
/// away, though their mean is as good as whole.
#[test]
fn a_ball_needs_every_pixel_of_its_middle() {
    let Some(gpu) = common::context() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("nearly.png");
    // Balls are 12 pixels apart, the first one at 6: one pixel 2 beside the middle of that at
    // (30, 30), and one 5 beside that at (78, 30), which is not in its middle half.
    let alpha = |x: u32, y: u32| match (x, y) {
        (32, 30) | (83, 30) => 254,
        _ => 255,
    };
    let [w, h] = PICTURE;
    let data: Vec<u8> = (0..h)
        .flat_map(|y| (0..w).flat_map(move |x| [200, 120, 40, alpha(x, y)]))
        .collect();
    let out = std::io::BufWriter::new(std::fs::File::create(&file).unwrap());
    let mut encoder = png::Encoder::new(out, w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&data).unwrap();
    writer.finish().unwrap();
    let mut comp = RenderComp::new(PrimPath::new("/comps/main").unwrap(), w, h);
    let mut layer = picture("a", &file);
    layer.effects = vec![RenderEffect {
        path: layer.path.child("fx").unwrap(),
        ..instance("CC Ball Action", Vec::new())
    }];
    comp.layers = vec![layer];
    let request = RenderRequest {
        purpose: RenderPurpose::Final,
        ..RenderRequest::full()
    };
    let frame = renderer(&gpu).render_frame(&comp, &request).unwrap();
    let pixels = read_pixels(&gpu, &frame.image).unwrap();
    let there = |x: usize, y: usize| pixels[y * w as usize + x][3] > 0.5;
    let row: Vec<bool> = [18, 30, 42, 78].map(|x| there(x, 30)).to_vec();
    assert_eq!(row, [true, false, true, true]);
}

/// Like an AE plug-in: it is handed the colours under transparent pixels without asking for
/// them, and shows them all.
struct Reveals(EffectDef);

impl Effect for Reveals {
    fn def(&self) -> &EffectDef {
        &self.0
    }

    fn takes_file_colors(&self) -> bool {
        true
    }

    fn render(
        &self,
        _: &mut EncodeContext<'_>,
        _: &EffectParams<'_>,
        input: &GpuImage,
        _: IRect,
    ) -> Result<GpuImage, RenderError> {
        let mut out = input.clone();
        out.alpha = ImageAlpha::Opaque;
        Ok(out)
    }
}

/// An effect that makes a picture opaque shows the colours its file has under transparent
/// pixels (Shift Channels, AE 26.2.1): on the picture, on a comp with it, after an effect that
/// changes the colours, and on an adjustment layer. A blur before it, or a scaled layer in the
/// comp, leaves black there, and a Motion Tile white. A plug-in gets the same.
#[test]
fn what_a_file_hides_comes_up_with_its_alpha() {
    let Some(gpu) = common::context() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("hides.png");
    let [w, h] = PICTURE;
    // Orange in the middle, green around it that is transparent.
    let inside = |x: u32, y: u32| (40..200).contains(&x) && (30..130).contains(&y);
    let data: Vec<u8> = (0..h)
        .flat_map(|y| {
            (0..w).flat_map(move |x| match inside(x, y) {
                true => [250, 190, 60, 255],
                false => [0, 255, 0, 0],
            })
        })
        .collect();
    let out = std::io::BufWriter::new(std::fs::File::create(&file).unwrap());
    let mut encoder = png::Encoder::new(out, w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&data).unwrap();
    writer.finish().unwrap();

    let comp = |name: &str, layers: Vec<RenderLayer>| {
        let path = PrimPath::new(&format!("/comps/{name}")).unwrap();
        let mut comp = RenderComp::new(path, w, h);
        comp.layers = layers;
        comp
    };
    let effect = |layer: &RenderLayer, id: &str, name: &str, params: Vec<(u32, Value)>| {
        let path = layer.path.child(id).unwrap();
        RenderEffect {
            path,
            ..instance(name, params)
        }
    };
    let plug_in = std::cell::Cell::new(false);
    let opaque = |layer: &RenderLayer| match plug_in.get() {
        true => RenderEffect {
            path: layer.path.child("opaque").unwrap(),
            effect: "test.reveals".into(),
            enabled: true,
            params: Vec::new(),
        },
        false => effect(
            layer,
            "opaque",
            "ADBE Shift Channels",
            vec![(1, Value::Int(9))],
        ),
    };
    let with = |mut layer: RenderLayer, before: &[(&str, Vec<(u32, Value)>)]| {
        layer.effects = before
            .iter()
            .map(|(name, params)| effect(&layer, "before", name, params.clone()))
            .chain([opaque(&layer)])
            .collect();
        layer
    };
    let nested = |change: &dyn Fn(&mut RenderLayer)| {
        let mut layer = picture("a", &file);
        change(&mut layer);
        let inner = Arc::new(comp("inner", vec![layer]));
        let path = PrimPath::new("/comps/main/layers/inner").unwrap();
        RenderLayer::new(path, LayerContent::Comp(inner))
    };
    let adjustment = || {
        let path = PrimPath::new("/comps/main/layers/adjust").unwrap();
        let content = LayerContent::Solid {
            color: [1.0; 4],
            width: w,
            height: h,
        };
        let mut layer = with(RenderLayer::new(path, content), &[]);
        layer.adjustment = true;
        vec![layer, picture("a", &file)]
    };
    let blur = ("ADBE Gaussian Blur 2", vec![(1, Value::Float(6.0))]);
    let tile = ("ADBE Tile", Vec::new());
    let (green, black) = ([0.0, 1.0, 0.0, 1.0], [0.0, 0.0, 0.0, 1.0]);
    let small = |l: &mut RenderLayer| l.transform = DAffine2::from_scale(DVec2::splat(0.7));
    let cases = || {
        [
            ("a picture", vec![with(picture("a", &file), &[])], green),
            ("a comp", vec![with(nested(&|_| {}), &[])], green),
            (
                "a comp after Invert",
                vec![with(nested(&|_| {}), &[("ADBE Invert", Vec::new())])],
                [1.0, 0.0, 1.0, 1.0],
            ),
            (
                "after Invert",
                vec![with(picture("a", &file), &[("ADBE Invert", Vec::new())])],
                [1.0, 0.0, 1.0, 1.0],
            ),
            ("an adjustment layer", adjustment(), green),
            (
                "after a blur",
                vec![with(picture("a", &file), std::slice::from_ref(&blur))],
                black,
            ),
            ("a scaled layer", vec![with(nested(&small), &[])], black),
            (
                "after a Motion Tile",
                vec![with(picture("a", &file), std::slice::from_ref(&tile))],
                [1.0; 4],
            ),
            (
                "a scaled layer after a Motion Tile",
                vec![with(nested(&small), std::slice::from_ref(&tile))],
                [1.0; 4],
            ),
            (
                "after a Motion Tile and Invert",
                vec![with(
                    picture("a", &file),
                    &[tile.clone(), ("ADBE Invert", Vec::new())],
                )],
                black,
            ),
        ]
    };
    let drawer = || {
        let mut renderer = renderer(&gpu);
        renderer.effects_mut().register(Arc::new(Reveals(EffectDef {
            match_name: "test.reveals".into(),
            name: "Reveals".into(),
            category: String::new(),
            plugin: None,
            params: Vec::new(),
            thread_safe: true,
            gpu: true,
        })));
        renderer
    };
    for by_a_plug_in in [false, true] {
        plug_in.set(by_a_plug_in);
        for (what, layers, expected) in cases() {
            // (What one on an adjustment layer gets in AE is not measured.)
            if by_a_plug_in && what == "an adjustment layer" {
                continue;
            }
            let request = RenderRequest {
                purpose: RenderPurpose::Final,
                ..RenderRequest::full()
            };
            let frame = drawer()
                .render_frame(&comp("main", layers), &request)
                .unwrap();
            assert!(frame.warnings.is_empty(), "{what}: {:?}", frame.warnings);
            let got = read_pixels(&gpu, &frame.image).unwrap()[(155 * w + 235) as usize];
            let off = got.iter().zip(expected).map(|(a, b)| (a - b).abs());
            let most = off.fold(0.0, f32::max);
            assert!(
                most < 0.02,
                "{what} ({by_a_plug_in}): {got:?} for {expected:?}"
            );
        }
    }
}
