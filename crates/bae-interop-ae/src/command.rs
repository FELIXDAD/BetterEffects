//! `ae.import`: the import as a bae-model command, so File ▸ Import, scripts
//! and agents (MCP) run it as one undo step.

use std::path::Path;
use std::sync::{Arc, Mutex, mpsc};

use bae_model::effect::EffectDef;
use bae_model::{Command, CommandError, CommandRegistry, Op, Transaction};
use schemars::JsonSchema;
use serde::Deserialize;

use crate::import::{Destination, ImportOptions, ImportPlan, plan_for, plan_import};
use crate::report::ImportReport;

/// Effect definitions by matchName, shared with the app's effect registry.
pub type Effects = Arc<dyn Fn(&str) -> Option<EffectDef> + Send + Sync>;

/// Registers the AE interchange commands; `effects` finds BAE's effect
/// definitions (unknown effects import as placeholders).
pub fn register_commands(r: &mut CommandRegistry, effects: Effects) -> Result<(), CommandError> {
    r.register(ImportAe::new(effects))
}

/// `ae.import`.
#[derive(Clone)]
pub struct ImportAe {
    effects: Effects,
    queued: Arc<Mutex<Option<Queued>>>,
}

#[derive(Debug)]
pub struct PreparedImport {
    revision: u64,
    file: String,
    project_dir: Option<String>,
    plan: ImportPlan,
}

struct Queued {
    import: PreparedImport,
    report: mpsc::Sender<ImportReport>,
}

impl ImportAe {
    pub fn new(effects: Effects) -> Self {
        ImportAe {
            effects,
            queued: Default::default(),
        }
    }

    /// Capture the destination on the caller, then read and plan on a worker.
    pub fn prepare(
        &self,
        stage: &bae_model::Stage,
        file: String,
        project_dir: Option<String>,
    ) -> impl FnOnce() -> Result<PreparedImport, crate::Error> + Send + 'static + use<> {
        let revision = stage.revision();
        let target = Destination::of(stage);
        let effects = self.effects.clone();
        move || {
            let path = Path::new(&file);
            let t=std::time::Instant::now();
            let doc = crate::read_project(path)?;
            eprintln!("PROBE read={:?}", t.elapsed());
            let t=std::time::Instant::now();
            let options = ImportOptions {
                project_dir,
                ..Default::default()
            };
            let plan = plan_for(&doc, path, &target, &*effects, &options)?;
            eprintln!("PROBE plan={:?}", t.elapsed());
            Ok(PreparedImport {
                revision,
                file,
                project_dir: options.project_dir,
                plan,
            })
        }
    }

    /// Hand off one plan for this app's next command, without serializing its tree.
    pub fn queue(
        &self,
        import: PreparedImport,
    ) -> (serde_json::Value, mpsc::Receiver<ImportReport>) {
        let params = serde_json::json!({
            "file": import.file,
            "project_dir": import.project_dir,
            "prepared_revision": import.revision
        });
        let (report, rx) = mpsc::channel();
        *self.queued.lock().unwrap() = Some(Queued { import, report });
        (params, rx)
    }

    /// Release the hand-off even if command dispatch was denied or cancelled.
    pub fn discard(&self) {
        self.queued.lock().unwrap().take();
    }
}

#[derive(Deserialize, JsonSchema)]
pub struct ImportAeParams {
    /// An After Effects project (`.aep`, read directly: comps, layers and
    /// their transforms so far) or the interchange file
    /// `bridges/ae/bae-export.jsx` wrote in After Effects
    /// (`<project>.bae-interchange.json`, everything it exports).
    pub file: String,
    #[serde(flatten)]
    pub options: ImportOptions,
    /// App-local hand-off only. Scripts continue to provide just the file and options.
    #[schemars(skip)]
    #[serde(default)]
    pub prepared_revision: Option<u64>,
}

impl Command for ImportAe {
    type Params = ImportAeParams;
    type Output = ImportReport;
    const ID: &'static str = "ae.import";
    const FILESYSTEM: bool = true;
    const TITLE: &'static str = "Import AE Project";
    const DESCRIPTION: &'static str = "Import an After Effects project exported with the BAE export script (bridges/ae/bae-export.jsx): comps, layers, keyframes with their eases, expressions, masks, shapes, text and animators, effects, markers and footage (relinked from the file's manifest), all in a new project folder named after the AE project. Into a project with nothing in it yet the AE project's settings come too (color depth, working space and gamma, expression engine, time display); one that has something keeps its own, and those that differ are listed. Returns what was imported and everything that did not map (effects BAE does not have stay as placeholders).";

    fn run(&self, tx: &mut Transaction<'_>, p: Self::Params) -> Result<ImportReport, CommandError> {
        let (plan, report) = if let Some(revision) = p.prepared_revision {
            let mut slot = self.queued.lock().unwrap();
            let matches = |q: &Queued| {
                q.import.revision == revision
                    && revision == tx.stage().revision()
                    && q.import.file == p.file
                    && q.import.project_dir == p.options.project_dir
            };
            let Some(q) = slot.take_if(|q| matches(q)) else {
                return Err(CommandError::Failed(
                    "Import expired. Choose the project again.".into(),
                ));
            };
            (q.import.plan, Some(q.report))
        } else {
            let path = Path::new(&p.file);
            let doc = crate::read_project(path)?;
            (
                plan_import(&doc, path, tx.stage(), &*self.effects, &p.options)?,
                None,
            )
        };
        let t=std::time::Instant::now();
        tx.apply(Op::RestorePrim {
            path: plan.folder.clone(),
            tree: plan.tree,
            index: None,
        })?;
        crate::import::set_project(tx, plan.settings, plan.definitions)?;
        eprintln!("PROBE restore={:?}",t.elapsed());
        if let Some(report) = report {
            let _ = report.send(plan.report.clone());
        }
        Ok(plan.report)
    }
}
