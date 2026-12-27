//! File ▸ Import ▸ After Effects Project…: an `.aep`, read directly, or a
//! project After Effects exported with `bridges/ae/bae-export.jsx` (which
//! brings over more). File ▸ Import ▸ File… and dropped files route both here
//! too, as AE imports a project dropped on it. The `ae.import` command does
//! the import (one undo step); the report of what did not come over is
//! worked out from the same file on a background thread and shown when it is
//! ready, so the UI never waits for it.

use std::path::Path;
use std::sync::mpsc;

use bae_interop_ae::{EntryKind, ImportReport};
use bae_model::{PrimPath, Value};
use bae_ui::PanelContext;
use bae_ui::files::{OpenRequest, SharedFilePicker};
use bae_ui::tr;
use serde_json::json;

use super::Dialog;
pub use bae_host::ae_report::text;

/// The report being worked out (kept with the app's dialogs).
pub(crate) type Pending = mpsc::Receiver<Result<ImportReport, String>>;

/// Asks for the project and imports it.
pub(crate) fn import(cx: &mut PanelContext<'_>) {
    let request = OpenRequest {
        title: tr("Import AE Project").to_owned(),
        filters: vec![
            (
                tr("After Effects Project").to_owned(),
                vec![
                    bae_interop_ae::AEP_EXTENSION.to_owned(),
                    bae_interop_ae::EXTENSION.to_owned(),
                ],
            ),
            (
                tr("BAE Interchange File").to_owned(),
                vec![bae_interop_ae::EXTENSION.to_owned()],
            ),
        ],
        multiple: false,
        folders: false,
    };
    if let Some(file) = SharedFilePicker::open(cx.resources, &request)
        .into_iter()
        .next()
    {
        import_path(cx, &file);
    }
}

/// Imports the AE project at `file` (see [`bae_interop_ae::is_project_file`]).
pub(crate) fn import_path(cx: &mut PanelContext<'_>, file: &Path) {
    let file = file.to_owned();
    // Footage paths are also written relative to the saved project.
    let project_dir = cx
        .resources
        .get::<bae_ui::files::ProjectFile>()
        .and_then(|f| f.get())
        .and_then(|loc| {
            let packaged = loc
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("baez"));
            if packaged {
                loc.parent().map(std::path::Path::to_owned)
            } else {
                Some(loc)
            }
        });
    let mut params = json!({ "file": file });
    if let Some(dir) = &project_dir {
        params["project_dir"] = json!(dir);
    }
    cx.invoke_with("ae.import", params);

    // The report, off the UI thread.
    let project = PrimPath::new("/project").expect("valid");
    let of_project = |a: &&str| {
        let v = cx.stage.prim(&project)?.value(a)?.clone();
        Some(((*a).to_owned(), v))
    };
    // (An empty one takes the AE project's.)
    let settings: Option<Vec<(String, Value)>> = (!bae_interop_ae::is_empty_project(cx.stage))
        .then(|| {
            let compared = bae_interop_ae::COMPARED_SETTINGS.iter();
            compared.filter_map(of_project).collect()
        });
    let defs = crate::effects::registries(cx.resources).map(|r| r.defs);
    let (tx, rx) = mpsc::channel();
    let dialogs = super::shared(cx.resources);
    dialogs.lock().ae_report = Some(rx);
    let spawned = std::thread::Builder::new()
        .name("bae-ae-import-report".into())
        .spawn(move || {
            let lookup = |m: &str| {
                defs.as_ref()?
                    .snapshot()
                    .iter()
                    .find(|e| e.item().match_name == m)
                    .map(|e| (**e.item()).clone())
            };
            let report = bae_interop_ae::preview_import(&file, &lookup, settings.as_deref())
                .map_err(|e| e.to_string());
            let _ = tx.send(report);
            bae_gpu::warm_up::request_redraw();
        });
    if spawned.is_err() {
        dialogs.lock().ae_report = None;
    }
}

/// How many missing effects AE names before "…" ("等").
const NAMED_EFFECTS: usize = 5;

/// AE's warnings when a project opens with footage or effects missing
/// (`$$$/AE/Egg/Dialog/Progress/ProjectLoad/…`, `$$$/AE/BEE/LStr/0273–0290`).
fn open_warnings(report: &ImportReport) -> Option<String> {
    let files: Vec<&str> = report
        .of(EntryKind::Footage)
        .map(|e| e.what.as_str())
        .collect();
    let mut effects: Vec<&str> = Vec::new();
    for e in report.of(EntryKind::Effect) {
        if !effects.contains(&e.what.as_str()) {
            effects.push(&e.what);
        }
    }
    if files.is_empty() && effects.is_empty() {
        return None;
    }
    let mut lines = vec![tr(super::missing_footage::WARNINGS).to_owned()];
    if !files.is_empty() {
        lines.push(super::missing_footage::text(&files));
    }
    if !effects.is_empty() {
        let key = match (effects.len(), effects.len() > NAMED_EFFECTS) {
            (1, _) => {
                "This project contains {n} reference to a missing effect. Please install the following effect to restore this reference. ({names})"
            }
            (_, false) => {
                "This project contains {n} references to missing effects. Please install the following effects to restore these references. ({names})"
            }
            (_, true) => {
                "This project contains {n} references to missing effects. Please install the following effects to restore these references. ({names}, …)"
            }
        };
        let names: Vec<&str> = effects.iter().take(NAMED_EFFECTS).copied().collect();
        lines.push(
            tr(key)
                .replace("{n}", &effects.len().to_string())
                .replace("{names}", &names.join(", ")),
        );
    }
    Some(lines.join("\n\n"))
}

impl super::SharedDialogs {
    /// After File ▸ Open Project read an After Effects project: AE's
    /// warnings about missing footage and effects, then the report of what
    /// did not map, when there is any (missing fonts come from the font check
    /// every opened project gets).
    pub fn ae_project_opened(&self, report: ImportReport) {
        let mut d = self.lock();
        if d.open.is_none()
            && let Some(message) = open_warnings(&report)
        {
            d.open = Some(Dialog::Alert {
                title: tr("Open Project").to_owned(),
                message,
            });
        }
        let more = [EntryKind::Property, EntryKind::Export, EntryKind::Setting]
            .into_iter()
            .any(|k| report.of(k).next().is_some());
        if more {
            let (tx, rx) = mpsc::channel();
            let _ = tx.send(Ok(report));
            d.ae_report = Some(rx);
        }
    }
}

/// The report dialog once the report is ready (the dialogs check every frame).
pub(super) fn ready(pending: &mut Option<Pending>) -> Option<Dialog> {
    let result = pending.as_ref()?.try_recv();
    match result {
        Ok(report) => {
            pending.take();
            Some(match report {
                Ok(report) => Dialog::AeImportReport(Box::new(report)),
                Err(message) => Dialog::Alert {
                    title: tr("Import AE Project").to_owned(),
                    message,
                },
            })
        }
        Err(mpsc::TryRecvError::Empty) => None,
        Err(mpsc::TryRecvError::Disconnected) => {
            pending.take();
            None
        }
    }
}

/// Draws the report; returns whether it stays open.
pub(super) fn ui(ctx: &egui::Context, report: &ImportReport) -> bool {
    use bae_ui::dialog::{self, Outcome};
    let id = egui::Id::new("bae-ui-motion.ae-import-report");
    let body = text(report);
    let title = if report.folder.is_root() {
        "Open Project"
    } else {
        "Import AE Project"
    };
    let shown = dialog::window(ctx, id, tr(title), |ui| {
        ui.set_max_width(560.0);
        egui::ScrollArea::vertical()
            .max_height((ctx.content_rect().height() - 140.0).clamp(80.0, 480.0))
            .show(ui, |ui| ui.label(&body));
        ui.add_space(8.0);
        let mut ok = false;
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), 24.0),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                let b = egui::Button::new(tr("OK")).min_size(egui::vec2(72.0, 22.0));
                ok = ui.add(b).clicked();
                if !report.is_clean() {
                    let copy = egui::Button::new(tr("Copy")).min_size(egui::vec2(72.0, 22.0));
                    if ui.add(copy).clicked() {
                        ui.ctx().copy_text(body.clone());
                    }
                }
            },
        );
        // Enter and Esc both close it.
        ok || dialog::keys(ui.ctx(), true) != Outcome::None
    });
    match shown {
        Some(done) => !done,
        None => !dialog::closed_by_title_bar(ctx, id),
    }
}

/// Chinese strings (AE's Simplified Chinese terms).
pub(crate) const ZH: &[(&str, &str)] = &[
    ("Import AE Project", "导入 AE 工程"),
    ("Open Project", "打开项目"),
    (
        "This project contains {n} reference to a missing effect. Please install the following effect to restore this reference. ({names})",
        "此项目包含 {n} 个丢失效果的参考。请安装以下效果以恢复此参考。({names})",
    ),
    (
        "This project contains {n} references to missing effects. Please install the following effects to restore these references. ({names})",
        "此项目包含 {n} 个丢失效果的参考。请安装以下效果以恢复这些参考。({names})",
    ),
    (
        "This project contains {n} references to missing effects. Please install the following effects to restore these references. ({names}, …)",
        "此项目包含 {n} 个丢失效果的参考。请安装以下效果以恢复这些参考。（{names} 等）",
    ),
    ("BAE Interchange File", "BAE 交换文件"),
    ("After Effects Project", "After Effects 项目"),
];

#[test]
fn open_project_resolves_an_installed_effect_before_the_scan_finishes() {
    use crate::effects::EffectRegistries;
    use bae_app::{Owner, PendingRegistrations, Resources};
    use bae_render::effect::registry_id;

    let mut resources = Resources::default();
    let effects = EffectRegistries {
        defs: Default::default(),
        infos: Default::default(),
    };
    let (pending, scanner) = PendingRegistrations::start();
    resources.insert(pending);
    resources.insert(effects.clone());
    let lookup = crate::ae_effect_lookup(&resources);
    let name = "Example Plug-in";
    let read: Box<dyn FnOnce() + Send> = Box::new(move || {
        assert!(lookup("Missing").is_none());
        assert_eq!(lookup(name).unwrap().match_name, name);
    });
    let register = move || {
        let def =
            serde_json::from_value(json!({"match_name": name, "name": name, "params":[]})).unwrap();
        effects
            .defs
            .register(Owner::plugin("test"), registry_id(name).into_owned(), def)
            .unwrap();
    };
    // The reader runs while the normal scan is still on its first file.
    scanner.run([
        (vec!["Unrelated".into()], read),
        (vec![name.into()], Box::new(register)),
    ]);
}
