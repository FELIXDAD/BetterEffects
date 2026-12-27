//! Layers that go between After Effects and BAE as a copy does. BAE's panel there
//! (`bridges/ae/bae-panel.jsx`) writes what is selected in AE as an interchange file;
//! [`PasteFromAe`] reads it as an import is read and pastes it as BAE's own copies are pasted.
//! The other way [`alone`] makes a project of copied layers, which the panel imports.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use bae_interop_ae::{Effects, ImportOptions, ReportEntry, plan_import, read_project};
use bae_model::{
    AuthorId, Command, CommandError, Op, Place, PrimPath, PrimTree, PrimType, Stage, Time,
    Transaction, Value,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::cleanup::{ReduceProject, ReduceProjectParams, identity, items};
use crate::layer::{CopiedLayer, PasteLayers, PasteLayersParams, copy_layers};
use crate::query::{self, ASSETS_FOLDER, COMPS_FOLDER, SOLIDS_FOLDER};
use crate::util::{composed_tree, ensure_folder, fail, insert, map_refs};

pub struct PasteFromAe {
    pub(crate) effects: Effects,
}

#[derive(Deserialize, JsonSchema)]
pub struct PasteFromAeParams {
    /// What BAE's panel in After Effects wrote of the layers selected there
    /// (`.bae-interchange.json`).
    pub file: String,
    /// Comp to paste into.
    pub comp: PrimPath,
    /// Paste directly above this layer of `comp`; default the top of the comp.
    #[serde(default)]
    pub above: Option<PrimPath>,
    /// Move the pasted layers in time so the earliest in point is here (comp
    /// flicks; AE: Paste at Current Time).
    #[serde(default)]
    pub time: Option<Time>,
    /// The folder the BAE project is saved in: footage paths are written
    /// relative to it too.
    #[serde(default)]
    pub project_dir: Option<String>,
}

#[derive(Serialize)]
pub struct PastedFromAe {
    /// The new layers, top first.
    pub paths: Vec<PrimPath>,
    /// The comps, footage and solids that came with them; what was in the
    /// project already is used as it is there.
    pub items: Vec<PrimPath>,
    /// What of the layers is not here as it was in AE.
    pub unlike: Vec<ReportEntry>,
}

impl Command for PasteFromAe {
    type Params = PasteFromAeParams;
    type Output = PastedFromAe;
    const ID: &'static str = "layer.paste_from_ae";
    const FILESYSTEM: bool = true;
    const TITLE: &'static str = "Paste";
    const DESCRIPTION: &'static str = "Paste the layers that BAE's panel in After Effects copied, with the comps and footage they show: as layer.paste does with layers copied in BAE. Footage and solids the project has already are used, not added again. Returns the new layers and everything of them that is not as it was in After Effects.";

    fn run(&self, tx: &mut Transaction<'_>, p: Self::Params) -> Result<PastedFromAe, CommandError> {
        tx.stage().require_prim(&p.comp)?;
        let file = Path::new(&p.file);
        let doc = read_project(file)?;
        let Some(copied) = &doc.copied else {
            return Err(fail("no layers that were copied in After Effects"));
        };
        let options = ImportOptions {
            project_dir: p.project_dir,
            at_root: true,
            in_use: true,
        };
        let lookup = |name: &str| (self.effects)(name);
        let plan = plan_import(&doc, file, tx.stage(), &lookup, &options)?;
        let placed = |path: &PrimPath| {
            let (from, to) = plan
                .moved
                .iter()
                .find(|(from, _)| from.is_prefix_of(path))?;
            path.reparent(from, to)
        };
        // As in AE, but with these layers only: the comp they were copied in.
        let theirs = theirs(&plan.tree.children)?;
        let comp = placed(&copied.comp).ok_or_else(|| fail("the copied layers have no comp"))?;
        let layers = copied.layers.iter().filter_map(placed);
        let layers: Vec<PrimPath> = layers.filter(|l| theirs.has_prim(l)).collect();
        if layers.is_empty() {
            return Err(fail("no layers were copied in After Effects"));
        }
        let mut copies = copy_layers(&theirs, &layers, copied.time);

        let (moved, new) = destinations(tx, &theirs, &comp, plan.tree.children)?;
        let follow = |path: &PrimPath| {
            let mut moved = moved.iter();
            moved.find_map(|(from, to)| path.reparent(from, to))
        };
        let mut items = Vec::with_capacity(new.len());
        for (path, mut tree) in new {
            map_refs(&mut tree, &follow);
            insert(tx, &path, tree, None, Place::Last)?;
            items.push(path);
        }
        for copy in &mut copies {
            map_refs(&mut copy.tree, &follow);
        }
        let paste = PasteLayersParams {
            comp: p.comp,
            layers: copies,
            above: p.above,
            time: p.time,
        };
        let paths = PasteLayers.run(tx, paste)?.paths;
        bae_interop_ae::take_definitions(tx, plan.definitions)?;
        Ok(PastedFromAe {
            paths,
            items,
            unlike: plan.report.entries,
        })
    }
}

/// A project of `trees`.
fn theirs(trees: &[PrimTree]) -> Result<Stage, CommandError> {
    let mut stage = Stage::new();
    stage.transact(&AuthorId::system(), "", |tx| -> Result<(), CommandError> {
        for tree in trees {
            tx.apply(Op::RestorePrim {
                path: PrimPath::root().child(&tree.name)?,
                tree: tree.clone(),
                index: None,
            })?;
        }
        Ok(())
    })?;
    Ok(stage)
}

type Moves = Vec<(PrimPath, PrimPath)>;

/// Where the items (`trees`, those of the stage `theirs`) are in the project from now on, and
/// those that are not in it yet; all but `comp`, whose layers are copied.
fn destinations(
    tx: &mut Transaction<'_>,
    theirs: &Stage,
    comp: &PrimPath,
    trees: Vec<PrimTree>,
) -> Result<(Moves, Vec<(PrimPath, PrimTree)>), CommandError> {
    let stage = tx.stage();
    let mut here: HashMap<String, PrimPath> = HashMap::new();
    for item in items(stage) {
        if let Some(key) = identity(stage, &item) {
            here.entry(key).or_insert(item);
        }
    }
    let mut moved = Vec::with_capacity(trees.len());
    let (mut new, mut taken) = (Vec::new(), HashSet::new());
    for mut tree in trees {
        let from = PrimPath::root().child(&tree.name)?;
        if from == *comp {
            continue;
        }
        let same = identity(theirs, &from).and_then(|key| here.get(&key));
        if let Some(same) = same {
            moved.push((from, same.clone()));
            continue;
        }
        let kind = tree.spec.attrs.get("kind").and_then(|a| a.value.as_ref());
        let folder = match &tree.spec.prim_type {
            Some(t) if *t == PrimType::COMP => COMPS_FOLDER,
            _ if matches!(kind, Some(Value::Enum(kind)) if kind == "solid") => SOLIDS_FOLDER,
            _ => ASSETS_FOLDER,
        };
        let folder = PrimPath::new(folder)?;
        ensure_folder(tx, &folder)?;
        let stage = tx.stage();
        let base = query::own_name(stage, &tree.name);
        let name = query::next_child_name(&base, &mut 0, |name| {
            let free = query::child_name_is_free(stage, &folder, name);
            free && folder.child(name).is_ok_and(|path| !taken.contains(&path))
        });
        let to = folder.child(&name)?;
        taken.insert(to.clone());
        moved.push((from, to.clone()));
        tree.name = name;
        new.push((to, tree));
    }
    Ok((moved, new))
}

/// What the comp of [`alone`] is called.
pub const ALONE: &str = "BAE Clipboard";

/// Leaves only `copied` in the project, in a comp called [`ALONE`] that is as `comp` is, and
/// what they show. For a copy of the project: nothing of this can be undone.
pub fn alone(
    stage: &mut Stage,
    comp: &PrimPath,
    copied: Vec<CopiedLayer>,
) -> Result<PrimPath, CommandError> {
    let (comp, _) = stage.transact(
        &AuthorId::system(),
        "",
        |tx| -> Result<PrimPath, CommandError> {
            let mut tree = composed_tree(tx.stage(), comp);
            tree.children.clear();
            let name = Value::String(ALONE.into());
            let name = bae_model::AttrSpec::with_value(name);
            tree.spec.attrs.insert("name".into(), name);
            let root = PrimPath::root();
            let path = root.child(&query::unique_child_name(
                tx.stage(),
                &root,
                "bae_clipboard",
            ))?;
            tree.name = path.name().to_owned();
            insert(tx, &path, tree, None, Place::Last)?;
            let paste = PasteLayersParams {
                comp: path.clone(),
                layers: copied,
                above: None,
                time: None,
            };
            PasteLayers.run(tx, paste)?;
            let keep = ReduceProjectParams {
                items: vec![path.clone()],
            };
            tx.allow_locked(|tx| ReduceProject.run(tx, keep))?;
            Ok(path)
        },
    )?;
    stage.clear_undo();
    Ok(comp)
}
