//! Sparse model object values shared by the viewport, picking and final render.
use bae_model::{PrimPath, asset::ObjectKey};
use glam::{DMat4, DQuat, DVec3, EulerRot};
use serde::{Deserialize, Serialize};
use std::hash::{Hash, Hasher};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ObjectState {
    pub source: ObjectKey,
    #[serde(default)]
    pub materials: Vec<Slot>,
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
            materials: Vec::new(),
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
            && self.materials == other.materials
            && self.node == other.node
            && self.hidden == other.hidden
            && self.bits() == other.bits()
    }
}
impl Eq for ObjectState {}
impl Hash for ObjectState {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.source.hash(state);
        self.materials.hash(state);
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

/// A sparse, linear-light material opinion. Absent channels keep following
/// changes to the imported material. The opacity channel is independent.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Slot {
    pub key: bae_model::asset::MaterialKey,
    pub base: Option<[f32; 3]>,
    pub roughness: Option<f32>,
    pub metallic: Option<f32>,
    pub opacity: Option<f32>,
}
impl Slot {
    pub fn set(&mut self, attr: &str, value: &bae_model::Value) {
        if let ("slot:base", bae_model::Value::Color([r, g, b, _])) = (attr, value) {
            self.base = Some([*r as f32, *g as f32, *b as f32]);
        } else if let Some(v) = value.as_f64() {
            let v = Some(v.clamp(0., 1.) as f32);
            match attr {
                "slot:roughness" => self.roughness = v,
                "slot:metallic" => self.metallic = v,
                "slot:opacity" => self.opacity = v,
                _ => {}
            }
        }
    }
    fn bits(&self) -> [Option<u32>; 6] {
        [
            self.base.map(|c| c[0]),
            self.base.map(|c| c[1]),
            self.base.map(|c| c[2]),
            self.roughness,
            self.metallic,
            self.opacity,
        ]
        .map(|v| v.map(f32::to_bits))
    }
}
impl PartialEq for Slot {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key && self.bits() == other.bits()
    }
}
impl Eq for Slot {}
impl Hash for Slot {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.key.hash(state);
        self.bits().hash(state);
    }
}

/// Pre-object projects stored these two sRGB colours directly on the asset.
pub const LEGACY: [(&str, &str); 2] = [
    ("model:body_color", "01  车漆"),
    ("model:roof_color", "02  顶漆"),
];
pub fn legacy_color(v: &bae_model::Value) -> Option<bae_model::Value> {
    let bae_model::Value::Color([r, g, b, _]) = v else {
        return None;
    };
    let [r, g, b] = [*r, *g, *b].map(|c| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    });
    Some(bae_model::Value::Color([r, g, b, 1.]))
}
