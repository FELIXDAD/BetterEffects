//! The external renderer bridge. Built-in renderers do not request a scene.

use bae_aex_host::canvas::{Bin, Scene};
use bae_render::three_d::Segment;

/// Preserve the compositor's grouping, including the start of a partial
/// stack. A flattened 3D precomposition can be a group all by itself.
pub fn scene(segments: &[Segment], first_layer: usize, current: usize) -> Option<Scene> {
    segments.get(current)?;
    let bins = segments
        .iter()
        .map(|segment| {
            let layers = match segment {
                Segment::Layer(index) => std::slice::from_ref(index),
                Segment::Group(indices) => indices.as_slice(),
            };
            Bin {
                three_d: matches!(segment, Segment::Group(_)),
                layers: layers.iter().map(|index| first_layer + *index).collect(),
            }
        })
        .collect();
    Some(Scene {
        bins,
        current,
        ..Scene::default()
    })
}

/// Attach the same frame and composition facts as an effect checkout.
pub fn set_target(
    scene: &mut Scene,
    comp: &bae_render::RenderComp,
    facts: &bae_render::effect::CompFacts,
    roi: bae_render::IRect,
    scale: f64,
    field: bae_aex_host::canvas::Field,
    blank: bool,
) -> Option<()> {
    if !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    let info = crate::effect::comp_info(facts, scale);
    scene.downsample = [info.downsample.try_into().ok()?; 2];
    scene.time = crate::effect::comp_ticks(comp.time, comp.frame_rate, info.frame_rate[1]);
    scene.comp = info;
    scene.field = field;
    scene.blank = blank;
    scene.roi = bae_aex_host::ipc::Rect {
        left: roi.x0,
        top: roi.y0,
        right: roi.x1,
        bottom: roi.y1,
    };
    Some(())
}

#[test]
fn bins_follow_the_existing_partial_stack_including_single_layer_groups() {
    let source = [
        Segment::Group(vec![5, 3]),
        Segment::Layer(2),
        Segment::Group(vec![1]),
    ];
    let input = scene(&source, 4, 2).unwrap();
    assert_eq!(input.current, 2);
    assert_eq!(input.bins[0].layers, [9, 7]);
    assert!(!input.bins[1].three_d);
    assert_eq!(input.bins[1].layers, [6]);
    assert!(input.bins[2].three_d);
    assert_eq!(input.bins[2].layers, [5]);
    assert!(scene(&source, 0, 3).is_none());
}

/// Retain the compositor's original indices, including non-drawing layers.
pub fn set_layers(
    scene: &mut Scene,
    comp: &bae_render::RenderComp,
    frames: Option<&dyn bae_render::graph::CompFrames>,
) {
    use bae_aex_host::canvas::Layer;
    use bae_aex_host::ipc::LayerInfo;
    use bae_render::{LayerContent, effect::LayerKind, graph};
    scene.layers = comp
        .layers
        .iter()
        .map(|l| {
            let three_d = l.matrix_3d.is_some();
            let [w, h] = l.content.known_size().unwrap_or([0; 2]);
            let effects = if l.effects_off {
                0
            } else {
                l.effects
                    .iter()
                    .filter(|e| e.enabled)
                    .count()
                    .min(i16::MAX as usize) as i16
            };
            let source = match &l.content {
                LayerContent::Footage(f) => f.source_time,
                LayerContent::Comp(inner) => inner.time,
                _ => l.time,
            };
            Layer {
                info: LayerInfo {
                    start: l.start_time.as_seconds(),
                    in_point: l.in_point.as_seconds(),
                    out_point: l.out_point.as_seconds(),
                    stretch: l.time_scale,
                    draft: l.draft(),
                    pixel_aspect: l.pixel_aspect,
                    duration: l.duration.as_seconds(),
                    adjustment: l.adjustment,
                    three_d,
                    solid: matches!(l.content, LayerContent::Solid { .. }) && !l.adjustment,
                    bounds: [0., 0., f64::from(w), f64::from(h)],
                    comp_background: scene.comp.background,
                    to_world: Some(graph::layer_world(l).to_cols_array_2d()),
                    kind: crate::effect::kind_of(LayerKind::of(&l.content)),
                    id: frames
                        .and_then(|f| f.ae_id(&l.path))
                        .unwrap_or_else(|| crate::effect::layer_id(&l.path)),
                },
                flat: three_d.then(|| graph::layer_world_2d(l).to_cols_array_2d()),
                parent: None,
                source_time: source.as_seconds(),
                opacity: l.opacity,
                matte: l.track_matte.map(|m| m.layer),
                active: l.active && l.visible,
                effects,
                flatten: l.adjustment
                    || l.layer_styles.is_some()
                    || (matches!(l.content, LayerContent::Comp(_))
                        && (effects > 0 || !l.masks.is_empty() || l.track_matte.is_some())),
            }
        })
        .collect();
}
