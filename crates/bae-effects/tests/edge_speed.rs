mod common;
use bae_model::{PrimPath, Value};
use bae_render::{LayerContent, RenderComp, RenderEffect, RenderLayer, RenderRequest};
use common::{Pixels, context, instance};
use glam::{DAffine2, DVec2};
use std::sync::Arc;
fn solid(name: &str, color: [f32; 4], [width, height]: [u32; 2], at: [f64; 2]) -> RenderLayer {
    let path = PrimPath::new(&format!("/comps/main/layers/{name}")).unwrap();
    let content = LayerContent::Solid {
        color,
        width,
        height,
    };
    let mut layer = RenderLayer::new(path, content);
    layer.transform = DAffine2::from_translation(DVec2::from(at));
    layer
}

#[test]
fn what_lies_beyond_the_comp_is_there_for_an_adjustment_layer() {
    let Some(gpu) = context() else { return };
    let mut renderer = bae_render::Renderer::new(gpu.clone());
    let mut definitions = bae_model::EffectRegistry::new();
    bae_effects::register(&mut definitions, renderer.effects_mut());
    let [blue, orange] = [[0.1, 0.2, 0.6], [0.5, 0.3, 0.1]];
    let [red, yellow, white] = [[1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [1.0; 3]];
    let opposite = |c: [f32; 3]| c.map(|v| 1.0 - v);
    // The picture, in the middle of `width` x `height`, with a strip at the top where that is
    // larger.
    let picture = |[width, height]: [u32; 2]| {
        let [x, y] = [f64::from(width - 640) / 2.0, f64::from(height - 360) / 2.0];
        let square = |name: &str, [r, g, b]: [f32; 3], at: [f64; 2]| {
            let at = [at[0] + x - 35.0, at[1] + y - 25.0];
            solid(name, [r, g, b, 1.0], [70, 50], at)
        };
        let mut inner = RenderComp::new(PrimPath::new("/comps/inner").unwrap(), width, height);
        inner.layers = vec![
            square("white", white, [320.0, 200.0]),
            square("cyan", [0.0, 1.0, 1.0], [120.0, 330.0]),
            square("yellow", yellow, [600.0, 300.0]),
            square("green", [0.0, 1.0, 0.0], [300.0, 120.0]),
            square("red", red, [40.0, 60.0]),
        ];
        if width > 640 {
            let strip = solid("strip", [0.5, 0.3, 0.1, 1.0], [width, 40], [0.0; 2]);
            inner.layers.push(strip);
        }
        let ground = solid("ground", [0.1, 0.2, 0.6, 1.0], [width, height], [0.0; 2]);
        inner.layers.push(ground);
        let path = PrimPath::new("/comps/main/layers/below").unwrap();
        let mut layer = RenderLayer::new(path, LayerContent::Comp(Arc::new(inner)));
        layer.transform = DAffine2::from_translation(DVec2::new(-x, -y));
        layer
    };
    let tiles = || {
        let by = Value::Float(150.0);
        instance("ADBE Tile", vec![(4, by.clone()), (5, by)])
    };
    let turned = || instance("ADBE Geometry2", vec![(7, Value::Float(15.0))]);
    let over = |name: &str, effect: RenderEffect| {
        let mut layer = solid(name, [1.0; 4], [640, 360], [0.0; 2]);
        layer.adjustment = true;
        layer.effects = vec![effect];
        layer
    };
    let tiled = || {
        let mut layer = picture([640, 360]);
        layer.effects = vec![tiles()];
        layer
    };
    let inverted = || over("inverts", instance("ADBE Invert", Vec::new()));
    let at = |colors: [[f32; 3]; 6]| {
        let places = [(3, 3), (636, 3), (3, 356), (636, 356), (320, 3), (320, 180)];
        places.into_iter().zip(colors).collect::<Vec<_>>()
    };
    for (what, layers, ae) in [
        (
            "tiles",
            vec![over("turns", turned()), tiled()],
            at([blue, yellow, red, blue, blue, white]),
        ),
        (
            "a larger picture",
            vec![over("turns", turned()), picture([960, 540])],
            at([blue, orange, blue, blue, blue, white]),
        ),
        (
            "tiles, inverted in the comp",
            vec![over("turns", turned()), inverted(), tiled()],
            at([blue, yellow, red, blue, opposite(blue), opposite(white)]),
        ),
    ] {
        let mut comp = RenderComp::new(PrimPath::new("/comps/main").unwrap(), 640, 360);
        comp.layers = layers;
        let frame = renderer
            .render_frame(&comp, &RenderRequest::full())
            .unwrap();
        let got = Pixels::download(&gpu, &frame.image);
        for ((x, y), [r, g, b]) in ae {
            let got = got.get(x, y);
            let near = (got.iter().zip([r, g, b, 1.0])).all(|(got, ae)| (got - ae).abs() < 0.01);
            assert!(near, "{what}: {got:?} at {x}, {y}, AE {r} {g} {b}");
        }
    }
}
#[test]
fn saved_charts() {
    let Some(gpu) = context() else { return };
    let mut renderer = bae_render::Renderer::new(gpu.clone());
    let mut definitions = bae_model::EffectRegistry::new();
    bae_effects::register(&mut definitions, renderer.effects_mut());

    let [red, yellow, white] = [[1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [1.0; 3]];

    // The picture, in the middle of `width` x `height`, with a strip at the top where that is
    // larger.
    let picture = |[width, height]: [u32; 2], bg: f32| {
        let [x, y] = [f64::from(width - 640) / 2.0, f64::from(height - 360) / 2.0];
        let square = |name: &str, [r, g, b]: [f32; 3], at: [f64; 2]| {
            let at = [at[0] + x - 35.0, at[1] + y - 25.0];
            solid(name, [r, g, b, 1.0], [70, 50], at)
        };
        let mut inner = RenderComp::new(PrimPath::new("/comps/inner").unwrap(), width, height);
        inner.layers = vec![
            square("pink", [0.9, 0.4, 0.8], [480., 80.]),
            square("white", white, [320.0, 200.0]),
            square("cyan", [0.0, 1.0, 1.0], [120.0, 330.0]),
            square("yellow", yellow, [600.0, 300.0]),
            square("green", [0.0, 1.0, 0.0], [300.0, 120.0]),
            square("red", red, [40.0, 60.0]),
        ];
        if width > 640 {
            let strip = solid("strip", [0.5, 0.3, 0.1, 1.0], [width, 40], [0.0; 2]);
            inner
                .layers
                .push(solid("side", [0.3, 0.5, 0.1, 1.], [60, height], [0.; 2]));
            inner.layers.push(strip);
        }
        let ground = solid("ground", [0.1, 0.2, bg, 1.0], [width, height], [0.0; 2]);
        inner.layers.push(ground);
        let path = PrimPath::new("/comps/main/layers/below").unwrap();
        let mut layer = RenderLayer::new(path, LayerContent::Comp(Arc::new(inner)));
        layer.transform = DAffine2::from_translation(DVec2::new(-x, -y));
        layer
    };
    let tiles = || {
        let by = Value::Float(150.0);
        instance("ADBE Tile", vec![(4, by.clone()), (5, by)])
    };
    let turned = || instance("ADBE Geometry2", vec![(7, Value::Float(15.0))]);
    let over = |name: &str, effect: RenderEffect| {
        let mut layer = solid(name, [1.0; 4], [640, 360], [0.0; 2]);
        layer.adjustment = true;
        layer.effects = vec![effect];
        layer
    };
    let output = std::path::PathBuf::from(std::env::var("OUTPUT").unwrap());
    for i in 0..7 {
        let mut picture = picture(
            if i == 1 { [960, 540] } else { [640, 360] },
            0.6 - i as f32 / 200.,
        );
        let mut adjust = over("turns", turned());
        if i == 0 || i == 2 {
            picture.effects.push(tiles());
        }
        if i == 3 || i == 4 {
            adjust.effects = vec![instance("ADBE Tile", vec![(4, Value::Float(0.))])];
            if i == 4 {
                adjust.effects.push(turned());
            }
        }
        if i == 5 {
            adjust.effects.insert(0, tiles());
        }
        let mut comp = RenderComp::new(PrimPath::new("/comps/main").unwrap(), 640, 360);
        comp.layers = vec![adjust, picture];
        if i == 2 {
            comp.layers
                .insert(1, over("inverts", instance("ADBE Invert", Vec::new())));
        }
        let frame = renderer
            .render_frame(&comp, &RenderRequest::full())
            .unwrap();
        let image = renderer
            .read_rgba8(&frame, bae_render::OutputAlpha::Straight)
            .unwrap();
        std::fs::write(output.join(format!("{i}.rgba")), image.data).unwrap();
    }
}
#[test]
fn time_adjustment_regions_at_4k() {
    use std::time::Instant;
    let Some(gpu) = context() else { return };
    eprintln!(
        "adapter: {:?} {:?}",
        gpu.adapter_info().backend,
        gpu.adapter_info().device_type
    );
    for kind in ["plain", "inside", "large"] {
        let mut renderer = bae_render::Renderer::new(gpu.clone());
        let mut definitions = bae_model::EffectRegistry::new();
        bae_effects::register(&mut definitions, renderer.effects_mut());
        let large = kind == "large";
        let [w, h] = if large { [1920, 1080] } else { [3840, 2160] };
        let mut comp = RenderComp::new(PrimPath::new("/comps/main").unwrap(), w, h);
        let mut plate = RenderComp::new(PrimPath::new("/comps/plate").unwrap(), 3840, 2160);
        plate.layers = vec![
            solid("left", [0.9, 0.2, 0.1, 1.], [490, 1300], [820., 500.]),
            solid("right", [0.2, 0.7, 0.2, 1.], [1300, 730], [1640., 320.]),
            solid("bottom", [0.8, 0.5, 0.0, 1.], [2280, 540], [720., 1480.]),
            solid("background", [0.1, 0.2, 0.6, 1.], [3840, 2160], [0.; 2]),
        ];
        let mut adjust = solid("adjust", [1.; 4], [w, h], [0.; 2]);
        adjust.adjustment = true;
        adjust.effects = vec![instance(
            "ADBE Gaussian Blur 2",
            vec![(1, Value::Float(32.)), (3, Value::Bool(false))],
        )];
        let mut elapsed = Vec::new();
        let mut times = Vec::new();
        for i in 0..191 {
            let at = [f64::from(i % 37), f64::from(i / 37)];
            plate.layers[0].transform =
                DAffine2::from_translation(DVec2::new(820. + at[0], 500. + at[1]));
            let mut picture = RenderLayer::new(
                PrimPath::new("/comps/main/layers/plate").unwrap(),
                LayerContent::Comp(Arc::new(plate.clone())),
            );
            if large {
                picture.transform = DAffine2::from_translation(DVec2::new(-960., -540.));
            }
            comp.layers = if kind == "plain" {
                vec![picture]
            } else {
                vec![adjust.clone(), picture]
            };
            let now = Instant::now();
            let frame = renderer
                .render_frame(&comp, &RenderRequest::full())
                .unwrap();
            renderer.wait_idle().unwrap();
            let ms = now.elapsed().as_secs_f64() * 1000.;
            times.push(ms);
            if i >= 10 {
                elapsed.push(ms);
            }
            if i == 10 || i == 190 {
                let image = renderer
                    .read_rgba8(&frame, bae_render::OutputAlpha::Straight)
                    .unwrap();
                use std::hash::{DefaultHasher, Hasher};
                let mut hasher = DefaultHasher::new();
                hasher.write(&image.data);
                eprintln!("{kind} frame {i} digest {:016x}", hasher.finish());
            }
        }
        let output = std::path::PathBuf::from(std::env::var("OUTPUT").unwrap());
        std::fs::write(
            output.join(format!("{kind}.txt")),
            times
                .iter()
                .map(|ms| format!("{ms:.6}\n"))
                .collect::<String>(),
        )
        .unwrap();
        elapsed.sort_by(f64::total_cmp);
        let len = elapsed.len();
        eprintln!(
            "{w}x{h} {kind} {len} samples median {:.4} ms p05 {:.4} p95 {:.4}",
            elapsed[len / 2],
            elapsed[len / 20],
            elapsed[len * 19 / 20]
        );
    }
}
