//! Layers that go between After Effects and BAE as a copy does. A script of BAE's there
//! (`bridges/ae/bae-layers.jsx`) writes what is selected in AE as an interchange file;
//! [`PasteFromAe`] reads it as an import is read and pastes it as BAE's own copies are pasted.
//! The other way [`Alone`] makes a project of copied layers, which that script imports.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use bae_interop_ae::{Effects, ImportOptions, ReportEntry, plan_import, read_project};
use bae_model::{
    AuthorId, Command, CommandError, Op, Place, PrimPath, PrimTree, PrimType, Stage, Time,
    Transaction, Value,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::cleanup::{identity, items};
use crate::layer::{CopiedLayer, PasteLayers, PasteLayersParams, copy_layers};
use crate::query::{self, ASSETS_FOLDER, COMPS_FOLDER, SOLIDS_FOLDER};
use crate::util::{child, composed_tree, ensure_folder, fail, insert, map_refs};

pub struct PasteFromAe {
    pub(crate) effects: Effects,
}

#[derive(Deserialize, JsonSchema)]
pub struct PasteFromAeParams {
    /// What After Effects wrote of the layers selected there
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
    bae_model::read_command_params!(PasteFromAeParams {
        file,
        comp,
        above = default,
        time = default,
        project_dir = default
    });
    type Output = PastedFromAe;
    const ID: &'static str = "layer.paste_from_ae";
    const FILESYSTEM: bool = true;
    const TITLE: &'static str = "Paste";
    const DESCRIPTION: &'static str = "Paste layers that were copied in After Effects, with the comps and footage they show: as layer.paste does with layers copied in BAE. Footage and solids the project has already are used, not added again. Returns the new layers and everything of them that is not as it was in After Effects.";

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

        // (A layer that is there only as another's parent shows something, too.)
        let shown = shown_by(&theirs, &comp, copies.iter().map(|c| &c.tree));
        let (moved, new) = destinations(tx, &theirs, shown.into_values().collect())?;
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
                path: child(&PrimPath::root(), &tree.name)?,
                tree: tree.clone(),
                index: None,
            })?;
        }
        Ok(())
    })?;
    Ok(stage)
}

type Moves = Vec<(PrimPath, PrimPath)>;

/// Where the items (`trees`, at the root of the stage `theirs`) are in the project from now on,
/// and those that are not in it yet.
fn destinations(
    tx: &mut Transaction<'_>,
    theirs: &Stage,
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
        let from = child(&PrimPath::root(), &tree.name)?;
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
        let folder = PrimPath::new(folder).expect("valid");
        ensure_folder(tx, &folder)?;
        let stage = tx.stage();
        let base = query::own_name(stage, &tree.name);
        let name = query::next_child_name(&base, &mut 0, |name| {
            let free = query::child_name_is_free(stage, &folder, name);
            free && folder.child(name).is_ok_and(|path| !taken.contains(&path))
        });
        let to = child(&folder, &name)?;
        taken.insert(to.clone());
        moved.push((from, to.clone()));
        tree.name = name;
        new.push((to, tree));
    }
    Ok((moved, new))
}

/// What the comp of [`Alone`] is called.
pub const ALONE: &str = "BAE Clipboard";

/// Copied layers and what they show, for a project of their own: taken from the open one at once,
/// put together where it holds nobody up.
pub struct Alone {
    /// The items and the folders they are in, those first; where each is.
    items: Vec<(PrimPath, PrimTree)>,
    /// The comp they were copied in, without layers.
    comp: PrimTree,
    copied: Vec<CopiedLayer>,
}

impl Alone {
    pub fn of(stage: &Stage, comp: &PrimPath, copied: Vec<CopiedLayer>) -> Self {
        let mut items = BTreeMap::new();
        let settings = PrimPath::new(crate::project_settings::PROJECT).expect("valid");
        if stage.has_prim(&settings) {
            items.insert(settings.clone(), composed_tree(stage, &settings));
        }
        for (item, tree) in shown_by(stage, comp, copied.iter().map(|c| &c.tree)) {
            for folder in item.ancestors().filter(|f| !f.is_root()) {
                items.entry(folder).or_insert_with_key(|f| bare(stage, f));
            }
            items.insert(item, tree);
        }
        let mut comp = bare(stage, comp);
        let mut layers = PrimTree {
            name: query::LAYERS.to_owned(),
            spec: Default::default(),
            children: Vec::new(),
        };
        layers.spec.prim_type = Some(PrimType::FOLDER);
        comp.children.push(layers);
        // (A folder's path is before those of what is in it.)
        Alone {
            items: items.into_iter().collect(),
            comp,
            copied,
        }
    }

    /// The project; its layers are in a comp called [`ALONE`].
    pub fn project(self) -> Result<Stage, CommandError> {
        let mut stage = Stage::new();
        stage.transact(&AuthorId::system(), "", |tx| -> Result<(), CommandError> {
            for (path, tree) in self.items {
                insert(tx, &path, tree, None, Place::Last)?;
            }
            let root = PrimPath::root();
            let name = query::unique_child_name(tx.stage(), &root, "bae_clipboard");
            let path = child(&root, &name)?;
            let mut comp = self.comp;
            comp.name = name;
            let called = bae_model::AttrSpec::with_value(Value::String(ALONE.into()));
            comp.spec.attrs.insert("name".into(), called);
            insert(tx, &path, comp, None, Place::Last)?;
            let paste = PasteLayersParams {
                comp: path,
                layers: self.copied,
                above: None,
                time: None,
            };
            PasteLayers.run(tx, paste)?;
            Ok(())
        })?;
        stage.clear_undo();
        Ok(stage)
    }
}

/// The items of `stage` that `layers` of `comp` show, and those these show. (A parent, a matte or an
/// effect's layer is in `comp`: that is not shown.)
fn shown_by<'t>(
    stage: &Stage,
    comp: &PrimPath,
    layers: impl Iterator<Item = &'t PrimTree>,
) -> BTreeMap<PrimPath, PrimTree> {
    let mut todo = Vec::new();
    for layer in layers {
        each_ref(layer, &mut |path: &PrimPath| todo.push(path.clone()));
    }
    let mut shown = BTreeMap::new();
    while let Some(path) = todo.pop() {
        let item = item_of(stage, &path);
        if let Some(item) = item.filter(|i| i != comp && !shown.contains_key(i)) {
            let tree = composed_tree(stage, &item);
            each_ref(&tree, &mut |path: &PrimPath| todo.push(path.clone()));
            shown.insert(item, tree);
        }
    }
    shown
}

/// The prim at `path` as it is, without what is in it.
fn bare(stage: &Stage, path: &PrimPath) -> PrimTree {
    let mut tree = PrimTree {
        name: path.name().to_owned(),
        spec: Default::default(),
        children: Vec::new(),
    };
    if let Some(prim) = stage.prim(path) {
        tree.spec.prim_type = prim.prim_type().cloned();
        for name in prim.attr_names() {
            if let Some(attr) = prim.attr(name) {
                tree.spec.attrs.insert(name.into(), attr.clone());
            }
        }
    }
    tree
}

/// The project item that is, or has, what is at `path`.
fn item_of(stage: &Stage, path: &PrimPath) -> Option<PrimPath> {
    let is_item = |path: &PrimPath| {
        let prim = stage.prim(path);
        prim.is_some_and(|p| p.is_a(&PrimType::COMP) || p.is_a(&PrimType::ASSET))
    };
    // (A proxy is in the item it is of.)
    let within = std::iter::once(path.clone()).chain(path.ancestors());
    within.filter(is_item).last()
}

fn each_ref(tree: &PrimTree, f: &mut impl FnMut(&PrimPath)) {
    for attr in tree.spec.attrs.values() {
        let keys = attr.keyframes.values().map(|k| &k.value);
        for value in attr.value.iter().chain(keys) {
            if let Value::PrimRef(path) | Value::AssetRef(path) = value {
                f(path);
            }
        }
    }
    for child in &tree.children {
        each_ref(child, f);
    }
}
