//! Frame data sent only to a selected external renderer.
//! No application or plug-in addresses cross this boundary.

use serde::{Deserialize, Serialize};

/// One drawing operation, with its initial bin chosen by the compositor.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Scene {
    /// The compositor's groups, in the order supplied by the caller.
    pub bins: Vec<Bin>,
    /// All evaluated layers, including hidden track mattes.
    pub layers: Vec<Layer>,
    /// Group whose output the caller wants.
    pub current: usize,
    /// Composition properties in the units used by the Comp suite.
    pub comp: crate::ipc::CompInfo,
    /// Composition time in comp.frame_rate[0] units per second.
    pub time: i32,
    /// Requested composition rectangle, exclusive right and bottom.
    pub roi: crate::ipc::Rect,
    /// Field of the current render.
    pub field: Field,
    /// The destination has no underlying image.
    pub blank: bool,
    /// Horizontal and vertical reduction factors for texture requests.
    pub downsample: [i16; 2],
}

/// A progressive frame or one field of an interlaced output.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub enum Field {
    /// Both sets of rows.
    #[default]
    Frame,
    /// Upper field.
    Upper,
    /// Lower field.
    Lower,
}

/// A 3D group or an independently composited layer.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bin {
    /// Grouping is independent of the number of layers in the bin.
    pub three_d: bool,
    /// Indices into the evaluated composition, including the slice offset.
    pub layers: Vec<usize>,
}

/// Counters as reported by the renderer. Totals can be unknown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    /// Completed work and total work.
    pub work: [i32; 2],
    /// Current layer and total layers.
    pub layer: [i32; 2],
}

/// Data for a single render layer, evaluated at the frame's composition time.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Layer {
    /// Shared with the Layer suite, including its world transform.
    pub info: crate::ipc::LayerInfo,
    /// Affine-only placement for a 3D layer.
    pub flat: Option<[[f64; 4]; 4]>,
    /// Top-level layer and sublayer index when rendering an expanded stack.
    pub parent: Option<(usize, i32)>,
    /// Index into the composition, not the current bin.
    pub matte: Option<usize>,
    /// Source time selected by the evaluator, including time remapping.
    pub source_time: f64,
    /// Normalized opacity.
    pub opacity: f32,
    /// Visible and in range at this sample.
    pub active: bool,
    /// Enabled software effects.
    pub effects: i16,
    /// The compositor needs this layer flattened.
    pub flatten: bool,
}
