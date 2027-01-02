//! Frame data sent only to a selected external renderer.
//! No application or plug-in addresses cross this boundary.

mod packet;
pub use packet::Packet;
use serde::{Deserialize, Serialize};

/// One drawing operation, with its initial bin chosen by the compositor.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    /// Only present for a visible interactive render.
    pub view: Option<Viewport>,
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
    /// No layer is present in any canvas bin.
    pub blank: bool,
    /// Horizontal and vertical reduction factors for texture requests.
    pub downsample: [i16; 2],
    /// Bits per color channel for receipt validation.
    pub bits: u8,
}

/// Geometry of the host viewer in device pixels, relative to its own window.
/// Floating point values travel as bits so they can also key a cached draw.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Viewport {
    /// Pixels per composition pixel, horizontal and vertical.
    pub scale: [u32; 2],
    /// Composition (0, 0) in the viewer.
    pub origin: [i32; 2],
    /// Visible size of the viewport.
    pub size: [u32; 2],
    /// RGBA outside the composition.
    pub fallow: [u8; 4],
    /// Transparency grid and its two RGBA colors.
    pub checker: bool,
    /// Keep the previous textures while navigating in adaptive mode.
    pub frozen: bool,
    /// Square size in viewer pixels.
    pub cell: u32,
    /// Alternating colors.
    pub colors: [[u8; 4]; 2],
    /// Isolated channel, with the colorize bit encoded by the viewer.
    pub channel: i32,
    /// Exposure stops as f32 bits.
    pub exposure: u32,
    /// Active display conversion, applied by the host after rendering.
    pub transform: Option<u64>,
    /// Projected camera and light controls for the viewer.
    pub lines: Vec<Mark>,
}

/// A viewer control, already projected to window pixels.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Mark {
    /// Segment, stroked ellipse or filled ellipse.
    pub kind: u8,
    /// Endpoints or opposite corners as f32 bits.
    pub points: [u32; 4],
    /// RGBA pen color and device-pixel width.
    pub color: [u8; 4],
    /// Pen width as f32 bits.
    pub width: u32,
}

/// A progressive frame or one field of an interlaced output.
#[derive(Clone, Copy, Debug, Default)]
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
#[derive(Clone, Debug)]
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
#[derive(Clone, Debug)]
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
    /// Render-graph identities for the source and its placed result.
    pub keys: [Option<u64>; 2],
}

/// A picture in the common aligned frame mapping.
#[derive(Clone, Copy, Debug)]
pub struct Picture {
    /// Index into Scene.layers. Ignored for the output.
    pub index: usize,
    /// Composited layer in comp space, or texture in source space.
    pub whole: bool,
    /// Width and height of this buffer, in pixels.
    pub size: [u32; 2],
    /// Position of its first pixel.
    pub origin: [i32; 2],
}

/// One explicit draw request, with no inline image bytes.
#[derive(Debug)]
pub struct Draw {
    /// Properties and groups for this operation.
    pub scene: Scene,
    /// All worlds have the project's channel depth.
    pub depth: crate::ipc::Depth,
    /// Texture and whole-layer dependencies.
    pub inputs: Vec<Picture>,
    /// Destination buffer.
    pub output: Picture,
}

impl Draw {
    /// Validate the descriptors on both sides before mapping their pixels.
    pub fn layout(&self) -> Option<crate::ipc::FrameLayout> {
        let valid = |p: &Picture| p.size.iter().all(|n| (1..=32767).contains(n));
        if !valid(&self.output)
            || self.inputs.len() > 32767
            || self
                .inputs
                .iter()
                .any(|p| !valid(p) || p.index >= self.scene.layers.len())
        {
            return None;
        }
        let bytes = |p: &Picture| self.depth.world_bytes(p.size[0], p.size[1]);
        Some(crate::ipc::FrameLayout::regions(
            0,
            self.inputs.iter().map(bytes),
            bytes(&self.output),
        ))
    }
}

/// Coordinate systems understood by an Artisan transform query.
#[derive(Clone, Copy, Debug, Default)]
pub enum Space {
    /// Local layer pixels.
    #[default]
    Layer,
    /// Composition world.
    World,
    /// View coordinates.
    View,
    /// Projected pixels.
    Screen,
}

/// A renderer can replace the application's initial transform. The layer
/// sample and the view need not have been evaluated at the same time.
#[derive(Clone, Debug)]
pub struct Transform {
    /// Layer and camera data at this sample.
    pub scene: Scene,
    /// Source and destination spaces.
    pub spaces: [Space; 2],
    /// Composition layer index.
    pub layer: usize,
    /// Explicit camera, absent for the default camera.
    pub camera: Option<usize>,
    /// View time in the composition's units.
    pub view_time: i32,
    /// Fallback in AE matrix order if the renderer leaves the query unanswered.
    pub matrix: [[f64; 4]; 4],
}
