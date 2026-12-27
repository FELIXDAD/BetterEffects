//! Illustrator and PDF files as footage (feature `render`): the first
//! artboard's artwork, or one layer's of it, drawn by bae-vector's renderer for
//! [`bae_render::VECTOR_FOOTAGE_PROVIDER`] content, sharp at any scale (AE
//! rasterizes vector footage; BAE keeps it vector).

use std::path::PathBuf;
use std::sync::Arc;

use bae_model::Time;
use bae_model::art_layer::ArtLayer;
use bae_render::{
    CustomContent, EncodeContext, GpuImage, IRect, LayerSource, RenderError, SourceProvider,
    SourceRequest, VectorFootageRef,
};
use bae_vector::VectorScene;
use bae_vector::render::{ShapeSource, SourceCache};
use parking_lot::Mutex;
use rustc_hash::FxHashMap;

use crate::Layers;

/// A parsed file: its size and modification time when read, and its drawing.
type Parsed = (u64, Option<u64>, Arc<VectorScene>);

/// The same for a page's layers. Who asks while it is read waits: a file is read once,
/// however many of its layers are shown.
type ParsedLayers = Arc<Mutex<Option<(Stamp, Arc<Layers>)>>>;

/// A file's size and modification time in milliseconds.
type Stamp = Option<(u64, Option<u64>)>;

/// Draws vector footage items (`kind` `vector`).
#[derive(Default)]
pub struct VectorFootageProvider {
    /// Parsed files by path and size / modification time.
    scenes: Mutex<FxHashMap<PathBuf, Parsed>>,
    /// The layers of files, by path and page.
    layers: Mutex<FxHashMap<(PathBuf, u32), ParsedLayers>>,
    cache: Mutex<SourceCache<ArtboardSource>>,
}

/// The artwork cropped to the artboard, like AE's footage of an Illustrator
/// file (its crop area); vectors, so sharp at any scale.
struct ArtboardSource {
    shapes: ShapeSource,
    size: [u32; 2],
    part: Option<Part>,
}

/// Of a layer of its own size: only what is there of the artboard.
struct Part {
    /// Its upper left corner on the artboard.
    corner: [f64; 2],
    /// The artwork from there on.
    drawn: Arc<dyn LayerSource>,
}

impl LayerSource for ArtboardSource {
    fn size(&self) -> [u32; 2] {
        self.size
    }

    fn bounds(&self) -> IRect {
        match &self.part {
            Some(part) => part.drawn.bounds(),
            None => IRect::from_size(self.size[0], self.size[1]).intersect(&self.shapes.bounds()),
        }
    }

    fn content_hash(&self, time: Time) -> u64 {
        match &self.part {
            Some(part) => part.drawn.content_hash(time),
            None => self.shapes.content_hash(time),
        }
    }

    /// With Continuously Rasterize on: the artboard's artwork drawn at the
    /// layer's composition transform (AE), cropped to the artboard.
    fn placed(&self, matrix: [f64; 6], bounds: IRect) -> Option<Arc<dyn LayerSource>> {
        let corner = self.part.as_ref().map_or([0.0; 2], |part| part.corner);
        Some(from_corner(&self.shapes, corner, self.size, matrix, bounds))
    }

    fn render(
        &self,
        ctx: &mut EncodeContext<'_>,
        request: &SourceRequest,
    ) -> Result<GpuImage, RenderError> {
        match &self.part {
            Some(part) => part.drawn.render(ctx, request),
            None => self.shapes.render(ctx, request),
        }
    }
}

/// `shapes` from `corner` on, as large as `size`, where `matrix` puts that.
fn from_corner(
    shapes: &ShapeSource,
    [x, y]: [f64; 2],
    size: [u32; 2],
    matrix: [f64; 6],
    bounds: IRect,
) -> Arc<dyn LayerSource> {
    use bae_vector::kurbo::{Affine, Rect};
    let [w, h] = size.map(f64::from);
    let matrix = Affine::new(matrix) * Affine::translate((-x, -y));
    let shown = Rect::new(x, y, x + w, y + h);
    shapes.placed_within(matrix.as_coeffs(), bounds, Some(shown))
}

fn stamp(file: &std::path::Path) -> Stamp {
    let meta = std::fs::metadata(file).ok()?;
    let modified = meta.modified().ok();
    let modified = modified.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    Some((meta.len(), modified.map(|d| d.as_millis() as u64)))
}

impl std::fmt::Debug for VectorFootageProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VectorFootageProvider")
            .finish_non_exhaustive()
    }
}

impl VectorFootageProvider {
    pub fn new() -> Self {
        Self::default()
    }

    /// The first artboard of `file` as a display list (empty when the file
    /// cannot be read).
    pub fn scene(&self, file: &std::path::Path) -> Arc<VectorScene> {
        let stamp = std::fs::metadata(file).ok().map(|m| {
            let modified = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64);
            (m.len(), modified)
        });
        let (size, modified) = stamp.unwrap_or((0, None));
        if let Some((s, m, scene)) = self.scenes.lock().get(file)
            && (*s, *m) == (size, modified)
        {
            return scene.clone();
        }
        let scene = Arc::new(match crate::draw_page(file) {
            Ok(page) => page.scene,
            Err(e) => {
                tracing::warn!("{}: {e}", file.display());
                VectorScene::default()
            }
        });
        self.scenes
            .lock()
            .insert(file.to_owned(), (size, modified, scene.clone()));
        scene
    }

    /// The layers of page `page` of `file`, each drawn alone (none when the file cannot be
    /// read).
    pub fn layers(&self, file: &std::path::Path, page: u32) -> Arc<Layers> {
        let key = (file.to_owned(), page);
        let known = self.layers.lock().entry(key).or_default().clone();
        let mut known = known.lock();
        let now = stamp(file);
        if let Some((read, layers)) = &*known
            && *read == now
        {
            return layers.clone();
        }
        let layers = Arc::new(crate::draw_layers(file, page).unwrap_or_else(|e| {
            tracing::warn!("{}: {e}", file.display());
            Layers::default()
        }));
        *known = Some((now, layers.clone()));
        layers
    }

    /// What `layer` shows of `file`, and where on the artboard its own corner is. Nothing when
    /// the file does not have it.
    fn layer(
        &self,
        file: &std::path::Path,
        layer: &ArtLayer,
    ) -> (Arc<VectorScene>, Option<[f64; 2]>) {
        let all = self.layers(file, layer.page);
        let found = layer.among(all.layers.iter().map(|l| l.name.as_str()));
        let scene = match found.and_then(|i| all.layers.get(i)) {
            Some(found) => found.scene.clone(),
            None => {
                tracing::warn!("{}: no layer {:?}", file.display(), layer.name);
                Arc::default()
            }
        };
        let [x, y] = all.corner;
        let corner = layer
            .area
            .map(|[left, _, _, top]| [left - x, all.size[1] - (top - y)]);
        (scene, corner)
    }
}

impl SourceProvider for VectorFootageProvider {
    fn id(&self) -> &str {
        bae_render::VECTOR_FOOTAGE_PROVIDER
    }

    fn source(&self, content: &CustomContent) -> Result<Arc<dyn LayerSource>, RenderError> {
        if let Some(hit) = self.cache.lock().get(content.hash) {
            return Ok(hit);
        }
        let footage = content
            .data
            .downcast_ref::<VectorFootageRef>()
            .ok_or_else(|| {
                RenderError::Other(format!(
                    "{}: `{}` content must be a VectorFootageRef",
                    content.prim, content.provider
                ))
            })?;
        let (scene, corner) = match (&footage.file, &footage.layer) {
            (Some(file), Some(layer)) => self.layer(file, layer),
            (Some(file), None) => (self.scene(file), None),
            (None, _) => (Arc::default(), None),
        };
        // (As it is in the file it is there anyway.)
        let (scene, bytes) = match footage.color.of_drawing() {
            Some(to) => {
                let scene = scene.in_colors(&|c| to.apply(c).map(|v| v.clamp(0.0, 1.0)));
                let bytes = scene.bytes();
                (Arc::new(scene), bytes)
            }
            None => (scene, 0),
        };
        let shapes = ShapeSource::new(scene);
        let size = content.size.unwrap_or_else(|| shapes.size());
        let part = corner.map(|corner| {
            let [x, y] = corner;
            let there = shapes.bounds();
            let there = IRect::new(
                (f64::from(there.x0) - x).floor() as i32,
                (f64::from(there.y0) - y).floor() as i32,
                (f64::from(there.x1) - x).ceil() as i32,
                (f64::from(there.y1) - y).ceil() as i32,
            );
            let bounds = IRect::from_size(size[0], size[1]).intersect(&there);
            let as_it_is = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
            let drawn = from_corner(&shapes, corner, size, as_it_is, bounds);
            Part { corner, drawn }
        });
        let source = Arc::new(ArtboardSource { shapes, size, part });
        self.cache
            .lock()
            .insert(content.hash, source.clone(), bytes);
        Ok(source)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Illustrator's own file: the artwork around the artboard, parsed once.
    #[test]
    fn an_illustrator_file_draws_its_first_artboard() {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data/illustrator/basic.ai");
        let provider = VectorFootageProvider::new();
        let scene = provider.scene(&file);
        let [w, h] = crate::read_document(&file).unwrap().artboards[0].size;
        let b = scene.bounds(false).expect("artwork");
        assert!(
            b.x0 < w && b.y0 < h && b.x1 > 0.0 && b.y1 > 0.0,
            "{b:?} in {w}×{h}"
        );
        assert!(Arc::ptr_eq(&scene, &provider.scene(&file)));
    }
}
