//! Import an Illustrator or PDF file as footage, whole or one layer of it, or as a composition
//! of its layers, as [`crate::photoshop`] does with a Photoshop file.
use std::path::Path;

use bae_model::art_layer::ArtLayer;
use bae_model::psd::ImportKind;
use bae_model::{Command, CommandError, LayerKind, PrimPath, Time, Transaction, Value};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::comp::{CreateComp, CreateFolder, CreateFolderParams};
use crate::import::{
    ImportFile, ImportItems, ImportParams, ReplaceFile, ReplaceFileParams, add_imported_layer,
    folder_path,
};
use crate::layer::{CreateLayer, CreateLayerParams, DeleteItems, DeleteItemsParams};
use crate::query;
use crate::util::{ensure_folder, fail, set};

/// What there is in an Illustrator or PDF file.
#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
pub struct ArtDocument {
    /// Of its first page, in points.
    pub size: [f64; 2],
    /// The page's lower left corner in the file.
    #[serde(default)]
    pub corner: [f64; 2],
    /// From the lowest up.
    pub layers: Vec<ArtDocumentLayer>,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
pub struct ArtDocumentLayer {
    pub name: String,
    pub visible: bool,
    /// Left, bottom, right and top of what is in it, as [`ArtLayer::area`]; none: it is empty.
    pub area: Option<[f64; 4]>,
}

impl ArtDocument {
    fn layer(&self, index: usize, own_size: bool) -> ArtLayer {
        let layer = &self.layers[index];
        // An empty layer is a pixel in the corner (AE 26.2.1).
        let [x, y] = self.corner;
        let least = 1.0 / 65536.0;
        ArtLayer {
            index: index as u32,
            name: layer.name.clone(),
            of: Some(self.layers.len() as u32),
            area: own_size.then(|| layer.area.unwrap_or([x, y, x + least, y + least])),
            page: 0,
        }
    }
}

/// A side in points as whole pixels, as After Effects has it: up, but for what a file's
/// numbers are off.
fn pixels(points: f64) -> i64 {
    ((points * 65536.0).round() / 65536.0)
        .ceil()
        .clamp(1.0, 30_000.0) as i64
}

#[derive(Deserialize, JsonSchema)]
pub struct ImportArtParams {
    pub file: String,
    pub document: ArtDocument,
    pub kind: ImportKind,
    /// Footage: which of the document's layers; none: the whole file, its layers merged.
    #[serde(default)]
    pub layer: Option<usize>,
    /// Footage of one layer: as large as what is in it, not as the page.
    #[serde(default)]
    pub own_size: bool,
    #[serde(default)]
    pub parent: Option<PrimPath>,
    /// Composition or Timeline drop destination.
    #[serde(default)]
    pub comp: Option<PrimPath>,
    #[serde(default)]
    pub folder: Option<String>,
    /// The footage item that becomes this footage, or gives way to this composition.
    #[serde(default)]
    pub replace: Option<PrimPath>,
    #[serde(default)]
    pub keep_interpretation: bool,
    pub fps: f64,
    #[serde(default)]
    pub duration: Option<Time>,
    #[serde(default)]
    pub label: Option<i64>,
    #[serde(default)]
    pub folder_label: Option<i64>,
}

pub struct ImportArt;

impl Command for ImportArt {
    type Params = ImportArtParams;
    type Output = PrimPath;
    const ID: &'static str = "item.import_art";
    const TITLE: &'static str = "Import Illustrator File";
    const DESCRIPTION: &'static str = "Import an Illustrator (.ai) or PDF file with layers as footage (whole or one layer) or as a composition with a layer for each of the file's: `kind` composition gives every layer the page's size, retain_size its own; a file without layers is one layer. The file-reading worker supplies `document`. One undo step.";
    const FILESYSTEM: bool = true;

    fn run(&self, tx: &mut Transaction<'_>, p: Self::Params) -> Result<PrimPath, CommandError> {
        let mut parent = match &p.parent {
            Some(parent) => {
                tx.stage().require_prim(parent)?;
                parent.clone()
            }
            None => {
                let assets = PrimPath::new(query::ASSETS_FOLDER).expect("valid assets path");
                ensure_folder(tx, &assets)?;
                assets
            }
        };
        if let Some(folder) = &p.folder {
            parent = folder_path(tx, &parent, folder, p.folder_label)?;
        }
        let (item, kind) = if p.kind == ImportKind::Footage {
            let layer = match p.layer {
                Some(i) if i >= p.document.layers.len() => {
                    return Err(fail("the file has no such layer"));
                }
                layer => layer.map(|i| p.document.layer(i, p.own_size)),
            };
            let item = footage(tx, &p, &parent, layer.as_ref())?;
            (item, LayerKind::Footage)
        } else {
            let comp = composition(tx, &p, parent)?;
            if let Some(replaced) = &p.replace {
                crate::replace_source::replace_usages(tx, replaced, &comp)?;
                let paths = vec![replaced.clone()];
                DeleteItems.run(tx, DeleteItemsParams { paths })?;
            }
            (comp, LayerKind::PreComp)
        };
        if p.folder.is_none()
            && p.replace.is_none()
            && let Some(target) = &p.comp
        {
            add_imported_layer(tx, target, kind, &item, None)?;
        }
        Ok(item)
    }
}

/// A footage item of the file or of one `layer` of it, new or `p.replace`.
fn footage(
    tx: &mut Transaction<'_>,
    p: &ImportArtParams,
    parent: &PrimPath,
    layer: Option<&ArtLayer>,
) -> Result<PrimPath, CommandError> {
    let [w, h] = match layer.and_then(|l| l.area) {
        Some([left, bottom, right, top]) => [right - left, top - bottom],
        None => p.document.size,
    };
    let mut attrs = std::collections::BTreeMap::from([
        ("kind".to_owned(), Value::Enum("vector".into())),
        ("width".to_owned(), Value::Int(pixels(w))),
        ("height".to_owned(), Value::Int(pixels(h))),
        ("has_video".to_owned(), Value::Bool(true)),
        ("has_audio".to_owned(), Value::Bool(false)),
    ]);
    attrs.extend(p.label.map(|label| ("label".to_owned(), Value::Int(label))));
    attrs.extend(p.duration.map(|d| ("duration".to_owned(), Value::Time(d))));
    let of_layer = layer.map(ArtLayer::attributes).unwrap_or_default();
    attrs.extend(of_layer.into_iter().map(|(k, v)| (k.to_owned(), v)));
    // "layer/file.ai", as AE names it.
    let file = Path::new(&p.file).file_name();
    let file = file.map_or_else(|| p.file.clone(), |n| n.to_string_lossy().into_owned());
    let name = match layer {
        Some(layer) if !layer.name.is_empty() => format!("{}/{file}", layer.name),
        _ => file,
    };
    let file = ImportFile {
        path: p.file.clone(),
        name: Some(name),
        attrs,
        folder: None,
        markers: Vec::new(),
    };
    if let Some(item) = p.replace.as_ref().filter(|_| p.kind == ImportKind::Footage) {
        let params = ReplaceFileParams {
            item: item.clone(),
            file,
            keep_name: false,
            keep_interpretation: p.keep_interpretation,
        };
        ReplaceFile.run(tx, params)?;
        return Ok(item.clone());
    }
    let params = ImportParams {
        precompose: false,
        folder_label: p.folder_label,
        parent: Some(parent.clone()),
        comp: None,
        create_comp: false,
        footage_markers: None,
        files: vec![file],
    };
    Ok(ImportItems.run(tx, params)?.items.remove(0))
}

/// The composition of the file's layers and, beside it, the folder with their footage.
fn composition(
    tx: &mut Transaction<'_>,
    p: &ImportArtParams,
    parent: PrimPath,
) -> Result<PrimPath, CommandError> {
    let stem = Path::new(&p.file).file_stem().and_then(|s| s.to_str());
    let stem = stem.unwrap_or("Illustrator");
    // The file again: "art 2" (AE).
    let items = crate::cleanup::items(tx.stage()).into_iter();
    let taken: Vec<_> = items
        .map(|i| query::display_name_of(tx.stage(), &i))
        .collect();
    let numbered = (2..).map(|n| format!("{stem} {n}"));
    let name = std::iter::once(stem.to_owned())
        .chain(numbered)
        .find(|name| !taken.contains(name))
        .expect("a free name");
    let [w, h] = p.document.size;
    let params = serde_json::from_value(serde_json::json!({
        "name": name, "width": pixels(w), "height": pixels(h), "parent": parent, "fps": p.fps,
        "duration": p.duration,
    }))
    .map_err(|e| fail(e.to_string()))?;
    let comp = CreateComp.run(tx, params)?.path;
    let folder = CreateFolderParams {
        name: Some(format!("{name} {}", crate::names::localized("Layers"))),
        parent: Some(parent),
        label: p.folder_label,
    };
    let folder = CreateFolder.run(tx, folder)?.path;
    if p.document.layers.is_empty() {
        // The whole file is its only layer (AE 26.2.1).
        let source = footage(tx, p, &folder, None)?;
        add_imported_layer(tx, &comp, LayerKind::Footage, &source, None)?;
        return Ok(comp);
    }
    let own_size = p.kind == ImportKind::RetainSize;
    for (i, of_file) in p.document.layers.iter().enumerate() {
        let art = p.document.layer(i, own_size);
        let source = footage(tx, p, &folder, Some(&art))?;
        let mut params =
            CreateLayerParams::with_source(&comp, LayerKind::Footage, &source, Time::ZERO);
        params.name = Some(of_file.name.clone()).filter(|n| !n.is_empty());
        params.position = art.area.map(|[left, bottom, right, top]| {
            let [x, y] = p.document.corner;
            [(left + right) / 2.0 - x, h - ((bottom + top) / 2.0 - y)]
        });
        let layer = CreateLayer.run(tx, params)?.path;
        // The middle of what is in it, not of the pixels it takes (AE 26.2.1).
        if let Some([left, bottom, right, top]) = art.area {
            let middle = [(right - left) / 2.0, (top - bottom) / 2.0, 0.0];
            set(tx, &layer, "transform:anchor_point", Value::Vec3(middle))?;
        }
        set(tx, &layer, "enabled", Value::Bool(of_file.visible))?;
    }
    Ok(comp)
}
