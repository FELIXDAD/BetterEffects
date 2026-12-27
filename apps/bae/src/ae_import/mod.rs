//! "Import from After Effects": what of After Effects' settings is made BAE's, and how it
//! is put back. Each import is written down in `<state>/ae-import.json`.

mod window;
pub(crate) mod workspaces;

use std::io;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use bae_host::ae_prefs::AfterEffects;
use bae_platform::{AppDirs, SettingsFile, VersionedSettings};
use bae_ui::presets::AE_KEYMAP;
use bae_ui::workbench::Workbench;
use serde::{Deserialize, Serialize};

use crate::i18n::tr;
pub use window::{Answer, CHOOSE_FOLDER, Window};
use workspaces::{AeWorkspace, ScriptPanel, Whose};

/// What an After Effects has for BAE.
#[derive(Debug, Default)]
pub struct Contents {
    pub workspaces: Vec<(AeWorkspace, Whose)>,
    /// The panels of scripts in the workspace in use.
    pub panels: Vec<ScriptPanel>,
    /// Files that could not be read, and why.
    pub unread: Vec<(PathBuf, String)>,
    /// How many plug-ins and scripts BAE finds in After Effects' own folders.
    pub plug_ins: usize,
    pub scripts: usize,
    /// It is open: its files say what it last saved.
    pub open: bool,
}

/// Reads what `ae` has. Takes a while with many plug-ins: not on the UI thread.
pub fn contents(ae: &AfterEffects) -> Contents {
    let (values, unread) = ae.read();
    let in_use = AfterEffects::workspace_in_use(&values);
    let workspaces = workspaces::all_in(&ae.folder, in_use);
    let used = workspaces.iter().find(|(_, whose)| *whose == Whose::InUse);
    let panels = used.map(|(w, _)| w.script_panels()).unwrap_or_default();
    let mut contents = Contents {
        panels,
        workspaces,
        unread: unread
            .into_iter()
            .map(|(f, e)| (f, e.to_string()))
            .collect(),
        ..Contents::default()
    };
    if ae.here {
        contents.open = bae_aex::ae_is_open();
        contents.plug_ins = bae_aex::ae_plugin_count();
        let scripts = bae_aex::ae_script_folders();
        let count = scripts
            .iter()
            .map(|f| bae_ui_motion::scripts::count_scripts(f));
        contents.scripts = count.sum();
    }
    contents
}

/// What an import did, in the user's words.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Done {
    /// What was made of each kind of thing.
    pub moved: Vec<(Kind, String)>,
    /// What was not, and why.
    pub left: Vec<(String, String)>,
}

/// The kinds of things an After Effects has for BAE.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Workspaces,
    ScriptPanels,
    PlugIns,
    Scripts,
}

/// Imports what is chosen in `window` from its After Effects.
pub fn run(window: &Window, workbench: &mut Workbench, records: Option<&Records>) -> Done {
    let mut done = Done::default();
    let (Some(ae), Some(contents)) = (window.after_effects(), window.contents()) else {
        return done;
    };
    let mut import = Import {
        from: ae.name.clone(),
        at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
        ..Import::default()
    };
    let chosen: Vec<_> = window.chosen_workspaces().collect();
    let uses = chosen.iter().any(|(_, whose)| *whose == Whose::InUse);
    if !chosen.is_empty() {
        take_workspaces(&chosen, &ae.name, workbench, &mut import, &mut done);
    }
    if window.is_chosen(Kind::ScriptPanels) {
        take_script_panels(&contents.panels, uses, workbench, &mut import, &mut done);
    }
    let something = import.workspaces.is_some() || !import.panels.is_empty();
    if something && let Some(Err(error)) = records.map(|r| r.add(import)) {
        tracing::warn!("the import is not written down: {error}");
        let what = tr("The way back to before the import").to_owned();
        done.left.push((what, error.to_string()));
    }
    workbench.save_soon();
    done
}

/// Makes `chosen` workspaces of the user's and goes to the one in use in AE, or the first.
fn take_workspaces(
    chosen: &[&(AeWorkspace, Whose)],
    from: &str,
    workbench: &mut Workbench,
    import: &mut Import,
    done: &mut Done,
) {
    let before = workbench.active_workspace().to_owned();
    let (mut made, mut names, mut left_out) = (Vec::new(), Vec::new(), Vec::new());
    let mut front = 0;
    let size = Some(workbench.panels_size()).filter(|s| s.min_elem() > 0.0);
    for (at, (workspace, whose)) in chosen.iter().enumerate() {
        let known = |id: &str| workbench.has_panel(id);
        let layout = workspace.layout(&known, &mut left_out, size.map(Into::into));
        let taken = |title: &str| {
            let mut there = workbench.workspaces();
            there.any(|(_, w)| w.title == title || tr(&w.title) == title)
        };
        let named = if taken(&workspace.name) {
            format!("{} ({from})", workspace.name)
        } else {
            workspace.name.clone()
        };
        let mut title = named.clone();
        let mut n = 2;
        while taken(&title) {
            title = format!("{named} {n}");
            n += 1;
        }
        made.push(workbench.add_workspace(&title, AE_KEYMAP.to_owned(), layout));
        names.push(title);
        if *whose == Whose::InUse {
            front = at;
        }
    }
    workbench.switch_workspace(&made[front]);
    let said = tr("{n}; “{name}” is in front").replace("{n}", &made.len().to_string());
    done.moved
        .push((Kind::Workspaces, said.replace("{name}", &names[front])));
    let why = tr("BAE does not have this panel; its place went to the others.");
    for panel in left_out {
        let what = tr("Workspaces: the panel “{panel}”").replace("{panel}", &panel);
        done.left.push((what, why.to_owned()));
    }
    import.workspaces = Some(Workspaces { before, made });
}

/// Opens the panels of scripts AE had open beside the same panels; `there`: the workspace
/// they are in is BAE's now, with them.
fn take_script_panels(
    panels: &[ScriptPanel],
    there: bool,
    workbench: &mut Workbench,
    import: &mut Import,
    done: &mut Done,
) {
    let mut placed = Vec::new();
    for panel in panels {
        if !workbench.has_panel(&panel.panel) {
            let what = tr("The script panel “{panel}”").replace("{panel}", &panel.script);
            let why = tr("BAE does not find this script.").to_owned();
            // (The workspace has said so of a panel.)
            done.left.retain(|(said, _)| !said.contains(&panel.script));
            done.left.push((what, why));
            continue;
        }
        let id = bae_ui::PanelId::new(&*panel.panel);
        let beside = panel.beside.iter().map(|b| bae_ui::PanelId::new(&**b));
        let beside: Vec<_> = beside.collect();
        if !there && workbench.open_panel_beside(id, &beside) {
            import.panels.push(panel.panel.clone());
            import.panels_in = workbench.active_workspace().to_owned();
        }
        placed.push(&*panel.script);
    }
    if !placed.is_empty() {
        let said = tr("{panels}: where they were").replace("{panels}", &placed.join(", "));
        done.moved.push((Kind::ScriptPanels, said));
    }
}

/// Puts everything back as it was before the last import.
pub fn put_back(workbench: &mut Workbench, records: &Records) -> io::Result<()> {
    let Some(import) = records.last() else {
        return Ok(());
    };
    let now = workbench.active_workspace().to_owned();
    if !import.panels.is_empty() && workbench.switch_workspace(&import.panels_in) {
        for panel in &import.panels {
            workbench.take_out_panel(&bae_ui::PanelId::new(&**panel));
        }
        workbench.switch_workspace(&now);
    }
    put_back_workspaces(workbench, &import);
    records.remove_last()
}

/// What one import changed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Import {
    /// `After Effects 2026 (26.2)`.
    pub from: String,
    /// Seconds since 1970.
    pub at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspaces: Option<Workspaces>,
    /// Panels that were opened, and the workspace they were opened in.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub panels: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub panels_in: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Workspaces {
    /// The one that was in front.
    pub before: String,
    /// Those made.
    pub made: Vec<String>,
}

/// Every import that has not been put back, the last one last.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
struct Imports(Vec<Import>);

impl VersionedSettings for Imports {
    const KIND: &'static str = "bae-ae-import";
    const VERSION: u32 = 1;
}

/// Where the imports are written down.
#[derive(Clone, Debug)]
pub struct Records(SettingsFile<Imports>);

impl Records {
    pub fn new(dirs: &AppDirs) -> Self {
        Records(SettingsFile::new(dirs.state_file("ae-import.json")))
    }

    /// The last import, which is the one to be put back.
    pub fn last(&self) -> Option<Import> {
        self.0.load().value.0.pop()
    }

    pub fn add(&self, import: Import) -> io::Result<()> {
        let mut all = self.0.load().value;
        all.0.push(import);
        self.0.save(&all)
    }

    /// Takes the last one away: it has been put back.
    pub fn remove_last(&self) -> io::Result<()> {
        let mut all = self.0.load().value;
        all.0.pop();
        self.0.save(&all)
    }
}

/// What is said before the last import is put back, if that takes away something the user has
/// made since: the workspaces imported and changed after it.
pub fn lost_by_put_back(workbench: &Workbench, records: &Records) -> Option<String> {
    let made = records.last()?.workspaces?.made;
    let there = workbench.workspaces();
    let there: Vec<_> = there
        .filter(|(id, _)| made.iter().any(|m| m == id))
        .collect();
    let changed = there
        .iter()
        .filter(|(id, _)| workbench.is_workspace_changed(id));
    let changed: Vec<_> = changed.map(|(_, w)| &*w.title).collect();
    if changed.is_empty() {
        return None;
    }
    let said = tr(
        "Put Back deletes the {n} workspaces that were imported, also what you changed in them since: {names}.",
    );
    let said = said.replace("{n}", &there.len().to_string());
    Some(said.replace("{names}", &changed.join(tr(", "))))
}

/// Takes the workspaces made away again and goes back to the one that was in front.
pub fn put_back_workspaces(workbench: &mut Workbench, import: &Import) {
    let Some(workspaces) = &import.workspaces else {
        return;
    };
    let made = |id: &str| workspaces.made.iter().any(|m| m == id);
    if made(workbench.active_workspace()) && !workbench.switch_workspace(&workspaces.before) {
        let all: Vec<_> = workbench
            .workspaces()
            .map(|(id, _)| id.to_owned())
            .collect();
        if let Some(other) = all.into_iter().find(|id| !made(id)) {
            workbench.switch_workspace(&other);
        }
    }
    for id in &workspaces.made {
        workbench.delete_workspace(id);
    }
    workbench.save_soon();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_are_written_down_one_after_the_other() {
        let root = tempfile::tempdir().unwrap();
        let records = Records::new(&AppDirs::under_root(root.path().to_owned()));
        assert_eq!(records.last(), None);
        let import = |from: &str| Import {
            from: from.into(),
            ..Import::default()
        };
        records.add(import("one")).unwrap();
        records.add(import("two")).unwrap();
        assert_eq!(records.last(), Some(import("two")));
        records.remove_last().unwrap();
        assert_eq!(records.last(), Some(import("one")));
        records.remove_last().unwrap();
        assert_eq!(records.last(), None);
    }
}
