//! Local diagnostics for failed imports, project operations and renders.
//! A request is handled outside the render queue lock and never dismisses an alert.
use bae_app::Resources;
use bae_platform::{AppDirs, logging};
use bae_ui::files::{SaveRequest, SharedFilePicker};
use bae_ui::{dialog, tr};
use egui::cache::{ComputerMut, FrameCache};
use egui::{Context, Id, Ui};
use parking_lot::Mutex;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

mod privacy;

#[derive(Clone)]
enum Status {
    Busy,
    Ready(Arc<Snapshot>),
    Done(String, f64),
}

// Drop the anonymous snapshot when the alert disappears, even if the user
// closes it without choosing Save or Cancel. A late worker owns only its own slot.
type Slot = Arc<Mutex<Option<Status>>>;
#[derive(Default)]
struct Reviews;
impl ComputerMut<Id, Slot> for Reviews {
    fn compute(&mut self, _: Id) -> Slot {
        Slot::default()
    }
}

enum Action {
    Prepare(String, Option<PathBuf>),
    Save(Arc<Snapshot>),
    Folder,
}

/// A click, deferred until the panel has released any locks.
pub struct LogRequest {
    slot: Slot,
    action: Action,
}

/// Keep the review in the original alert so no second modal can swallow its keys.
pub fn buttons(ui: &mut Ui, message: &str, render: Option<&Path>) -> Option<LogRequest> {
    let id = ui.id().with(("failure-log", message, render));
    let slot = ui.memory_mut(|m| {
        m.caches
            .cache::<FrameCache<Slot, Reviews>>()
            .get(id)
            .clone()
    });
    let status = slot.lock().clone();
    let mut action = None;
    if let Some(Status::Ready(report)) = &status {
        ui.small(report.summary());
    }
    ui.horizontal_wrapped(|ui| {
        match &status {
            Some(Status::Ready(report)) => {
                if dialog::button(ui, tr("Save Log As..."), 0.0).clicked() {
                    action = Some(Action::Save(report.clone()));
                }
                if dialog::button(ui, tr("Cancel"), 0.0).clicked() {
                    *slot.lock() = None;
                }
            }
            Some(Status::Busy) => {
                ui.spinner();
            }
            _ => {
                if dialog::button(ui, tr("Export Log..."), 0.0)
                    .on_hover_text(tr("Review the files and sizes before saving a local copy. Check the log before sharing."))
                    .clicked()
                {
                    action = Some(Action::Prepare(message.to_owned(), render.map(Path::to_owned)));
                }
            }
        }
        if dialog::button(ui, tr("Open Log Folder"), 0.0).clicked() {
            action = Some(Action::Folder);
        }
    });
    if let Some(Status::Done(text, until)) = status
        && ui.input(|i| i.time) < until
    {
        ui.small(text);
    }
    Some(LogRequest {
        slot,
        action: action?,
    })
}

fn show(ctx: &Context, slot: &Slot, status: Status) {
    *slot.lock() = Some(status);
    ctx.request_repaint();
}

fn finish(ctx: &Context, slot: &Slot, result: io::Result<Option<Snapshot>>) {
    let text = match result {
        Ok(Some(report)) => return show(ctx, slot, Status::Ready(Arc::new(report))),
        Ok(None) => tr("Log exported.").to_owned(),
        Err(e) => tr("Could not export the log: {error}").replace("{error}", &e.to_string()),
    };
    show(ctx, slot, Status::Done(text, ctx.input(|i| i.time) + 8.0));
}

impl LogRequest {
    /// Open the log location, prepare a review or save the reviewed copy.
    pub fn run(self, ctx: &Context, resources: &Resources) {
        let slot = &self.slot;
        let job: Box<dyn FnOnce() -> io::Result<Option<Snapshot>> + Send> = match self.action {
            Action::Folder => {
                let dir = logging::current_log_file()
                    .and_then(|p| p.parent().map(Path::to_owned))
                    .or_else(|| resources.get::<AppDirs>().map(|d| d.logs.clone()));
                if let Some(dir) = dir.filter(|p| p.is_dir()) {
                    bae_platform::open(&dir);
                } else {
                    show(
                        ctx,
                        slot,
                        Status::Done(
                            tr("Log folder not found.").to_owned(),
                            ctx.input(|i| i.time) + 8.0,
                        ),
                    );
                }
                return;
            }
            Action::Prepare(message, render) => Box::new(move || {
                logging::flush();
                Snapshot::prepare(&message, logging::current_log_file(), render).map(Some)
            }),
            Action::Save(report) => {
                let request = SaveRequest {
                    title: tr("Export Log...").to_owned(),
                    filters: vec![(tr("Log file").to_owned(), vec!["log".to_owned()])],
                    directory: None,
                    file_name: "BAE-diagnostics.log".to_owned(),
                };
                let Some(path) = SharedFilePicker::save(resources, &request) else {
                    return;
                };
                Box::new(move || report.save(&path).map(|()| None))
            }
        };
        show(ctx, slot, Status::Busy);
        let worker = ctx.clone();
        let pending = slot.clone();
        if let Err(e) = std::thread::Builder::new()
            .name("bae-export-log".into())
            .spawn(move || finish(&worker, &pending, job()))
        {
            finish(ctx, slot, Err(e));
        }
    }
}

/// Spool only sanitized text to an anonymous file. Even if the live log grows
/// while the picker is open, the user saves exactly the sizes they reviewed.
struct Snapshot {
    file: File,
    sources: [Option<PathBuf>; 2],
    sizes: [Option<u64>; 3],
}

impl Snapshot {
    fn prepare(
        message: &str,
        session: Option<PathBuf>,
        render: Option<PathBuf>,
    ) -> io::Result<Self> {
        let mut file = tempfile::tempfile()?;
        let sources = [render, session];
        let mut out = BufWriter::new(&mut file);
        let header = format!("{}\n\n{message}\n", bae_platform::version_line());
        privacy::copy(header.as_bytes(), &mut out)?;
        let mut previous = out.stream_position()?;
        let mut sizes = [Some(previous), None, None];
        for (i, (label, source)) in ["Render", "Session"].into_iter().zip(&sources).enumerate() {
            let Some(source) = source else { continue };
            let Ok(input) = File::open(source) else {
                continue;
            };
            let metadata = input.metadata()?;
            if !metadata.is_file() {
                continue;
            }
            writeln!(out, "\n[{label}]")?;
            privacy::copy(BufReader::new(input.take(metadata.len())), &mut out)?;
            let end = out.stream_position()?;
            sizes[i + 1] = Some(end - previous);
            previous = end;
        }
        out.flush()?;
        drop(out);
        Ok(Self {
            file,
            sources,
            sizes,
        })
    }

    fn summary(&self) -> String {
        let mut items = Vec::new();
        for (i, label) in ["Error details", "Render log", "Session log"]
            .iter()
            .enumerate()
        {
            if let Some(size) = self.sizes[i] {
                items.push(format!("{} ({} B)", tr(label), size));
            } else if i == 2 || self.sources[0].is_some() {
                items.push(format!("{} ({})", tr(label), tr("Unavailable")));
            }
        }
        format!("{}  {}", tr("Export contents"), items.join(" · "))
    }

    fn save(&self, path: &Path) -> io::Result<()> {
        let target = path.canonicalize().ok();
        for source in self.sources.iter().flatten() {
            if path == source || (target.is_some() && target == source.canonicalize().ok()) {
                return Err(io::Error::other(tr(
                    "Choose a file other than the original log.",
                )));
            }
        }
        let mut out = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
        let mut input = &self.file;
        input.rewind()?;
        io::copy(&mut input, &mut out)?;
        out.flush()?;
        out.persist(path).map_err(|e| e.error)?;
        Ok(())
    }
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
        let report =
            Snapshot::prepare("无法写入", Some(session.clone()), Some(render.clone())).unwrap();
        let export = |to: &Path| report.save(to);
        export(&out).unwrap();
        assert_eq!(
            fs::metadata(&out).unwrap().len(),
            report.sizes.iter().flatten().sum::<u64>()
        );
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
    fn review_and_save_use_the_same_redacted_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let render = dir.path().join("render.log");
        let session = dir.path().join("session.log");
        let destination = dir.path().join("copy.log");
        fs::write(&session, "/Users/somebody/Documents/file.aep\n").unwrap();
        fs::write(&render, r"D:\Work\private\frame.png").unwrap();
        let report = Snapshot::prepare(
            r"C:\Users\RUNNER User\Desktop\input.mov",
            Some(session.clone()),
            Some(render.clone()),
        )
        .unwrap();
        let summary = report.summary();
        for n in report.sizes.into_iter().flatten() {
            assert!(summary.contains(&format!("{n} B")));
        }
        fs::write(&session, "new unreviewed line").unwrap();
        report.save(&destination).unwrap();
        let copy = fs::read_to_string(destination).unwrap();
        assert!(copy.contains("~/Desktop/input.mov"));
        assert!(copy.contains("~/Documents/file.aep"));
        assert!(copy.contains("frame.png"));
        for omitted in ["RUNNER User", "private", "somebody", "unreviewed"] {
            assert!(!copy.contains(omitted));
        }
        assert_eq!(
            fs::read_to_string(render).unwrap(),
            r"D:\Work\private\frame.png"
        );
        assert_eq!(fs::read_to_string(session).unwrap(), "new unreviewed line");
    }

    #[test]
    fn without_file_logging_the_error_is_still_exportable() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("diagnostics.log");
        let report = Snapshot::prepare("bad file", None, None).unwrap();
        report.save(&out).unwrap();
        assert!(fs::read_to_string(&out).unwrap().contains("bad file"));
        assert!(report.save(dir.path()).is_err());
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
        assert!(!asked.load(Ordering::Relaxed));
        let mut save = None;
        for _ in 0..100 {
            if let Some(p) = frame(vec![])
                .iter()
                .find_map(|s| label(&s.shape, tr("Save Log As...")))
            {
                save = Some(p);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        save.expect("review before choosing a destination");
        let pos = frame(vec![])
            .iter()
            .find_map(|s| label(&s.shape, tr("Save Log As...")))
            .unwrap();
        let press = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(vec![egui::Event::PointerMoved(pos), press(true)]);
        frame(vec![press(false)]);
        assert!(asked.load(Ordering::Relaxed));
        assert!(
            frame(vec![])
                .iter()
                .any(|s| label(&s.shape, tr("Open Log Folder")).is_some())
        );
    }
}
