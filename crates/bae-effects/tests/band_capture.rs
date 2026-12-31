mod common;
use bae_model::{PrimPath, Value, layer_styles::RENDER_ID};
use bae_render::{
    LayerContent, RenderComp, RenderEffect, RenderLayer, RenderRequest, Renderer, RendererConfig,
};
use glam::{DAffine2, DVec2};
use std::{path::PathBuf, sync::Arc};
#[test]
fn capture_bands() {
    let dir = PathBuf::from(std::env::var("OUTPUT").unwrap());
    let gpu = common::context().unwrap();
    let mut renderer = Renderer::with_config(
        gpu,
        RendererConfig {
            frame_cache_bytes: 0,
            layer_cache: false,
            ..RendererConfig::default()
        },
    );
    renderer
        .effects_mut()
        .register(bae_effects::get(RENDER_ID).unwrap().effect());
    let path = PrimPath::new("/comps/Bands").unwrap();
    let mut bands = RenderComp::new(path.clone(), 640, 128);
    for (i, a) in [0., 64., 128., 191., 255.].into_iter().enumerate() {
        let mut layer = RenderLayer::new(
            path.child(&format!("Band{i}")).unwrap(),
            LayerContent::Solid {
                width: 128,
                height: 128,
                color: [1., 1., 1., a / 255.],
            },
        );
        layer.transform = DAffine2::from_translation(DVec2::new(128. * i as f64, 0.));
        bands.layers.push(layer);
    }
    let source = Arc::new(bands);
    for (name, enabled, fill) in [
        ("plain", false, 100.),
        ("glow", true, 100.),
        ("half", true, 50.),
    ] {
        let path = PrimPath::new("/comps/Result").unwrap();
        let mut comp = RenderComp::new(path.clone(), 640, 128);
        let mut layer = RenderLayer::new(
            path.child("White").unwrap(),
            LayerContent::Comp(source.clone()),
        );
        layer.layer_styles = Some(RenderEffect {
            path: layer.path.child("layer_styles").unwrap(),
            effect: RENDER_ID.into(),
            enabled,
            params: vec![
                (3, Value::Float(fill)),
                (300, Value::Bool(true)),
                (302, Value::Float(85.)),
                (305, Value::Color([1.; 4])),
                (309, Value::Float(0.)),
                (310, Value::Float(32.)),
                (311, Value::Float(50.)),
            ],
        });
        comp.layers.push(layer);
        let frame = renderer
            .render_frame(&comp, &RenderRequest::full())
            .unwrap();
        assert!(frame.effect_failures.is_empty() && frame.warnings.is_empty());
        let px = bae_render::testing::read_pixels(renderer.gpu(), &frame.image).unwrap();
        assert_eq!(px.len(), 640 * 128);
        let bytes: Vec<u8> = px.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
        std::fs::write(dir.join(format!("{name}.f32")), bytes).unwrap();
    }
}
