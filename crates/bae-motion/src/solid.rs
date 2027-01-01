//! Solid commands: `solid.set_settings` (AE Layer > Solid Settings,
//! Cmd/Ctrl+Shift+Y, and Solid Settings of a solid item in the Project panel).
//!
//! New solids come from `layer.create` (`kind: "solid"`), which creates the solid
//! item in the Solids folder and a layer that uses it.

use bae_model::{CommandError, PrimPath, PrimType, Transaction, Value};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::query::{self, SOLIDS_FOLDER};
use crate::util::{child, create, ensure_folder, fail, set};

const DESTINATION: &str = "ae:solidsFolder";
const ORIGINAL_NAME: &str = "ae:solidsFolderName";

/// Explicit choice only. A project's default folder is made lazily.
pub fn chosen_folder(stage: &bae_model::Stage) -> Option<PrimPath> {
    let project = stage.prim(&PrimPath::new(crate::project_settings::PROJECT).ok()?)?;
    let path = project.value(DESTINATION)?.as_prim_ref()?;
    stage
        .prim(path)?
        .is_a(&PrimType::FOLDER)
        .then(|| path.clone())
}

/// The current destination without creating anything to display the dialog.
pub fn folder(stage: &bae_model::Stage) -> PrimPath {
    chosen_folder(stage).unwrap_or_else(|| PrimPath::new(SOLIDS_FOLDER).expect("valid"))
}

/// Deleting a designated folder keeps the name it had when designated.
/// Rebuild at the root on first use, leaving other solids where they were.
pub(crate) fn destination(tx: &mut Transaction<'_>) -> Result<PrimPath, CommandError> {
    if let Some(folder) = chosen_folder(tx.stage()) {
        return Ok(folder);
    }
    let project = PrimPath::new(crate::project_settings::PROJECT).expect("valid");
    let name = tx
        .stage()
        .prim(&project)
        .and_then(|v| query::static_value(&v, ORIGINAL_NAME));
    if let Some(Value::String(name)) = name {
        let path = crate::comp::create_project_folder(tx, &PrimPath::root(), name, None)?;
        set(tx, &project, DESTINATION, Value::PrimRef(path.clone()))?;
        return Ok(path);
    }
    Ok(PrimPath::new(SOLIDS_FOLDER).expect("valid"))
}

pub(crate) struct SetFolder;

#[derive(Deserialize, JsonSchema)]
pub(crate) struct FolderParams {
    /// Omit for the project's default.
    folder: Option<PrimPath>,
}

impl bae_model::Command for SetFolder {
    type Params = FolderParams;
    type Output = ();
    const ID: &'static str = "project.solids_folder";
    const TITLE: &'static str = "Solids Folder";
    const DESCRIPTION: &'static str = "Choose a project folder for new solids, adjustment layers and nulls. Omit folder to restore the default.";

    fn run(&self, tx: &mut Transaction<'_>, p: FolderParams) -> Result<(), CommandError> {
        let project = PrimPath::new(crate::project_settings::PROJECT).expect("valid");
        if let Some(folder) = p.folder {
            if !tx
                .stage()
                .prim(&folder)
                .is_some_and(|v| v.is_a(&PrimType::FOLDER))
                || matches!(folder.as_str(), query::COMPS_FOLDER | query::ASSETS_FOLDER)
            {
                return Err(fail("choose a project folder"));
            }
            let name = query::display_name_of(tx.stage(), &folder);
            if !tx.stage().has_prim(&project) {
                create(tx, &project, PrimType::PROJECT, None)?;
            }
            set(tx, &project, DESTINATION, Value::PrimRef(folder))?;
            set(tx, &project, ORIGINAL_NAME, Value::String(name))?;
        } else if tx.stage().has_prim(&project) {
            tx.clear_attr(&project, DESTINATION)?;
            tx.clear_attr(&project, ORIGINAL_NAME)?;
        }
        Ok(())
    }
}

/// A solid item's settings.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub struct SolidInfo {
    /// The solid item (an `Asset` of kind `solid`).
    pub path: PrimPath,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub pixel_aspect: f64,
    /// Straight RGBA 0–1.
    pub color: [f64; 4],
}

/// Settings of the solid item at `item`, or `None` when it is not one.
pub fn solid_info(stage: &bae_model::Stage, item: &PrimPath) -> Option<SolidInfo> {
    let view = stage.prim(item)?;
    if !view.is_a(&PrimType::ASSET)
        || query::static_value(&view, "kind") != Some(Value::Enum("solid".into()))
    {
        return None;
    }
    let num = |a: &str| query::static_value(&view, a).and_then(|v| v.as_f64());
    let color = match query::static_value(&view, "solid_color") {
        Some(Value::Color(c)) => c,
        _ => [0.5, 0.5, 0.5, 1.0],
    };
    Some(SolidInfo {
        path: item.clone(),
        name: query::display_name(&view),
        width: num("width").unwrap_or(0.0).max(0.0) as u32,
        height: num("height").unwrap_or(0.0).max(0.0) as u32,
        pixel_aspect: num("pixel_aspect").filter(|a| *a > 0.0).unwrap_or(1.0),
        color,
    })
}

/// The solid item a layer uses (solid, adjustment and null layers), if any.
pub fn layer_solid(stage: &bae_model::Stage, layer: &PrimPath) -> Option<PrimPath> {
    if !query::is_layer(stage, layer) {
        return None;
    }
    let view = stage.prim(layer)?;
    match query::static_value(&view, "source") {
        Some(Value::PrimRef(src)) if solid_info(stage, &src).is_some() => Some(src),
        _ => None,
    }
}

/// Every layer, in every comp, that uses the solid item `item`.
pub fn solid_users(stage: &bae_model::Stage, item: &PrimPath) -> Vec<PrimPath> {
    query::comps(stage)
        .iter()
        .flat_map(|c| query::comp_layers(stage, c))
        .filter(|l| layer_solid(stage, l).as_ref() == Some(item))
        .collect()
}

pub struct SetSolidSettings;

#[derive(Deserialize, JsonSchema)]
pub struct SolidSettingsParams {
    /// A layer that uses a solid (solid, adjustment or null layer), or a solid item.
    pub target: PrimPath,
    /// The solid's name; layers still showing the old name follow it.
    #[serde(default)]
    pub name: Option<String>,
    /// Size in pixels, 1–30000.
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    /// Pixel aspect ratio, 0.01–100.
    #[serde(default)]
    pub pixel_aspect: Option<f64>,
    /// Straight RGBA 0–1.
    #[serde(default)]
    pub color: Option<[f64; 4]>,
    /// Layer targets only: when other layers use the same solid, change it for
    /// all of them (true) or give this layer its own changed copy (false,
    /// AE's default). A solid item target always changes every layer.
    #[serde(default)]
    pub affect_all: bool,
}

/// Output of `solid.set_settings`.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct SolidOutput {
    /// The solid item that now has the settings (a new one when it was forked).
    pub solid: PrimPath,
    /// The layers that changed.
    pub layers: Vec<PrimPath>,
}

impl bae_model::Command for SetSolidSettings {
    type Params = SolidSettingsParams;
    bae_model::read_command_params!(SolidSettingsParams {
        target,
        name = default,
        width = default,
        height = default,
        pixel_aspect = default,
        color = default,
        affect_all = default,
    });
    type Output = SolidOutput;
    const ID: &'static str = "solid.set_settings";
    const TITLE: &'static str = "Solid Settings";
    const DESCRIPTION: &'static str = "Change a solid's name, size, pixel aspect ratio and color (AE Solid Settings, Cmd/Ctrl+Shift+Y). Target a solid, adjustment or null layer, or a solid item. For a layer whose solid other layers use too, affect_all=false gives the layer its own copy; true changes the shared solid. Anchor points scale with the size, so the solid stays in place.";

    fn run(&self, tx: &mut Transaction<'_>, p: Self::Params) -> Result<SolidOutput, CommandError> {
        let color = p.color.map(|color| {
            color.map(|c| match c.is_finite() {
                true => tx.within(&p.target, "color", c, [0.0, 1.0]),
                false => c,
            })
        });
        let stage = tx.stage();
        let (item, layer) = if let Some(info) = solid_info(stage, &p.target) {
            (info.path, None)
        } else if let Some(item) = layer_solid(stage, &p.target) {
            (item, Some(p.target.clone()))
        } else {
            return Err(fail(format!(
                "{} is neither a solid item nor a layer that uses one",
                p.target
            )));
        };
        let old = solid_info(stage, &item).expect("checked above");
        let name = match p.name.as_deref().map(str::trim) {
            Some("") => return Err(fail("the solid name cannot be empty")),
            Some(n) => n.to_owned(),
            None => old.name.clone(),
        };
        let width = p.width.unwrap_or(old.width);
        let height = p.height.unwrap_or(old.height);
        if !(1..=30_000).contains(&width) || !(1..=30_000).contains(&height) {
            return Err(fail("solid size must be between 1 and 30000 pixels"));
        }
        let pixel_aspect = p.pixel_aspect.unwrap_or(old.pixel_aspect);
        if !(pixel_aspect.is_finite() && (0.01..=100.0).contains(&pixel_aspect)) {
            return Err(fail("pixel aspect ratio must be between 0.01 and 100"));
        }
        let color = color.unwrap_or(old.color);
        if color.iter().any(|c| !c.is_finite()) {
            return Err(fail("color channels must be numbers"));
        }

        let users = solid_users(stage, &item);
        let fork = matches!(&layer, Some(l) if !p.affect_all && users.iter().any(|u| u != l));
        let (solid, affected) = if fork {
            let layer = layer.expect("fork needs a layer");
            let solids = destination(tx)?;
            ensure_folder(tx, &solids)?;
            let copy = child(
                &solids,
                &query::unique_child_name(tx.stage(), &solids, &name),
            )?;
            create(tx, &copy, PrimType::ASSET, None)?;
            set(tx, &copy, "kind", Value::Enum("solid".into()))?;
            if let Some(label) = tx
                .stage()
                .prim(&item)
                .and_then(|v| query::static_value(&v, "label"))
            {
                set(tx, &copy, "label", label)?;
            }
            set(tx, &layer, "source", Value::PrimRef(copy.clone()))?;
            (copy, vec![layer])
        } else {
            (item, users)
        };
        if fork {
            set(tx, &solid, "name", Value::String(name.clone()))?;
        } else {
            crate::rename::rename(tx, &solid, &name)?;
        }
        set(tx, &solid, "width", Value::Int(i64::from(width)))?;
        set(tx, &solid, "height", Value::Int(i64::from(height)))?;
        set(tx, &solid, "pixel_aspect", Value::Float(pixel_aspect))?;
        set(tx, &solid, "solid_color", Value::Color(color))?;

        // The layers follow: a name that was the solid's follows the new name (unless the
        // layer was given that very name, AE 26.2.1), and what they keep relative to its
        // size is scaled with it.
        tx.allow_locked(|tx| -> Result<(), CommandError> {
            for l in &affected {
                let layer_name = tx.stage().prim(l).map(|v| query::display_name(&v));
                if name != old.name
                    && layer_name.as_deref() == Some(old.name.as_str())
                    && !crate::replace_source::has_own_name(tx.stage(), l)
                {
                    crate::rename::rename(tx, l, &name)?;
                }
            }
            Ok(())
        })?;
        let old_size = Some([f64::from(old.width), f64::from(old.height)]);
        if fork {
            crate::source_size::replaced(tx, &affected[0], old_size)?;
        } else {
            crate::source_size::resized(tx, &solid, old_size)?;
        }
        Ok(SolidOutput {
            solid,
            layers: affected,
        })
    }
}
