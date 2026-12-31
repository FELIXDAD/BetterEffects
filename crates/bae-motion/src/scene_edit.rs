//! Layer > Scene Edit Detection… applies what the analysis found
//! (`layer.apply_scene_edits`, AE's undo name "Apply Detections"), one undo
//! step: at each detected cut a layer marker, or the layer split there,
//! each piece optionally pre-composed into "Scene Edit Detection / layer name".

use bae_model::ColdSort as _;
use bae_model::{Command, CommandError, PrimPath, PrimType, Time, Transaction};
use schemars::JsonSchema;
use serde::Deserialize;

use crate::comp::{MoveItems, MoveItemsParams, create_project_folder};
use crate::layer::{LayersOutput, SplitLayers, SplitLayersParams};
use crate::markers::{
    AddMarker, AddMarkerParams, DeleteMarkers, DeleteMarkersParams, MarkerFields, markers_of,
};
use crate::precompose::{Precompose, PrecomposeMode, PrecomposeParams};
use crate::query;
use crate::util::{ensure_unlocked, fail};

pub struct ApplySceneEdits;

#[derive(Deserialize, JsonSchema)]
pub struct ApplySceneEditsParams {
    /// The analysed footage layer.
    pub layer: PrimPath,
    /// Comp times (flicks) where a new shot starts.
    pub times: Vec<Time>,
    /// A layer marker at each cut (AE: Create Layer Markers).
    #[serde(default)]
    pub markers: bool,
    /// Split the layer at each cut (AE: Split Layer at Scene Edit).
    #[serde(default)]
    pub split: bool,
    /// With `split`: each piece pre-composed (AE: Create Precomps).
    #[serde(default)]
    pub precomps: bool,
    /// The project folder the pre-comps go into (default "Scene Edit Detection").
    #[serde(default)]
    pub folder_name: Option<String>,
}

impl Command for ApplySceneEdits {
    type Params = ApplySceneEditsParams;
    type Output = LayersOutput;
    const ID: &'static str = "layer.apply_scene_edits";
    const TITLE: &'static str = "Apply Detections";
    const DESCRIPTION: &'static str = "AE Layer > Scene Edit Detection: at each detected cut (comp times) a layer marker or a split of the layer; with `precomps` each piece is pre-composed into a 'Scene Edit Detection' folder. Returns the pieces (pre-comp layers with `precomps`), first shot first.";

    fn run(&self, tx: &mut Transaction<'_>, p: Self::Params) -> Result<LayersOutput, CommandError> {
        let layer = p.layer;
        if query::layer_kind(tx.stage(), &layer).is_none() {
            return Err(fail(format!("{layer} is not a layer")));
        }
        ensure_unlocked(tx.stage(), [&layer])?;
        let timing = query::layer_timing(tx.stage(), &layer);
        let (a, b) = (
            timing.in_point.min(timing.out_point),
            timing.in_point.max(timing.out_point),
        );
        let mut times: Vec<Time> = p.times.into_iter().filter(|t| a < *t && *t < b).collect();
        times.cold_sort();
        times.dedup();
        let mut pieces = vec![layer.clone()];
        if times.is_empty() {
            return Ok(LayersOutput { paths: pieces });
        }
        let layer_name = query::display_name_of(tx.stage(), &layer);
        if p.split {
            // SplitLayers duplicates markers, so remove them once before splitting.
            let markers: Vec<_> = markers_of(tx.stage(), &layer)
                .into_iter()
                .map(|(path, _)| path)
                .collect();
            if !markers.is_empty() {
                DeleteMarkers.run(tx, DeleteMarkersParams { markers })?;
            }
            for &t in &times {
                let last = pieces.last().cloned().expect("not empty");
                let out = SplitLayers.run(
                    tx,
                    SplitLayersParams {
                        layers: vec![last],
                        time: t,
                        above: true,
                    },
                )?;
                pieces.extend(out.paths.into_iter().take(1));
            }
        } else if p.markers {
            // Keep annotations and do not stack a second marker on a repeated detection.
            let existing = markers_of(tx.stage(), &layer);
            for (i, &t) in times.iter().enumerate() {
                let key = query::to_key_time(tx.stage(), &layer, t);
                if existing
                    .binary_search_by_key(&key, |(_, time)| *time)
                    .is_ok()
                {
                    continue;
                }
                let owner = layer.clone();
                AddMarker.run(
                    tx,
                    AddMarkerParams {
                        owner: Some(owner),
                        owners: Vec::new(),
                        time: None,
                        comp_time: Some(t),
                        fields: MarkerFields {
                            comment: Some((i + 1).to_string()),
                            segment: Some(false),
                            protected_region: Some(false),
                            duration: Some(Time::ZERO),
                            label: Some(5),
                            ..Default::default()
                        },
                    },
                )?;
            }
        }
        if p.split && p.precomps {
            let name = p
                .folder_name
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| "Scene Edit Detection".to_owned());
            let root = PrimPath::root();
            let parent = tx
                .stage()
                .children_of_type(&root, &PrimType::FOLDER)
                .into_iter()
                .find(|path| query::display_name_of(tx.stage(), path) == name);
            let parent = match parent {
                Some(folder) => folder,
                None => create_project_folder(tx, &root, name, None)?,
            };
            // Two layers can have the same display name but distinct shots.
            let folder = create_project_folder(tx, &parent, layer_name.clone(), None)?;
            let mut layers = Vec::new();
            let comp = crate::names::localized("Comp");
            let source = crate::markers::marker_source(tx.stage(), &layer)
                .map(|p| query::display_name_of(tx.stage(), &p));
            for (i, piece) in pieces.into_iter().enumerate() {
                if let Some(source) = &source {
                    crate::rename::rename(tx, &piece, source)?;
                }
                let out = Precompose.run(
                    tx,
                    PrecomposeParams {
                        layers: vec![piece],
                        name: Some(format!("{layer_name} {comp} {}", i + 1)),
                        mode: PrecomposeMode::Move,
                        adjust_duration: true,
                        time: None,
                    },
                )?;
                MoveItems.run(
                    tx,
                    MoveItemsParams {
                        items: vec![out.comp],
                        folder: Some(folder.clone()),
                    },
                )?;
                layers.push(out.layer);
            }
            pieces = layers;
        }
        if p.split {
            for (i, piece) in pieces.iter().enumerate() {
                crate::rename::rename(tx, piece, &format!("{layer_name} {}", i + 1))?;
            }
        }
        Ok(LayersOutput { paths: pieces })
    }
}
