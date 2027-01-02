//! An external 3D group is one compositing input, with explicit graph
//! dependencies for unplaced textures and separately rendered layers.

use super::*;
use crate::source::{EncodeContext, GpuImage};
use std::sync::OnceLock;

/// Only borrowed while constructing the draw operation.
pub struct Group<'a> {
    /// One viewport draw for all bins, never used for final output.
    pub interactive: bool,
    /// Evaluated scene and the project that provided it.
    pub comp: &'a RenderComp,
    /// Available for real projects, optional for isolated renders.
    pub frames: Option<&'a dyn CompFrames>,
    /// Original segments prior to any replacement.
    pub segments: &'a [Segment],
    /// Slice offset and requested segment.
    pub first: usize,
    /// Requested segment.
    pub current: usize,
    /// Layer index and whether it is already composited, in input order.
    pub sources: Vec<(usize, bool)>,
    /// Content keys from the same nodes in the same order.
    pub keys: Vec<u64>,
    /// Channel depth requested by the project.
    pub bits: u8,
    /// Output region in reduced-resolution pixels.
    pub region: IRect,
    /// Full-size pixels per output texel.
    pub scale: f64,
    /// Final render or viewer request.
    pub purpose: crate::request::RenderPurpose,
}

/// A plug-in command prepared by the host, executed after its dependencies.
pub trait Work: Send + Sync {
    /// Failure aborts this draw. In particular a final render cannot
    /// substitute the internal renderer's result.
    fn render(
        &self,
        ctx: &mut EncodeContext<'_>,
        inputs: &[&GpuImage],
        rect: IRect,
        scale: f64,
    ) -> Result<GpuImage, RenderError>;
}

/// Builds one draw operation.
pub type Prepare = fn(Group<'_>) -> Result<Box<dyn Work>, RenderError>;
/// Validate the selection and return a viewport key only for on-screen draws.
pub type ViewKey = fn(&str, bool) -> Result<Option<u64>, RenderError>;
static PREPARE: OnceLock<(Prepare, ViewKey)> = OnceLock::new();

/// Called when the plug-in scan finds an external renderer.
pub fn install(prepare: Prepare, view: ViewKey) {
    let _ = PREPARE.set((prepare, view));
}

/// A group with its input nodes.
pub struct Draw {
    pub(crate) inputs: Vec<NodeId>,
    pub(crate) work: Box<dyn Work>,
}

impl std::fmt::Debug for Draw {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("External").field(&self.inputs).finish()
    }
}

impl Builder<'_, '_> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn external_groups(
        &mut self,
        comp: &RenderComp,
        selected: &bae_anim::ExternalRenderer,
        first: usize,
        segments: &mut [Segment],
        region: IRect,
        scale: f64,
        depth: usize,
        hidden: &[bool],
    ) -> Result<Option<NodeId>, RenderError> {
        let &(prepare, view_key) = PREPARE
            .get()
            .ok_or_else(|| RenderError::MissingProvider(selected.name.clone()))?;
        let view = view_key(
            &selected.name,
            first == 0 && depth == 0 && self.purpose == crate::RenderPurpose::Preview,
        )?;
        let mut original = segments.to_vec();
        let mut all;
        let targets = if view.is_some() {
            if original.is_empty() {
                original.push(Segment::Group(Vec::new()));
            }
            // Ask the renderer once. Retain the original bins for Canvas
            // while scheduling textures for every drawing layer.
            let mut indices = Vec::new();
            for bin in &original {
                match bin {
                    Segment::Layer(i) | Segment::Prepared(i, _) => indices.push(*i),
                    Segment::Group(group) => indices.extend_from_slice(group),
                }
            }
            all = [Segment::Group(indices)];
            &mut all[..]
        } else {
            segments
        };
        let fingerprint = comp.content_hash();
        for (current, segment) in targets.iter_mut().enumerate() {
            let Segment::Group(indices) = segment else {
                continue;
            };
            if view.is_none() && (indices.is_empty() || indices.iter().any(|&i| hidden[first + i]))
            {
                continue;
            }
            self.time_dependent = true;
            let mut sources = Vec::new();
            let mut inputs = Vec::new();
            for index in indices.iter().map(|i| first + i) {
                let layer = &comp.layers[index];
                let stage = LayerStage::EffectsAndMasks;
                if let Some(texture) = self.layer_image(comp, layer, stage, scale, depth)? {
                    inputs.push(texture);
                    sources.push((index, false));
                }
                // Place only this layer through the normal projection, mask,
                // matte and effect paths. Never re-enter external_groups here.
                let mut ops = Vec::new();
                if layer.adjustment {
                    ops = self.adjustment(comp, index, region, scale, depth, ops, false, None)?;
                } else if layer.matrix_3d.is_none() || layer.layer_styles.is_some() {
                    self.plan_flat(comp, index, region, scale, depth, &mut ops)?;
                } else {
                    self.expose_group(comp, &[index], region, scale, depth, &mut ops)?;
                }
                let key = hash_of(&(
                    "placed for renderer",
                    fingerprint,
                    index,
                    region,
                    scale.to_bits(),
                ));
                inputs.push(self.push(Node {
                    kind: NodeKind::Composite(CompositeNode {
                        prim: comp.path.clone(),
                        time: comp.time,
                        ops,
                        clamp: self.clamp,
                    }),
                    rect: region,
                    pixel_scale: scale,
                    key,
                    cacheable: false,
                }));
                sources.push((index, true));
            }
            let work = prepare(Group {
                interactive: view.is_some(),
                comp,
                frames: self.frames.as_deref(),
                segments: &original,
                first,
                current,
                sources,
                keys: inputs.iter().map(|id| self.nodes[id.index()].key).collect(),
                bits: if self.float_output {
                    32
                } else if self.sixteen_bpc {
                    16
                } else {
                    8
                },
                region,
                scale,
                purpose: self.purpose,
            })?;
            let key = hash_of(&(
                "external group",
                view,
                self.purpose,
                fingerprint,
                first,
                current,
                region,
                scale.to_bits(),
            ));
            let id = self.push(Node {
                kind: NodeKind::External(Box::new(Draw { work, inputs })),
                rect: region,
                pixel_scale: scale,
                key,
                cacheable: false,
            });
            if view.is_some() {
                return Ok(Some(id));
            }
            *segment = Segment::Prepared(first + indices[0], id);
        }
        Ok(None)
    }
}
