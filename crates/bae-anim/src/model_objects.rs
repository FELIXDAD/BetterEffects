//! Sparse model object values shared by the viewport, picking and final render.
use bae_model::{PrimPath, asset::ObjectKey};
use glam::{DMat4, DQuat, DVec3, EulerRot};
use serde::{Deserialize, Serialize};
use std::hash::{Hash, Hasher};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ObjectState {
    pub source: ObjectKey,
    pub node: Option<PrimPath>,
    pub position: [f64; 3],
    pub orientation: [f64; 3],
    pub scale: [f64; 3],
    pub hidden: bool,
}

impl ObjectState {
    pub fn new(source: ObjectKey) -> Self {
        Self {
            source,
            node: None,
            position: [0.; 3],
            orientation: [0.; 3],
            scale: [100.; 3],
            hidden: false,
        }
    }

    pub fn delta(&self) -> DMat4 {
        let [x, y, z] = self.orientation.map(f64::to_radians);
        DMat4::from_scale_rotation_translation(
            DVec3::from_array(self.scale) / 100.,
            DQuat::from_euler(EulerRot::XYZ, x, y, z),
            DVec3::from_array(self.position),
        )
    }

    fn bits(&self) -> [[u64; 3]; 3] {
        [self.position, self.orientation, self.scale].map(|v| v.map(f64::to_bits))
    }
}
impl PartialEq for ObjectState {
    fn eq(&self, other: &Self) -> bool {
        self.source == other.source
            && self.node == other.node
            && self.hidden == other.hidden
            && self.bits() == other.bits()
    }
}
impl Eq for ObjectState {}
impl Hash for ObjectState {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.source.hash(state);
        self.node.hash(state);
        self.hidden.hash(state);
        self.bits().hash(state);
    }
}
pub(crate) fn empty(values: &[ObjectState]) -> bool {
    values.is_empty()
}

/// A model reader supplies object-space frames. The animation engine only
/// passes evaluated attributes and source time across this boundary.
pub trait ObjectFrame: Send + Sync + std::fmt::Debug {
    fn matrix(
        &self,
        node: &PrimPath,
        edits: &[ObjectState],
        time: bae_model::Time,
    ) -> Option<DMat4>;
}
type FrameFactory = fn(&bae_model::Stage, &PrimPath) -> Option<std::sync::Arc<dyn ObjectFrame>>;
pub(crate) static FRAME: std::sync::OnceLock<FrameFactory> = std::sync::OnceLock::new();
pub fn set_object_frame(factory: FrameFactory) {
    let _ = FRAME.set(factory);
}
