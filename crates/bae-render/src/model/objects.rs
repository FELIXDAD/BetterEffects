//! Imported node identities and instance transforms. Parts remain in the
//! original GPU buffers even while dragging or hiding a parent.
use super::{Shown, motion::Body};
use bae_anim::model_objects::ObjectState;
use bae_model::asset::ObjectKey;
use glam::{DMat4, Mat4, Vec3};
use rustc_hash::FxHashMap;
use std::ops::Range;

#[derive(Debug, Default)]
pub struct Tree {
    pub nodes: Vec<Node>,
    pub owners: Vec<usize>,
    pub to_model: DMat4,
    pub(crate) package: FxHashMap<String, Vec<String>>,
    paths: FxHashMap<String, usize>,
    names: FxHashMap<String, Vec<usize>>,
}
#[derive(Debug)]
pub struct Node {
    pub key: ObjectKey,
    pub parent: Option<usize>,
    pub collections: Vec<Vec<String>>,
    pub world: DMat4,
    pub parts: Range<usize>,
    pub bounds: [[f32; 3]; 2],
}
#[derive(Clone, Copy, Debug)]
pub struct Instance {
    /// The incoming source frame with ancestor edits applied.
    pub base: DMat4,
    pub world: DMat4,
    /// Difference from the frame already baked into the vertex buffer.
    pub delta: DMat4,
    pub hidden: bool,
    pub edit: Option<usize>,
}

impl Tree {
    pub(super) fn push(
        &mut self,
        name: String,
        parent: Option<usize>,
        world: Mat4,
        bodies: &[Body],
        collections: Vec<Vec<String>>,
    ) {
        let i = self.nodes.len();
        let name = if name.is_empty() {
            format!("Node {}", i + 1)
        } else {
            name
        };
        let prefix = parent.map_or("", |n| self.nodes[n].key.path.as_str());
        let slug = name
            .replace('%', "%25")
            .replace('/', "%2F")
            .replace('#', "%23");
        let base = format!("{prefix}/{slug}");
        let mut path = base.clone();
        let mut suffix = 1;
        while self.paths.contains_key(&path) {
            suffix += 1;
            path = format!("{base}#{suffix}");
        }
        let start = self.owners.len();
        let mut lo = Vec3::MAX;
        let mut hi = Vec3::MIN;
        let mut count = 0;
        for body in &bodies[start..] {
            self.owners.push(i);
            count += body.mesh.positions.len();
            for point in &body.mesh.positions {
                let v = Vec3::from_array(*point);
                lo = lo.min(v);
                hi = hi.max(v);
            }
        }
        if count == 0 {
            lo = Vec3::ZERO;
            hi = Vec3::ZERO;
        }
        let bounds = [lo.to_array(), hi.to_array()];
        let rounded = bounds.map(|v| v.map(|n| (f64::from(n) * 100_000.).round() as i64));
        let geometry = format!("{count}/{rounded:?}");
        self.paths.insert(path.clone(), i);
        self.names.entry(name.clone()).or_default().push(i);
        self.nodes.push(Node {
            key: ObjectKey {
                path,
                name,
                geometry,
            },
            parent,
            collections,
            world: world.as_dmat4(),
            parts: start..bodies.len(),
            bounds,
        });
    }

    pub(super) fn byte_size(&self) -> usize {
        self.nodes.capacity() * std::mem::size_of::<Node>()
            + self.owners.capacity() * std::mem::size_of::<usize>()
            + self
                .nodes
                .iter()
                .map(|n| {
                    n.key.path.len()
                        + n.key.name.len()
                        + n.key.geometry.len()
                        + n.collections
                            .iter()
                            .flatten()
                            .map(String::len)
                            .sum::<usize>()
                })
                .sum::<usize>()
            + self
                .paths
                .keys()
                .chain(self.names.keys())
                .map(String::len)
                .sum::<usize>()
            + self
                .package
                .iter()
                .map(|(n, slots)| n.len() + slots.iter().map(String::len).sum::<usize>())
                .sum::<usize>()
    }

    pub(crate) fn package_slots(&self, node: &Node) -> Option<&[String]> {
        (self.names.get(&node.key.name)?.len() == 1)
            .then(|| self.package.get(&node.key.name).map(Vec::as_slice))?
    }

    pub fn resolve(&self, key: &ObjectKey) -> Option<usize> {
        if let Some(i) = self.paths.get(&key.path) {
            return Some(*i);
        }
        let same = self.names.get(&key.name)?;
        let mut matched = same
            .iter()
            .copied()
            .filter(|&i| self.nodes[i].key.geometry == key.geometry);
        if let Some(one) = matched.next()
            && matched.next().is_none()
        {
            return Some(one);
        }
        (same.len() == 1).then(|| same[0])
    }

    /// Reconnecting must never let two edits silently compete for one node.
    /// Exact path matches win even when listed after a fallback.
    pub fn bindings(&self, edits: &[ObjectState]) -> Vec<Option<usize>> {
        let mut result = vec![None; self.nodes.len()];
        for (k, e) in edits.iter().enumerate() {
            if let Some(i) = self.resolve(&e.source)
                && (result[i].is_none() || self.nodes[i].key.path == e.source.path)
            {
                result[i] = Some(k);
            }
        }
        result
    }

    pub fn instances(&self, edits: &[ObjectState], animated: Option<&[Mat4]>) -> Vec<Instance> {
        let bindings = self.bindings(edits);
        let mut result = Vec::<Instance>::with_capacity(self.nodes.len());
        for (i, node) in self.nodes.iter().enumerate() {
            let frame = animated
                .and_then(|m| m.get(i))
                .map_or(node.world, |m| m.as_dmat4());
            let source = self.to_model * frame;
            let parent = node.parent.map(|p| result[p]);
            let inherited = parent.map_or(DMat4::IDENTITY, |p| p.delta);
            let base = inherited * source;
            let edit = bindings[i];
            let value = edit.map(|k| &edits[k]);
            let change = value.map_or(DMat4::IDENTITY, ObjectState::delta);
            let world = base * change;
            let delta = if change == DMat4::IDENTITY || source.determinant() == 0. {
                inherited
            } else {
                world * source.inverse()
            };
            let hidden = value.is_some_and(|e| e.hidden) || parent.is_some_and(|p| p.hidden);
            result.push(Instance {
                world,
                base,
                delta,
                hidden,
                edit,
            });
        }
        result
    }
}

impl Shown {
    pub(crate) fn includes(&self, part: usize) -> bool {
        self.subset
            .as_ref()
            .is_none_or(|parts| parts.binary_search(&part).is_ok())
    }

    pub(crate) fn groups(self, matrix: DMat4, edits: &[ObjectState]) -> Vec<(Self, DMat4)> {
        if edits.is_empty() || self.objects.nodes.is_empty() {
            return vec![(self, matrix)];
        }
        let mut groups = Vec::<(DMat4, Vec<usize>)>::new();
        let instances = self
            .objects
            .instances(edits, self.pose.as_ref().map(|p| p.world.as_slice()));
        let slots = std::sync::Arc::new(self.model.slots(edits, &instances));
        let mut index = FxHashMap::default();
        for (node, instance) in self.objects.nodes.iter().zip(instances) {
            if instance.hidden || node.parts.is_empty() {
                continue;
            }
            let i = *index
                .entry(instance.delta.to_cols_array().map(f64::to_bits))
                .or_insert_with(|| {
                    groups.push((instance.delta, Vec::new()));
                    groups.len() - 1
                });
            groups[i].1.extend(node.parts.clone());
        }
        groups
            .into_iter()
            .map(|(delta, parts)| {
                let mut shown = self.clone();
                shown.subset = Some(parts.into());
                shown.slots = slots.clone();
                (shown, matrix * delta)
            })
            .collect()
    }
}

impl super::Model {
    pub fn slot_key(&self, part: usize) -> bae_model::asset::MaterialKey {
        let name = self.materials[self.parts[part].material].name.clone();
        let node = &self.objects.nodes[self.objects.owners[part]];
        let ordinal = (node.parts.start..part)
            .filter(|&p| self.materials[self.parts[p].material].name == name)
            .count() as u32;
        bae_model::asset::MaterialKey { name, ordinal }
    }

    /// Resolve material opinions without copying any geometry or texture data.
    pub fn slots(
        &self,
        edits: &[ObjectState],
        instances: &[Instance],
    ) -> FxHashMap<usize, bae_anim::model_objects::Slot> {
        let mut slots = FxHashMap::default();
        let shared = edits.iter().find(|e| e.source.path.is_empty());
        for (i, node) in self.objects.nodes.iter().enumerate() {
            let local = instances[i].edit.map(|e| &edits[e].materials);
            if shared.is_none() && local.is_none_or(|v| v.is_empty()) {
                continue;
            }
            for p in node.parts.clone() {
                let key = self.slot_key(p);
                let fallback =
                    shared.and_then(|s| s.materials.iter().find(|v| v.key.name == key.name));
                let own = local.and_then(|s| s.iter().find(|v| v.key == key));
                if fallback.is_none() && own.is_none() {
                    continue;
                }
                let mut slot = own.cloned().unwrap_or_default();
                slot.key = key;
                if let Some(s) = fallback {
                    slot.base = slot.base.or(s.base);
                    slot.roughness = slot.roughness.or(s.roughness);
                    slot.metallic = slot.metallic.or(s.metallic);
                    slot.opacity = slot.opacity.or(s.opacity);
                }
                slots.insert(p, slot);
            }
        }
        slots
    }
}
impl super::Material {
    pub fn overridden(&self, s: &bae_anim::model_objects::Slot) -> Self {
        let mut m = self.clone();
        if let Some(rgb) = s.base {
            m.base_color[..3].copy_from_slice(&rgb);
        }
        if let Some(v) = s.roughness {
            m.roughness = v
        }
        if let Some(v) = s.metallic {
            m.metallic = v
        }
        if let Some(v) = s.opacity {
            m.base_color[3] = v;
            if v < 1. {
                m.alpha_mode = super::AlphaMode::Blend
            }
        }
        m
    }
}
