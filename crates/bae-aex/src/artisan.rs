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
    Some(Scene { bins, current })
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
