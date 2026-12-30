//! Local diagnostics for failed imports, project operations and renders.
//! A request is handled outside the render queue lock and never dismisses an alert.
use bae_app::Resources;
use bae_platform::{AppDirs, logging};
use bae_ui::files::{SaveRequest, SharedFilePicker};
use bae_ui::{dialog, tr};
use egui::{Context, Id, Ui};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

#[derive(Clone)]
enum Status {
    Saving,
    Done(String, f64),
}

/// A click, deferred until the panel has released any locks.
pub struct LogRequest {
    id: Id,
    export: bool,
    message: String,
    render: Option<PathBuf>,
}

/// Export a copy or open the logs folder without closing the alert.
pub fn buttons(ui: &mut Ui, message: &str, render: Option<&Path>) -> Option<LogRequest> {
    let id = ui.id().with(("failure-log", message));
    let status = ui.data(|d| d.get_temp::<Status>(id));
    let mut export = None;
    ui.horizontal_wrapped(|ui| {
        ui.add_enabled_ui(!matches!(status, Some(Status::Saving)), |ui| {
            if dialog::button(ui, tr("Export Log..."), 0.0)
                .on_hover_text(tr("Saves a local copy with the error and session log. Check file paths before sharing."))
                .clicked()
            {
                export = Some(true);
            }
        });
        if dialog::button(ui, tr("Open Log Folder"), 0.0).clicked() {
            export = Some(false);
        }
    });
    match status {
        Some(Status::Saving) => {
            ui.spinner();
        }
        Some(Status::Done(text, until)) if ui.input(|i| i.time) < until => {
            ui.label(egui::RichText::new(text).small());
        }
        _ => {}
    }
    Some(LogRequest {
        id,
        export: export?,
        message: message.to_owned(),
        render: render.map(Path::to_owned),
    })
}

fn finish(ctx: &Context, id: Id, result: io::Result<bool>) {
    let text = match result {
        Ok(true) => tr("Log exported.").to_owned(),
        Ok(false) => tr("No session log was available. Saved the error details.").to_owned(),
        Err(e) => tr("Could not export the log: {error}").replace("{error}", &e.to_string()),
    };
    let until = ctx.input(|i| i.time) + 8.0;
    ctx.data_mut(|d| d.insert_temp(id, Status::Done(text, until)));
    ctx.request_repaint();
}

impl LogRequest {
    /// Open the log location, or let the user choose a local file. Nothing is uploaded.
    pub fn run(self, ctx: &Context, resources: &Resources) {
        let id = self.id;
        if !self.export {
            let dir = logging::current_log_file()
                .and_then(|p| p.parent().map(Path::to_owned))
                .or_else(|| resources.get::<AppDirs>().map(|d| d.logs.clone()));
            if let Some(dir) = dir.filter(|p| p.is_dir()) {
                bae_platform::open(&dir);
            } else {
                let until = ctx.input(|i| i.time) + 8.0;
                ctx.data_mut(|d| {
                    d.insert_temp(
                        id,
                        Status::Done(tr("Log folder not found.").to_owned(), until),
                    )
                });
            }
            return;
        }
        let request = SaveRequest {
            title: tr("Export Log...").to_owned(),
            filters: vec![(tr("Log file").to_owned(), vec!["log".to_owned()])],
            directory: None,
            file_name: "BAE-diagnostics.log".to_owned(),
        };
        let Some(path) = SharedFilePicker::save(resources, &request) else {
            return;
        };
        ctx.data_mut(|d| d.insert_temp(id, Status::Saving));
        let worker = ctx.clone();
        if let Err(e) = std::thread::Builder::new()
            .name("bae-export-log".into())
            .spawn(move || {
                logging::flush();
                let result = save(
                    &path,
                    &self.message,
                    logging::current_log_file().as_deref(),
                    self.render.as_deref(),
                );
                finish(&worker, id, result);
            })
        {
            finish(ctx, id, Err(e));
        }
    }
}

/// Include the exact alert even when the failed operation never reached tracing.
/// Only replace the destination once the entire snapshot has been written.
fn save(
    path: &Path,
    message: &str,
    session: Option<&Path>,
    render: Option<&Path>,
) -> io::Result<bool> {
    let target = path.canonicalize().ok();
    let mut out = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
    writeln!(out, "{}\n\n{message}", bae_platform::version_line())?;
    let mut have_session = false;
    for (label, source) in [("Render", render), ("Session", session)] {
        let Some(source) = source else { continue };
        if path == source || (target.is_some() && target == source.canonicalize().ok()) {
            return Err(io::Error::other(tr(
                "Choose a file other than the original log.",
            )));
        }
        let file = match File::open(source) {
            Ok(file) => file,
            Err(e) => {
                writeln!(out, "\n[{label}] {e}")?;
                continue;
            }
        };
        let metadata = file.metadata()?;
        if !metadata.is_file() {
            continue;
        }
        writeln!(out, "\n[{label}]")?;
        io::copy(&mut file.take(metadata.len()), &mut out)?;
        have_session |= Some(source) == session;
    }
    out.flush()?;
    out.persist(path).map_err(|e| e.error)?;
    Ok(have_session)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn log_snapshot_includes_the_failure_and_both_logs_without_editing_either() {
        let dir = tempfile::tempdir().unwrap();
        let session = dir.path().join("session.log");
        let render = dir.path().join("render.log");
        let out = dir.path().join("诊断.log");
        fs::write(&session, "a session line").unwrap();
        fs::write(&render, "encoder: disk full").unwrap();
        fs::write(&out, "old report").unwrap();
        let export = |to: &Path| save(to, "无法写入", Some(&session), Some(&render));
        assert!(export(&out).unwrap());
        let text = fs::read_to_string(&out).unwrap();
        for part in [
            bae_platform::version_line().as_str(),
            "无法写入",
            "a session line",
            "encoder: disk full",
        ] {
            assert!(text.contains(part));
        }
        assert!(!text.contains("old report"));
        assert!(export(&session).is_err());
        assert!(export(&render).is_err());
        assert_eq!(fs::read_to_string(session).unwrap(), "a session line");
        assert_eq!(fs::read_to_string(render).unwrap(), "encoder: disk full");
    }

    #[test]
    fn without_file_logging_the_error_is_still_exportable() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("diagnostics.log");
        assert!(!save(&out, "bad file", None, None).unwrap());
        assert!(fs::read_to_string(&out).unwrap().contains("bad file"));
        assert!(save(dir.path(), "bad file", None, None).is_err());
    }

    #[test]
    fn canceling_export_keeps_the_alert_and_the_folder_button_available() {
        use bae_ui::files::{FilePicker, OpenRequest};
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };
        struct Cancel(Arc<AtomicBool>);
        impl FilePicker for Cancel {
            fn open(&self, _: &OpenRequest) -> Vec<PathBuf> {
                unreachable!()
            }
            fn save(&self, request: &SaveRequest) -> Option<PathBuf> {
                assert!(request.file_name.ends_with(".log"));
                self.0.store(true, Ordering::Relaxed);
                None
            }
        }
        fn label(shape: &egui::Shape, text: &str) -> Option<egui::Pos2> {
            match shape {
                egui::Shape::Text(t) if t.galley.text() == text => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                egui::Shape::Vec(items) => items.iter().find_map(|s| label(s, text)),
                _ => None,
            }
        }
        let ctx = Context::default();
        let mut resources = Resources::new();
        let asked = Arc::new(AtomicBool::new(false));
        resources.insert(SharedFilePicker::new(Cancel(asked.clone())));
        let frame = |events| {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(640.0, 480.0),
                )),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                assert!(super::super::alert_ui(
                    ui.ctx(),
                    "Import",
                    "bad file",
                    Some(&resources)
                ));
            });
            out.textures_delta.clear();
            out.shapes
        };
        for _ in 0..3 {
            frame(vec![]);
        }
        let shapes = frame(vec![]);
        let pos = shapes
            .iter()
            .find_map(|s| label(&s.shape, tr("Export Log...")))
            .unwrap();
        let click = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(vec![egui::Event::PointerMoved(pos), click(true)]);
        frame(vec![click(false)]);
        assert!(asked.load(Ordering::Relaxed));
        assert!(
            frame(vec![])
                .iter()
                .any(|s| label(&s.shape, tr("Open Log Folder")).is_some())
        );
    }
}
