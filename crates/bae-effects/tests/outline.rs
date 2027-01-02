//! Puppet: the mesh follows its pins; pixels off the mesh are transparent.

use bae_effects::effects::puppet::MATCH_NAME;
use bae_model::PrimPath;
use bae_render::puppet::{PINS_PARAM, Pin, PinKind, pack};
use bae_render::{
    LayerContent, OutputAlpha, RenderComp, RenderEffect, RenderLayer, RenderRequest, Renderer,
};
use glam::DVec2;

fn path(s: &str) -> PrimPath {
    PrimPath::new(s).unwrap()
}

fn pin(rest: [f64; 2], position: [f64; 2]) -> Pin {
    Pin {
        kind: PinKind::Position,
        rest: DVec2::from_array(rest),
        position: DVec2::from_array(position),
        scale: 100.0,
        rotation: 0.0,
        amount: 0.3,
        extent: 15.0,
        in_front: 0.0,
    }
}
fn mask(rect: [f64; 4], feather: f32, expansion: f32, mode: MaskMode) -> RenderMask {
    let [x0, y0, x1, y1] = rect;
    let shape = BezierPath {
        closed: true,
        vertices: vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]],
        in_tangents: vec![[0.0; 2]; 4],
        out_tangents: vec![[0.0; 2]; 4],
        ..Default::default()
    };
    RenderMask {
        path: PrimPath::new(&format!("/comps/main/layers/a/masks/m{x0}")).unwrap(),
        shape,
        mode,
        inverted: false,
        opacity: 1.0,
        feather: [feather; 2],
        expansion,
        linear_falloff: false,
        motion: Vec::new(),
    }
}

use bae_effects::effects::puppet::{Mask, OUTLINES, rig, take_trace};
use bae_model::{BezierPath, Value};
use bae_render::{IRect, MaskMode, RenderMask};

fn edges(points: impl Iterator<Item = DVec2>) -> [f64; 4] {
    let (a, b) = points.fold((DVec2::splat(1e6), DVec2::splat(-1e6)), |(a, b), p| {
        (a.min(p), b.max(p))
    });
    [a.x, a.y, b.x, b.y]
}

#[test]
fn outline() {
    let ctx = bae_gpu::testing::shared_context().unwrap();
    let mut renderer = Renderer::new(ctx.clone());
    bae_effects::register(
        &mut bae_model::EffectRegistry::new(),
        renderer.effects_mut(),
    );
    let mut results = Vec::new();
    for case in [
        "plain", "masked", "soft", "expanded", "animated", "wipe", "both", "again",
    ] {
        let tag = if case == "again" { "plain" } else { case };
        let base = format!("/comps/{tag}/layers/a");
        let mut comp = RenderComp::new(path(&format!("/comps/{tag}")), 320, 180);
        let mut layer = RenderLayer::new(
            path(&base),
            LayerContent::Solid {
                color: [0.78, 0.13, 0.06, 1.],
                width: 320,
                height: 180,
            },
        );
        if case != "wipe" && case != "plain" {
            let rect = if case == "animated" {
                [60., 25., 260., 155.]
            } else {
                [90., 45., 230., 135.]
            };
            layer.masks = vec![mask(
                rect,
                if case == "soft" { 14. } else { 0. },
                if matches!(case, "soft" | "expanded") {
                    12.
                } else {
                    0.
                },
                MaskMode::Add,
            )];
        }
        if matches!(case, "both" | "wipe") {
            layer.effects.push(RenderEffect {
                path: path(&format!("{base}/effects/Wipe")),
                enabled: true,
                effect: "ADBE Linear Wipe".into(),
                params: vec![(1, Value::Float(40.)), (2, Value::Float(90.))],
            });
        }
        let p = path(&format!("{base}/effects/Puppet"));
        let pins = [pin([160., 90.], [160., 90.])];
        layer.effects.push(RenderEffect {
            path: p.clone(),
            enabled: true,
            effect: MATCH_NAME.into(),
            params: vec![(PINS_PARAM, pack(&pins))],
        });
        comp.layers.push(layer);
        let frame = renderer
            .render_frame(&comp, &RenderRequest::default())
            .unwrap();
        let data = renderer
            .read_rgba8(&frame, OutputAlpha::Premultiplied)
            .unwrap()
            .data;
        let drawn = edges(
            data.chunks(4)
                .enumerate()
                .filter(|(_, c)| c[3] > 8)
                .map(|(i, _)| DVec2::new((i % 320) as f64, (i / 320) as f64)),
        );
        let mut a = None;
        for _ in 0..50 {
            std::thread::sleep(std::time::Duration::from_millis(20));
            a = take_trace(&p);
            if a.is_some() {
                break;
            }
        }
        let r = rig(
            &pins,
            IRect::new(0, 0, 320, 180),
            |id| if id == OUTLINES { a.as_ref() } else { None },
            10.,
            3.,
        );
        let traced = a.as_ref().and_then(Mask::from_value).map(|m| {
            edges(m.on.iter().enumerate().filter(|(_, v)| **v).map(|(i, _)| {
                m.origin + DVec2::new((i % m.cols) as f64, (i / m.cols) as f64) * m.step
            }))
        });
        let mesh = edges(r.mesh.rest.iter().copied());
        println!("probe {case} drawn {drawn:?} traced {traced:?} mesh {mesh:?}");
        results.push((case, traced));
    }
    assert!(results.iter().all(|(_, t)| t.is_some()));
}
