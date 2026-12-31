//! Frame data sent only to a selected external renderer.
//! No application or plug-in addresses cross this boundary.

use serde::{Deserialize, Serialize};

/// One drawing operation, with its initial bin chosen by the compositor.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Scene {
    /// The compositor's groups, in the order supplied by the caller.
    pub bins: Vec<Bin>,
    /// Group whose output the caller wants.
    pub current: usize,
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
