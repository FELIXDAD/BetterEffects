//! Blending modes of adjustment layers against After Effects 26.2.1, measured at 32 bits
//! (`sampleImage`, straight colours). What the layer's effects make of the picture below goes
//! over that picture in the layer's mode, with an alpha of its own; opacity, masks and a matte
//! lead from the one to the other. (Not here: Luminescent Premul, which AE brightens where the
//! picture is see-through, and BAE does not.)

mod common;

use bae_model::{PrimPath, Value};
use bae_render::{
    BitDepth, BlendMode, LayerContent, RenderComp, RenderEffect, RenderLayer, RenderRequest,
};
use common::{Pixels, context, instance};

/// Where only the picture below is, where what the effect makes of it is as well, and where
/// only that is (of Offset; Invert leaves nothing there).
const COLUMNS: [i32; 3] = [30, 80, 130];

fn solid(name: &str, color: [f32; 4], width: u32, opacity: f32) -> RenderLayer {
    let content = LayerContent::Solid {
        color,
        width,
        height: 100,
    };
    let path = PrimPath::new(&format!("/comps/main/layers/{name}")).unwrap();
    let mut layer = RenderLayer::new(path, content);
    layer.opacity = opacity;
    layer
}

/// An orange of 50 % in the left half of the comp, over `back`, and an adjustment layer.
fn scene(effect: RenderEffect, mode: BlendMode, opacity: f32, back: bool) -> RenderComp {
    let mut adjust = solid("a", [1.0; 4], 200, opacity);
    adjust.adjustment = true;
    adjust.blend_mode = mode;
    adjust.effects = vec![effect];
    let mut comp = RenderComp::new(PrimPath::new("/comps/main").unwrap(), 200, 100);
    comp.layers = vec![adjust, solid("b", [0.8, 0.4, 0.2, 1.0], 100, 0.5)];
    if back {
        comp.layers.push(solid("w", [0.3, 0.5, 0.9, 1.0], 200, 1.0));
    }
    comp
}

fn invert() -> RenderEffect {
    instance("ADBE Invert", vec![])
}

/// Sixty pixels to the right.
fn offset() -> RenderEffect {
    instance("ADBE Offset", vec![(1, Value::Vec2([160.0, 50.0]))])
}

const NONE: [f64; 4] = [0.0; 4];
const ORANGE: [f64; 4] = [0.8, 0.4, 0.2, 0.5];

type Case = (fn() -> RenderEffect, BlendMode, f32, bool, [[f64; 4]; 3]);

fn cases() -> Vec<Case> {
    use BlendMode::*;
    // Invert: the same wherever the orange is.
    let inverted = |mode, opacity, rgb: [f64; 3]| -> Case {
        let c = [rgb[0], rgb[1], rgb[2], 0.5];
        (invert, mode, opacity, false, [c, c, NONE])
    };
    let moved = |mode, rgb: [f64; 3]| -> Case {
        let both = [rgb[0], rgb[1], rgb[2], 0.5];
        (offset, mode, 1.0, false, [NONE, both, ORANGE])
    };
    let faded = |mode, rgb: [f64; 3]| -> Case {
        let of = |a| [0.8, 0.4, 0.2, a];
        let both = [rgb[0], rgb[1], rgb[2], 0.5];
        (offset, mode, 0.4, false, [of(0.3), both, of(0.2)])
    };
    let over = |mode, at: [[f64; 3]; 3]| -> Case {
        let at = at.map(|c| [c[0], c[1], c[2], 1.0]);
        (offset, mode, 1.0, true, at)
    };
    let untouched = |effect, mode| -> Case { (effect, mode, 1.0, false, [ORANGE, ORANGE, NONE]) };
    vec![
        inverted(Normal, 1.0, [0.2, 0.6, 0.8]),
        inverted(Multiply, 1.0, [0.387, 0.413, 0.387]),
        inverted(Screen, 1.0, [0.613, 0.587, 0.613]),
        inverted(Add, 1.0, [0.667, 0.667, 0.667]),
        inverted(Overlay, 1.0, [0.560, 0.493, 0.440]),
        inverted(Darken, 1.0, [0.4, 0.467, 0.4]),
        inverted(AlphaAdd, 1.0, [0.5, 0.5, 0.5]),
        inverted(Normal, 0.4, [0.56, 0.48, 0.44]),
        inverted(Multiply, 0.4, [0.635, 0.405, 0.275]),
        inverted(Screen, 0.4, [0.725, 0.475, 0.365]),
        inverted(Add, 0.4, [0.747, 0.507, 0.387]),
        moved(Normal, [0.8, 0.4, 0.2]),
        moved(Multiply, [0.747, 0.320, 0.147]),
        moved(Screen, [0.853, 0.480, 0.253]),
        moved(Add, [1.067, 0.533, 0.267]),
        moved(Overlay, [0.840, 0.373, 0.160]),
        faded(Normal, [0.8, 0.4, 0.2]),
        faded(Multiply, [0.779, 0.368, 0.179]),
        faded(Screen, [0.821, 0.432, 0.221]),
        faded(Add, [0.907, 0.453, 0.227]),
        over(
            Multiply,
            [
                [0.165, 0.225, 0.495],
                [0.303, 0.202, 0.302],
                [0.165, 0.225, 0.495],
            ],
        ),
        over(
            Screen,
            [
                [0.685, 0.725, 0.955],
                [0.798, 0.697, 0.797],
                [0.685, 0.725, 0.955],
            ],
        ),
        over(
            Add,
            [[0.85, 0.95, 1.45], [1.1, 0.9, 1.1], [0.85, 0.95, 1.45]],
        ),
        untouched(invert, StencilAlpha),
        untouched(invert, StencilLuma),
        untouched(offset, StencilAlpha),
        untouched(offset, StencilLuma),
        untouched(invert, SilhouetteAlpha),
        untouched(invert, SilhouetteLuma),
    ]
}

fn renderer(gpu: &std::sync::Arc<bae_gpu::GpuContext>) -> bae_render::Renderer {
    let mut renderer = bae_render::Renderer::new(gpu.clone());
    let mut definitions = bae_model::EffectRegistry::new();
    bae_effects::register(&mut definitions, renderer.effects_mut());
    renderer
}

#[test]
fn adjustment_layers_blend_as_in_after_effects() {
    let Some(gpu) = context() else { return };
    let mut renderer = renderer(&gpu);
    let request = RenderRequest {
        depth: BitDepth::Float32,
        ..RenderRequest::full()
    };
    let mut wrong = Vec::new();
    for (effect, mode, opacity, back, ae) in cases() {
        let effect = effect();
        let name = format!("{} {mode} {opacity} over {back}", effect.effect);
        let comp = scene(effect, mode, opacity, back);
        let frame = renderer.render_frame(&comp, &request).unwrap();
        let picture = Pixels::download(&gpu, &frame.image);
        for (x, ae) in COLUMNS.into_iter().zip(ae) {
            let [r, g, b, a] = picture.get(x, 50).map(f64::from);
            let of = |v: f64| if a > 0.0 { v / a } else { 0.0 };
            let got = [of(r), of(g), of(b), a];
            if got.iter().zip(ae).any(|(got, ae)| (got - ae).abs() > 0.003) {
                wrong.push(format!("{name} at {x}: {got:.3?}, AE {ae:.3?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Each pixel is as it was or as the effects make it, about as many as the opacity says.
#[test]
fn an_adjustment_layer_dissolves_pixel_by_pixel() {
    let Some(gpu) = context() else { return };
    let mut renderer = renderer(&gpu);
    let mut comp = scene(invert(), BlendMode::Dissolve, 0.3, true);
    comp.layers.remove(1);
    let frame = renderer
        .render_frame(&comp, &RenderRequest::full())
        .unwrap();
    let picture = Pixels::download(&gpu, &frame.image);
    let (as_it_was, made) = ([0.3, 0.5, 0.9], [0.7, 0.5, 0.1]);
    let is = |p: &[f32; 4], c: [f32; 3]| p.iter().zip(c).all(|(p, c)| (p - c).abs() < 0.01);
    let count = |c| picture.data.iter().filter(|p| is(p, c)).count();
    let (before, after) = (count(as_it_was), count(made));
    assert_eq!(before + after, 200 * 100, "{before} {after}");
    assert!((5000..7000).contains(&after), "{after}");
}

/// One in a collapsed pre-comp is drawn over what is below that, in its mode too: Invert over
/// orange and over white, as AE 26.2.1 draws it at 8 bits.
#[test]
fn modes_of_adjustment_layers_reach_out_of_a_collapsed_pre_comp() {
    use bae_model::{FrameRate, Time};
    use bae_render::fixture::SceneBuilder;
    use bae_render::{AnimEvaluator, CompEvaluator as _, OutputAlpha};
    let Some(gpu) = context() else { return };
    let mut renderer = renderer(&gpu);
    for (mode, opacity, ae) in [
        ("multiply", 100.0, [[0, 61, 23], [0, 0, 0]]),
        ("screen", 100.0, [[255, 194, 232], [255, 255, 255]]),
        ("multiply", 50.0, [[127, 107, 24], [127, 127, 127]]),
    ] {
        let mut b = SceneBuilder::new();
        let mut comp = |name| {
            b.comp(name, 200, 100, FrameRate::FPS_25, Time::ONE_SECOND)
                .unwrap()
        };
        let (main, inner) = (comp("main"), comp("inner"));
        let adjust = (b.solid_layer(&inner, "adjust", [1.0; 4], [200, 100], [0.0; 2])).unwrap();
        b.set(&adjust, "adjustment_layer", Value::Bool(true))
            .unwrap();
        b.set(&adjust, "blend_mode", Value::Enum(mode.into()))
            .unwrap();
        b.prim(&format!("{}/effects", adjust.as_str()), "Folder")
            .unwrap();
        let effect = format!("{}/effects/invert", adjust.as_str());
        let effect = b.prim(&effect, "Effect").unwrap();
        let invert = Value::String("ADBE Invert".into());
        b.set(&effect, "match_name", invert).unwrap();
        let pre = b.layer(&main, "pre", "pre_comp", Some(&inner)).unwrap();
        b.set(&pre, "collapse_transformation", Value::Bool(true))
            .unwrap();
        b.set(&pre, "transform:opacity", Value::Float(opacity))
            .unwrap();
        let (orange, white) = ([1.0, 0.6, 0.1, 1.0], [1.0; 4]);
        b.solid_layer(&main, "orange", orange, [100, 100], [0.0; 2])
            .unwrap();
        b.solid_layer(&main, "white", white, [200, 100], [0.0; 2])
            .unwrap();
        let stage = b.into_stage();
        let comp = AnimEvaluator::new(None).evaluate(&stage, &main, Time::ZERO);
        let frame = renderer
            .render_frame(&comp.unwrap(), &RenderRequest::full())
            .unwrap();
        let picture = renderer.read_rgba8(&frame, OutputAlpha::Straight).unwrap();
        for (x, ae) in [50, 150].into_iter().zip(ae) {
            let at = (50 * 200 + x) * 4;
            let got = &picture.data[at..at + 3];
            let near = got.iter().zip(ae).all(|(got, ae)| got.abs_diff(ae) <= 2);
            assert!(near, "{mode} {opacity} at {x}: {got:?}, AE {ae:?}");
        }
    }
}

/// An adjustment layer's Motion Tile expands past the comp bounds for effects
/// after it (Transform rotation, Gaussian Blur with Repeat Edge Pixels, and
/// extreme Output Width/Height past the GPU texture limit), leaving no black
/// corners and matching the same stack on a normal layer.
#[test]
fn adjustment_motion_tile_expands_before_transform_and_blur() {
    let Some(gpu) = context() else { return };
    let mut renderer = renderer(&gpu);
    let main = PrimPath::new("/comps/main").unwrap();
    let tile = |output_pct: f64| {
        instance(
            "ADBE Tile",
            vec![
                (4, Value::Float(output_pct)),
                (5, Value::Float(output_pct)),
                (6, Value::Bool(true)),
            ],
        )
    };
    let rotate = || instance("ADBE Geometry2", vec![(7, Value::Float(15.0))]);
    let blur = || {
        instance(
            "ADBE Gaussian Blur 2",
            vec![(1, Value::Float(6.0)), (3, Value::Bool(true))],
        )
    };
    let stacks: [(&str, Vec<RenderEffect>); 3] = [
        ("tile+transform", vec![tile(200.0), rotate()]),
        ("tile+blur+transform", vec![tile(200.0), blur(), rotate()]),
        ("huge_tile+transform", vec![tile(10000.0), rotate()]),
    ];
    let corners = [(0, 0), (199, 0), (0, 99), (199, 99)];
    for (name, effects) in stacks {
        let mut adjusted = RenderComp::new(main.clone(), 200, 100);
        let mut adj = solid("adj", [1.0; 4], 200, 1.0);
        adj.adjustment = true;
        adj.effects = effects.clone();
        let left_bg = solid("left_bg", [0.8, 0.2, 0.1, 1.0], 100, 1.0);
        let right_bg = solid("right_bg", [0.1, 0.3, 0.9, 1.0], 200, 1.0);
        adjusted.layers = vec![adj, left_bg.clone(), right_bg.clone()];

        let mut inner = RenderComp::new(PrimPath::new("/comps/inner").unwrap(), 200, 100);
        inner.layers = vec![left_bg, right_bg];
        let mut direct = RenderComp::new(main.clone(), 200, 100);
        let mut direct_layer = RenderLayer::new(
            main.child("pre").unwrap(),
            LayerContent::Comp(std::sync::Arc::new(inner)),
        );
        direct_layer.effects = effects;
        direct.layers = vec![direct_layer];

        let req = RenderRequest {
            depth: BitDepth::Float32,
            ..RenderRequest::full()
        };
        let got = Pixels::download(&gpu, &renderer.render_frame(&adjusted, &req).unwrap().image);
        let want = Pixels::download(&gpu, &renderer.render_frame(&direct, &req).unwrap().image);
        for &(x, y) in &corners {
            let p = got.get(x, y);
            let dominant = if x == 0 { p[0] } else { p[2] };
            assert!(
                p[3] > 0.99 && dominant > 0.7,
                "{name}: black or wrong-colour edge at corner ({x}, {y}): {p:?}"
            );
        }
        for y in 0..100 {
            for x in 0..200 {
                let a = got.get(x, y);
                let b = want.get(x, y);
                assert!(
                    a.iter().zip(b).all(|(u, v)| (u - v).abs() < 0.002),
                    "{name} mismatch at ({x}, {y}): adjustment {a:?} vs layer {b:?}"
                );
            }
        }
    }
}

/// An adjustment layer whose effect stack produces empty bounds (such as Motion
/// Tile with 0% output width) clears the backdrop rather than leaking it.
#[test]
fn adjustment_empty_motion_tile_output_clears_backdrop() {
    let Some(gpu) = context() else { return };
    let mut renderer = renderer(&gpu);
    let comp = scene(
        instance(
            "ADBE Tile",
            vec![(4, Value::Float(0.0)), (5, Value::Float(100.0))],
        ),
        BlendMode::Normal,
        1.0,
        true,
    );
    let frame = renderer
        .render_frame(&comp, &RenderRequest::full())
        .unwrap();
    let picture = Pixels::download(&gpu, &frame.image);
    assert!(
        picture.data.iter().all(|p| p[3] < 1e-4),
        "expected empty output, got alpha {:?}",
        picture.get(100, 50)
    );
}

/// An adjustment layer above a layer expanded past the comp bounds (such as
/// Motion Tile on a lower layer, matching Sapphire S_Shake Wrap=No / Transform
/// above a Motion-Tiled pre-comp) reads the lower layer's offscreen pixels so
/// rotated/shifted corners show tiled imagery instead of black transparent
/// triangles, while Gaussian Blur with Repeat Edge Pixels still repeats the
/// comp edge.
#[test]
fn adjustment_reads_expanded_motion_tile_from_lower_layer() {
    let Some(gpu) = context() else { return };
    let mut renderer = renderer(&gpu);
    let main = PrimPath::new("/comps/main").unwrap();
    let tile = |output_pct: f64| {
        instance(
            "ADBE Tile",
            vec![
                (4, Value::Float(output_pct)),
                (5, Value::Float(output_pct)),
                (6, Value::Bool(true)),
            ],
        )
    };
    let rotate = || instance("ADBE Geometry2", vec![(7, Value::Float(15.0))]);
    let repeat_blur = || {
        instance(
            "ADBE Gaussian Blur 2",
            vec![(1, Value::Float(16.0)), (3, Value::Bool(true))],
        )
    };
    let req = RenderRequest {
        depth: BitDepth::Float32,
        ..RenderRequest::full()
    };

    let make_inner = || {
        let mut inner = RenderComp::new(PrimPath::new("/comps/inner").unwrap(), 200, 100);
        let left_bg = solid("left_bg", [0.8, 0.2, 0.1, 1.0], 100, 1.0);
        let right_bg = solid("right_bg", [0.1, 0.3, 0.9, 1.0], 200, 1.0);
        inner.layers = vec![left_bg, right_bg];
        inner
    };

    // Case 1 & 2: lower layer has Motion Tile (150% and extreme 10000%),
    // separate adjustment layer above has Transform Rotate 15 deg.
    let corners = [(0, 0), (199, 0), (0, 99), (199, 99)];
    for pct in [150.0, 10000.0] {
        let mut pre = RenderLayer::new(
            main.child("pre").unwrap(),
            LayerContent::Comp(std::sync::Arc::new(make_inner())),
        );
        pre.effects = vec![tile(pct)];

        let mut adj = solid("adj", [1.0; 4], 200, 1.0);
        adj.adjustment = true;
        adj.effects = vec![rotate()];

        let mut cross_layer = RenderComp::new(main.clone(), 200, 100);
        cross_layer.layers = vec![adj, pre.clone()];

        let mut direct = RenderComp::new(main.clone(), 200, 100);
        pre.effects.push(rotate());
        direct.layers = vec![pre];

        let got = Pixels::download(
            &gpu,
            &renderer.render_frame(&cross_layer, &req).unwrap().image,
        );
        let want = Pixels::download(&gpu, &renderer.render_frame(&direct, &req).unwrap().image);
        for &(x, y) in &corners {
            let p = got.get(x, y);
            let dominant = if x == 0 { p[0] } else { p[2] };
            assert!(
                p[3] > 0.99 && dominant > 0.7,
                "tile {pct}%: black/transparent corner at ({x}, {y}): {p:?}"
            );
        }
        for y in 0..100 {
            for x in 0..200 {
                let a = got.get(x, y);
                let b = want.get(x, y);
                assert!(
                    a.iter().zip(b).all(|(u, v)| (u - v).abs() < 0.002),
                    "tile {pct}% mismatch at ({x}, {y}): cross-layer {a:?} vs direct {b:?}"
                );
            }
        }
    }

    // Case 3: an adjustment layer as large as the comp (Invert) between the
    // lower Motion Tile layer and the rotating one works on what it covers: the
    // offscreen pixels are pulled in as they are (AE 26.2.1).
    {
        let mut pre = RenderLayer::new(
            main.child("pre").unwrap(),
            LayerContent::Comp(std::sync::Arc::new(make_inner())),
        );
        pre.effects = vec![tile(150.0)];
        let over = |name: &str, effect: RenderEffect| {
            let mut layer = solid(name, [1.0; 4], 200, 1.0);
            layer.adjustment = true;
            layer.effects = vec![effect];
            layer
        };
        let mut draw = |layers: Vec<RenderLayer>| {
            let mut comp = RenderComp::new(main.clone(), 200, 100);
            comp.layers = layers;
            Pixels::download(&gpu, &renderer.render_frame(&comp, &req).unwrap().image)
        };
        let got = draw(vec![
            over("top", rotate()),
            over("mid", invert()),
            pre.clone(),
        ]);
        let plain = draw(vec![over("top", rotate()), pre]);
        for &(x, y) in &corners {
            let (a, b) = (got.get(x, y), plain.get(x, y));
            assert!(
                a[3] > 0.99 && a.iter().zip(b).all(|(u, v)| (u - v).abs() < 0.002),
                "corner ({x}, {y}): got {a:?} vs {b:?} without the inverting layer"
            );
        }
        let (a, b) = (got.get(130, 50), plain.get(130, 50));
        assert!(
            (0..3).all(|i| (a[i] - (1.0 - b[i])).abs() < 0.002),
            "inside: {a:?} is not {b:?} inverted"
        );
    }

    // Case 4: Gaussian Blur (Repeat Edge Pixels = ON) on an adjustment layer
    // over a Motion-Tiled lower layer still repeats the comp edge rather than
    // bleeding distinct offscreen pixels in.
    {
        let mut inner = RenderComp::new(PrimPath::new("/comps/inner_edge").unwrap(), 200, 100);
        let left_strip = solid("left", [0.0, 0.0, 0.0, 1.0], 10, 1.0);
        let rest = solid("rest", [1.0, 1.0, 1.0, 1.0], 200, 1.0);
        inner.layers = vec![left_strip, rest];

        let mut tiled = RenderLayer::new(
            main.child("tiled").unwrap(),
            LayerContent::Comp(std::sync::Arc::new(inner.clone())),
        );
        // Non-mirrored tile places white pixels immediately to the left of x=0.
        tiled.effects = vec![instance(
            "ADBE Tile",
            vec![
                (4, Value::Float(200.0)),
                (5, Value::Float(200.0)),
                (6, Value::Bool(false)),
            ],
        )];
        let mut plain = RenderLayer::new(
            main.child("plain").unwrap(),
            LayerContent::Comp(std::sync::Arc::new(inner)),
        );

        let mut adj = solid("adj", [1.0; 4], 200, 1.0);
        adj.adjustment = true;
        adj.effects = vec![repeat_blur()];

        let mut with_tile = RenderComp::new(main.clone(), 200, 100);
        with_tile.layers = vec![adj.clone(), tiled];

        let mut without_tile = RenderComp::new(main.clone(), 200, 100);
        plain.effects.clear();
        without_tile.layers = vec![adj, plain];

        let got = Pixels::download(
            &gpu,
            &renderer.render_frame(&with_tile, &req).unwrap().image,
        );
        let want = Pixels::download(
            &gpu,
            &renderer.render_frame(&without_tile, &req).unwrap().image,
        );
        let a = got.get(0, 50);
        let b = want.get(0, 50);
        assert!(
            a.iter().zip(b).all(|(u, v)| (u - v).abs() < 0.002),
            "repeat-edge blur leaked offscreen pixels at (0, 50): tiled {a:?} vs plain {b:?}"
        );
    }
}
