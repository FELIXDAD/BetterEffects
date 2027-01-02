//! Surface queries use the same geometry, camera and layer matrices as the viewer.
//! No colour or depth buffer readback. A hit is local to the moving layer.
use super::{Model, ModelFile, State, get_file, shapes};
use bae_anim::{EvaluatedComp, EvaluatedLayer, LayerSource};
use bae_model::{PrimPath, Stage};
use glam::{DMat4, DVec3};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct Hit {
    pub layer: PrimPath,
    pub object: Option<bae_model::asset::ObjectKey>,
    pub position: [f64; 3],
    pub object_position: Option<[f64; 3]>,
    pub object_node: Option<PrimPath>,
    pub distance: f64,
}

/// Resolve project model records once, without touching the filesystem.
/// Loading and cache invalidation remain with the normal model loader.
#[derive(Debug)]
struct SceneModels(rustc_hash::FxHashMap<PrimPath, ModelFile>);

pub fn install() {
    bae_anim::model_objects::set_object_frame(|stage, layer| {
        let view = stage.prim(layer)?;
        let asset = stage.prim(view.value("source")?.as_prim_ref()?)?;
        let source = bae_model::asset::AssetFile::from_prim(&asset)?;
        let file = ModelFile::of(
            &asset,
            PathBuf::from(source.original.replace('/', std::path::MAIN_SEPARATOR_STR)),
        );
        let clip = view
            .value("model:clip")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_owned();
        let repeats = view.value("model:after_end").and_then(|v| v.as_str()) == Some("loop");
        Some(Arc::new(Frame {
            file,
            clip,
            repeats,
        }))
    });
    bae_anim::set_scene_depth(|stage| {
        let models = stage
            .prims_of(&bae_model::PrimType::ASSET)
            .iter()
            .filter_map(|path| {
                let item = stage.prim(path)?;
                if item.value("kind")?.as_str()? != "model" {
                    return None;
                }
                let source = bae_model::asset::AssetFile::from_prim(&item)?;
                let file =
                    PathBuf::from(source.original.replace('/', std::path::MAIN_SEPARATOR_STR));
                Some((path.clone(), ModelFile::of(&item, file)))
            })
            .collect();
        Arc::new(SceneModels(models))
    });
}

#[derive(Debug)]
struct Frame {
    file: ModelFile,
    clip: String,
    repeats: bool,
}
impl bae_anim::model_objects::ObjectFrame for Frame {
    fn matrix(
        &self,
        node: &PrimPath,
        edits: &[bae_anim::model_objects::ObjectState],
        time: bae_model::Time,
    ) -> Option<DMat4> {
        let State::Ready(model) = get_file(&self.file, !crate::is_interactive_thread()) else {
            return None;
        };
        let edit = edits.iter().find(|e| e.node.as_ref() == Some(node))?;
        let id = model.objects.resolve(&edit.source)?;
        let pose = model.motion.as_ref().and_then(|motion| {
            if self.clip.is_empty() {
                return None;
            }
            crate::Playing {
                clip: self.clip.clone(),
                seconds: time.as_seconds(),
                repeats: self.repeats,
            }
            .pose(motion)
        });
        let instances = model
            .objects
            .instances(edits, pose.as_ref().map(|p| p.world.as_slice()));
        Some(model.layer_matrix() * instances[id].world)
    }
}

impl bae_anim::SceneDepth for SceneModels {
    fn occlusion(&self, scene: &EvaluatedComp, layer: usize) -> f64 {
        let resolve = |p: &PrimPath| self.0.get(p).cloned();
        f64::from(sample(scene, &scene.layers[layer], &resolve))
    }
}

type Resolve<'a> = dyn Fn(&PrimPath) -> Option<ModelFile> + 'a;

fn geometry(layer: &EvaluatedLayer, file: &Resolve<'_>) -> Option<(Arc<Model>, DMat4)> {
    if let Some(mesh) = &layer.mesh {
        return Some((shapes::cached(mesh)?, layer.world_matrix));
    }
    let LayerSource::Asset { asset, info, .. } = &layer.source else {
        return None;
    };
    if info.kind != "model" {
        return None;
    }
    let file = file(asset)?;
    let State::Ready(model) = get_file(&file, false) else {
        return None;
    };
    let world = layer.world_matrix * model.layer_matrix();
    Some((model, world))
}

/// How much of a linked label to hide (0 visible, 1 hidden). Query the depth
/// of the default renderer's geometry on the exact mapped frame, even when
/// the scene itself is used only as a matte or drawn by another renderer.
pub fn occlusion(
    stage: &Stage,
    outer: &EvaluatedComp,
    label: &PrimPath,
    file: &dyn Fn(&PrimPath) -> Option<PathBuf>,
) -> Option<f32> {
    let v = stage.prim(label)?;
    let pin = v.value("scene:point")?.as_prim_ref()?;
    let scene = outer.layer(v.value("scene:layer")?.as_prim_ref()?)?;
    let LayerSource::Comp {
        nested: Some(inner),
        ..
    } = &scene.source
    else {
        return None;
    };
    let point = inner.layer(pin)?;
    if !scene.active || !point.active {
        return Some(1.0);
    }
    Some(sample(inner, point, &|p| {
        Some(ModelFile::of(&stage.prim(p)?, file(p)?))
    }))
}

fn sample(inner: &EvaluatedComp, point: &EvaluatedLayer, resolve: &Resolve<'_>) -> f32 {
    if !point.active {
        return 1.;
    }
    let camera =
        crate::anim::active_camera(inner, crate::LayerSwitchUse::CURRENT).unwrap_or_else(|| {
            crate::Camera::default_for(inner.width, inner.height, inner.pixel_aspect)
        });
    let eye = camera.position();
    let delta = point.world_matrix.w_axis.truncate() - eye;
    let depth = delta.dot(camera.direction());
    if depth <= 0. {
        return 1.0;
    }
    let Some(front) = cast(None, inner, resolve, eye, delta) else {
        return 0.0;
    };
    // Express depth bias in screen pixels. Leave a point on the skin fully
    // visible, then feather as it recedes behind another surface.
    let gap = (delta.length() - front.distance) * camera.zoom / depth;
    hidden(gap)
}

fn hidden(gap: f64) -> f32 {
    let t = ((gap - 0.5) / 12.).clamp(0., 1.);
    (t * t * (3. - 2. * t)) as f32
}

/// The nearest visible triangle along a camera ray. Keep the ray's parameter
/// in world units even for non-uniformly scaled and nested objects.
pub fn pick(
    stage: &Stage,
    comp: &EvaluatedComp,
    file: &dyn Fn(&PrimPath) -> Option<PathBuf>,
    origin: DVec3,
    direction: DVec3,
) -> Option<Hit> {
    let _pick = crate::view_timing::span(crate::view_timing::Phase::Pick);
    cast(
        Some(stage),
        comp,
        &|p| Some(ModelFile::of(&stage.prim(p)?, file(p)?)),
        origin,
        direction,
    )
}

fn cast(
    stage: Option<&Stage>,
    comp: &EvaluatedComp,
    file: &Resolve<'_>,
    origin: DVec3,
    direction: DVec3,
) -> Option<Hit> {
    let dir = direction.try_normalize()?;
    let mut best = f64::INFINITY;
    let mut hit = None;
    for layer in &comp.layers {
        if !layer.visible || !layer.switches.enabled {
            continue;
        }
        let Some((model, world)) = geometry(layer, file) else {
            continue;
        };
        let inv = world.inverse();
        if !inv.is_finite() {
            continue;
        }
        let start = inv.transform_point3(origin);
        let ray = inv.transform_vector3(dir);
        let animated = model.motion.as_ref().and_then(|motion| {
            let LayerSource::Asset { time, .. } = &layer.source else {
                return None;
            };
            let playing = crate::anim::playing(stage?, layer, *time)?;
            playing.pose(motion)
        });
        if let Some((t, part)) =
            intersect(&model, &layer.objects, animated.as_ref(), start, ray, best)
        {
            best = t;
            let position = layer
                .world_matrix
                .inverse()
                .transform_point3(origin + dir * t);
            let item = model.objects.owners.get(part).and_then(|&id| {
                let instances = model.objects.instances(
                    &layer.objects,
                    animated.as_ref().map(|p| p.world.as_slice()),
                );
                let instance = &instances[id];
                let inv = (model.layer_matrix() * instance.world).inverse();
                if !inv.is_finite() {
                    return None;
                }
                Some((
                    inv.transform_point3(position).to_array(),
                    instance.edit.and_then(|k| layer.objects[k].node.clone()),
                ))
            });
            hit = Some(Hit {
                object_position: item.as_ref().map(|v| v.0),
                object_node: item.and_then(|v| v.1),
                layer: layer.path.clone(),
                object: model
                    .objects
                    .owners
                    .get(part)
                    .map(|&i| model.objects.nodes[i].key.clone()),
                position: position.to_array(),
                distance: t,
            });
        }
    }
    hit
}

/// A small hierarchy over consecutive triangle ranges. Models already sort
/// triangles by material. Keep the vertex and index buffers in the loader.
#[derive(Debug)]
pub(super) struct Index(Vec<Node>, Vec<std::ops::Range<usize>>);

#[derive(Debug, Clone, Copy)]
struct Node {
    lo: glam::Vec3,
    hi: glam::Vec3,
    part: usize,
    start: usize,
    end: usize,
}

impl Index {
    pub(super) fn bytes(&self) -> usize {
        self.0.capacity() * std::mem::size_of::<Node>()
            + self.1.capacity() * std::mem::size_of::<std::ops::Range<usize>>()
    }

    pub(super) fn build(model: &Model) -> Self {
        const STRIDE: usize = 3 * 48;
        let mut blocks = Vec::new();
        let mut index = Self(Vec::new(), Vec::with_capacity(model.parts.len()));
        for (part, geometry) in model.parts.iter().enumerate() {
            for (i, chunk) in geometry.indices.chunks(STRIDE).enumerate() {
                let mut lo = glam::Vec3::splat(f32::INFINITY);
                let mut hi = -lo;
                for &index in chunk {
                    let p = glam::Vec3::from_array(geometry.positions[index as usize]);
                    lo = lo.min(p);
                    hi = hi.max(p);
                }
                blocks.push(Node {
                    lo,
                    hi,
                    part,
                    start: i * STRIDE,
                    end: i * STRIDE + chunk.len(),
                });
            }
            let start = index.0.len();
            if !blocks.is_empty() {
                index.split(&mut blocks);
            }
            index.1.push(start..index.0.len());
            blocks.clear();
        }
        index
    }

    fn split(&mut self, blocks: &mut [Node]) {
        if let [leaf] = blocks {
            self.0.push(*leaf);
            return;
        }
        let mut node = blocks[0];
        for b in &blocks[1..] {
            node.lo = node.lo.min(b.lo);
            node.hi = node.hi.max(b.hi);
        }
        // Interior nodes skip their entire subtree on a miss.
        let at = self.0.len();
        node.part = usize::MAX;
        self.0.push(node);
        let axis = (node.hi - node.lo).max_position();
        let mid = blocks.len() / 2;
        let centre = |b: &Node| b.lo[axis] + b.hi[axis];
        blocks.select_nth_unstable_by(mid, |a, b| centre(a).total_cmp(&centre(b)));
        let (left, right) = blocks.split_at_mut(mid);
        self.split(left);
        self.split(right);
        self.0[at].end = self.0.len();
    }
}

fn touches(node: &Node, origin: DVec3, dir: DVec3, limit: f64) -> bool {
    let (lo, hi) = (node.lo, node.hi);
    let mut near: f64 = 0.;
    let mut far = limit;
    for i in 0..3 {
        let (lo, hi) = (f64::from(lo[i]) - origin[i], f64::from(hi[i]) - origin[i]);
        if dir[i] == 0. {
            if lo > 0. || hi < 0. {
                return false;
            }
        } else {
            let (a, b) = (lo / dir[i], hi / dir[i]);
            near = near.max(a.min(b));
            far = far.min(a.max(b));
        }
    }
    near <= far
}

fn intersect(
    model: &Model,
    edits: &[bae_anim::model_objects::ObjectState],
    animated: Option<&super::motion::Pose>,
    origin: DVec3,
    dir: DVec3,
    limit: f64,
) -> Option<(f64, usize)> {
    let index = model.surface_index.get_or_init(|| Index::build(model));
    let nodes = &index.0;
    let mut best = limit;
    let mut found = None;
    let instances = model
        .objects
        .instances(edits, animated.map(|p| p.world.as_slice()));
    for (part, range) in index.1.iter().enumerate() {
        let (origin, dir) = if let Some(&owner) = model.objects.owners.get(part) {
            let item = &instances[owner];
            if item.hidden {
                continue;
            }
            let delta = if animated.is_some() {
                item.world * (model.objects.to_model * model.objects.nodes[owner].world).inverse()
            } else {
                item.delta
            };
            if delta == DMat4::IDENTITY {
                (origin, dir)
            } else {
                let inv = delta.inverse();
                if !inv.is_finite() {
                    continue;
                }
                (inv.transform_point3(origin), inv.transform_vector3(dir))
            }
        } else {
            (origin, dir)
        };
        let mut i = range.start;
        while i < range.end {
            let node = &nodes[i];
            i += 1;
            if !touches(node, origin, dir, best) {
                if node.part == usize::MAX {
                    i = node.end;
                }
                continue;
            }
            if node.part == usize::MAX {
                continue;
            }
            let part = &model.parts[node.part];
            let vertex = |i: u32| DVec3::from_array(part.positions[i as usize].map(f64::from));
            for tri in part.indices[node.start..node.end].as_chunks::<3>().0 {
                let a = vertex(tri[0]);
                let (e, f) = (vertex(tri[1]) - a, vertex(tri[2]) - a);
                let p = dir.cross(f);
                let det = e.dot(p);
                if det == 0. {
                    continue;
                }
                let delta = origin - a;
                let u = delta.dot(p) / det;
                if !(0.0..=1.0).contains(&u) {
                    continue;
                }
                let q = delta.cross(e);
                let v = dir.dot(q) / det;
                if v < 0. || u + v > 1. {
                    continue;
                }
                let t = f.dot(q) / det;
                if t > 0. && t < best {
                    best = t;
                    found = Some((t, node.part));
                }
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use bae_anim::model_objects::ObjectState;
    use serde_json::json;
    #[test]
    fn model_object_picking_follows_parent_and_excludes_hidden_siblings() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("parts.gltf");
        let points = [0f32, 0., 0., 1., 0., 0., 0., 1., 0.];
        std::fs::write(dir.path().join("tri.bin"), bytemuck::cast_slice(&points)).unwrap();
        std::fs::write(&file,json!({
            "asset":{"version":"2.0"},"scenes":[{"nodes":[0,2]}],"scene":0,
            "nodes":[{"name":"Rig","children":[1]},{"name":"Wheel","mesh":0},{"name":"Wheel","translation":[2,0,0],"mesh":0}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}],
            "buffers":[{"uri":"tri.bin","byteLength":36}],
            "bufferViews":[{"buffer":0,"byteLength":36}],
            "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"}]
        }).to_string()).unwrap();
        let model = Arc::new(crate::model::load(&file).unwrap());
        let tree = &model.objects;
        assert_eq!(tree.owners, [1, 2]);
        let mut key = tree.nodes[1].key.clone();
        assert_eq!(tree.resolve(&key), Some(1));
        key.path = "/Changed/Wheel".into();
        assert_eq!(tree.resolve(&key), None);
        key.name = "Rig".into();
        assert_eq!(tree.resolve(&key), Some(0));
        let ray = |x, edits: &[ObjectState]| {
            let from = tree.to_model.transform_point3(DVec3::new(x, 0.2, 1.));
            intersect(&model, edits, None, from, DVec3::Z, 100.).map(|(_, i)| i)
        };
        assert_eq!(ray(0.2, &[]), Some(0));
        let mut movement = ObjectState::new(tree.nodes[0].key.clone());
        movement.position = [1., 0., 0.];
        let mut edits = vec![movement];
        assert_eq!(ray(0.2, &edits), None);
        assert_eq!(ray(1.2, &edits), Some(0));
        assert_eq!(ray(2.2, &edits), Some(1));
        let groups = crate::model::Shown::from(model.clone()).groups(DMat4::IDENTITY, &edits);
        assert_eq!(groups.len(), 2);
        assert!(groups[0].0.includes(0) && !groups[0].0.includes(1));
        assert!(Arc::ptr_eq(&groups[0].0.model, &groups[1].0.model));
        edits[0].hidden = true;
        assert_eq!(ray(1.2, &edits), None);
        assert_eq!(ray(2.2, &edits), Some(1));
    }
}
