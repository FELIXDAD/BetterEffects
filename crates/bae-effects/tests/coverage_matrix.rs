mod common;
use bae_effects::get;
use bae_model::{PrimPath, Value, layer_styles::RENDER_ID};
use bae_render::{
    LayerContent, OutputAlpha, RenderComp, RenderEffect, RenderLayer, RenderRequest, Renderer,
    TrackMatte, TrackMatteMode::*,
};
use glam::{DAffine2, DMat4, DVec2};
use std::time::Instant;

#[test]
fn matrix() {
    let dir = std::path::PathBuf::from(std::env::var("OUTPUT").unwrap());
    let gpu = common::context().unwrap();
    let mut renderer = Renderer::new(gpu);
    renderer
        .effects_mut()
        .register(get(RENDER_ID).unwrap().effect());
    let path = PrimPath::new("/comps/C").unwrap();
    let mut comp = RenderComp::new(path.clone(), 960, 540);
    let solid = |name: &str, x, y, w| {
        let mut layer = RenderLayer::new(
            path.child(name).unwrap(),
            LayerContent::Solid {
                color: [1.; 4],
                width: w,
                height: w,
            },
        );
        layer.transform = DAffine2::from_translation(DVec2::new(x, y));
        layer
    };
    let mut matte = solid("matte", 750., 220., 100);
    matte.visible = false;
    let mut target = solid("target", 420., 210., 120);
    target.layer_styles = Some(RenderEffect {
        path: target.path.child("layer_styles").unwrap(),
        effect: RENDER_ID.into(),
        enabled: true,
        params: vec![
            (300, Value::Bool(true)),
            (302, Value::Float(85.)),
            (305, Value::Color([1.; 4])),
            (309, Value::Float(4.)),
            (310, Value::Float(32.)),
            (311, Value::Float(50.)),
        ],
    });
    comp.layers = vec![matte, target];
    for (name, three_d, style, mode, half) in [
        ("3d-none", true, true, None, false),
        ("3d-LUMA", true, true, Some(Luma), false),
        ("3d-ALPHA", true, true, Some(Alpha), false),
        ("3d-LUMA_INVERTED", true, true, Some(LumaInverted), false),
        ("3d-ALPHA_INVERTED", true, true, Some(AlphaInverted), false),
        ("2d-luma", false, true, Some(Luma), false),
        ("3d-off", true, false, Some(Luma), false),
        ("2d-none", false, true, None, false),
        ("half-luma", true, true, Some(Luma), true),
        ("half-alpha", true, true, Some(Alpha), true),
        ("3d-color", true, false, Some(Luma), false),
    ] {
        let matte = &mut comp.layers[0];
        matte.transform = DAffine2::from_translation(if half {
            DVec2::new(0., 0.)
        } else {
            DVec2::new(750., 220.)
        });
        matte.content = LayerContent::Solid {
            color: [1.; 4],
            width: if half { 480 } else { 100 },
            height: if half { 540 } else { 100 },
        };
        let layer = &mut comp.layers[1];
        layer.matrix_3d =
            three_d.then(|| DMat4::from_translation(layer.transform.translation.extend(0.)));
        layer.layer_styles.as_mut().unwrap().params[0].1 = Value::Bool(style);
        if name == "3d-color" {
            layer.layer_styles.as_mut().unwrap().params.extend([
                (700, Value::Bool(true)),
                (702, Value::Color([1., 0., 0., 1.])),
            ]);
        }
        layer.track_matte = mode.map(|mode| TrackMatte { layer: 0, mode });
        let start = Instant::now();
        let frame = renderer
            .render_frame(&comp, &RenderRequest::full())
            .unwrap();
        renderer.wait_idle().unwrap();
        let ms = start.elapsed().as_secs_f64() * 1000.;
        let pixels = renderer
            .read_rgba8(&frame, OutputAlpha::Premultiplied)
            .unwrap();
        println!(
            "{name} {ms:.4} {:?}",
            &pixels.data[4 * (960 * 270 + 480)..4 * (960 * 270 + 481)]
        );
        bae_render::png_out::write_rgba8(&dir.join(format!("{name}.png")), &pixels).unwrap();
    }
}
