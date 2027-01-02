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
    pub position: [f64; 3],
    pub distance: f64,
}

/// Resolve project model records once, without touching the filesystem.
/// Loading and cache invalidation remain with the normal model loader.
#[derive(Debug)]
struct SceneModels(rustc_hash::FxHashMap<PrimPath, ModelFile>);

pub fn install() {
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
    let Some(front) = cast(inner, resolve, eye, delta) else {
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
    cast(
        comp,
        &|p| Some(ModelFile::of(&stage.prim(p)?, file(p)?)),
        origin,
        direction,
    )
}

fn cast(comp: &EvaluatedComp, file: &Resolve<'_>, origin: DVec3, direction: DVec3) -> Option<Hit> {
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
        if let Some(t) = intersect(&model, start, ray, best) {
            best = t;
            let position = layer
                .world_matrix
                .inverse()
                .transform_point3(origin + dir * t);
            hit = Some(Hit {
                layer: layer.path.clone(),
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
pub(super) struct Index(Vec<Node>);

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
    }

    fn build(model: &Model) -> Self {
        const STRIDE: usize = 3 * 48;
        let mut blocks = Vec::new();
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
        }
        let mut index = Self(Vec::with_capacity(blocks.len() * 2));
        if !blocks.is_empty() {
            index.split(&mut blocks);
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

fn intersect(model: &Model, origin: DVec3, dir: DVec3, limit: f64) -> Option<f64> {
    let nodes = &model.surface_index.get_or_init(|| Index::build(model)).0;
    let mut best = limit;
    let mut i = 0;
    while let Some(node) = nodes.get(i) {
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
            }
        }
    }
    (best < limit).then_some(best)
}
