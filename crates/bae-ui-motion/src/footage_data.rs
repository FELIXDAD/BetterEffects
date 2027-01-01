//! File contributions use the same readers at inspection, installation and import.

use std::{io::Read, path::Path};

pub(crate) fn check(kind: &str, path: &Path, bytes: &[u8]) -> Result<(), String> {
    use bae_media::AudioSource as _;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default();
    let valid = match kind {
        "graphic" => return crate::import::svg::check(bytes),
        "tutorial" => return tutorial(path),
        "model" => return bae_render::model::check_glb(bytes),
        "video" => bae_media::portable_movie(bytes),
        "picture" => {
            let png = ext.eq_ignore_ascii_case("png");
            let signature = if png {
                bytes.starts_with(b"\x89PNG\r\n\x1a\n")
            } else {
                bytes.starts_with(b"\xff\xd8\xff")
            };
            signature
                && bae_import::formats()
                    .open(path, &Default::default())
                    .is_ok_and(|mut still| {
                        still
                            .info()
                            .video
                            .as_ref()
                            .is_some_and(|v| v.width.saturating_mul(v.height) <= 64_000_000)
                            && still.decode_cpu(&bae_media::FrameRequest::new(0)).is_ok()
                    })
        }
        "music" | "sound-effect" => {
            let header = if ext.eq_ignore_ascii_case("wav") {
                bytes.starts_with(b"RIFF")
                    && bytes.get(8..12) == Some(b"WAVE")
                    && u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize
                        <= bytes.len() - 8
            } else {
                bytes.starts_with(b"ID3") || matches!(bytes, [0xff, tag, ..] if tag & 0xe0 == 0xe0)
            };
            header
                && bae_media::FileAudio::open(path)
                    .and_then(|mut source| source.read(0, 512))
                    .is_ok_and(|audio| audio.frames() > 0)
        }
        _ => return Err(format!("unsupported data kind {kind}")),
    };
    valid
        .then_some(())
        .ok_or_else(|| format!("invalid {kind} file"))
}

fn tutorial(path: &Path) -> Result<(), String> {
    use bae_model::project::{OpenOptions, open_zip};
    let mut zip = open_zip(std::fs::File::open(path).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    if zip.len() > 4096 {
        return Err("too many exercise files".into());
    }
    let mut names = std::collections::HashSet::new();
    let mut left = 30_000_000u64;
    for i in 0..zip.len() {
        let f = zip.by_index(i).map_err(|e| e.to_string())?;
        let name = f.enclosed_name().ok_or("invalid exercise path")?;
        if f.is_symlink() || !names.insert(name) || f.size() > left {
            return Err("unsafe or oversized exercise entry".into());
        }
        let size = f.size();
        if std::io::copy(&mut f.take(size + 1), &mut std::io::sink()).map_err(|e| e.to_string())?
            != size
        {
            return Err("invalid exercise entry size".into());
        }
        left -= size;
    }
    let project = bae_model::Project::open_with(
        path,
        &OpenOptions {
            load_references: false,
        },
    )
    .map_err(|e| e.to_string())?;
    let items = bae_package::collect::collect(&project.stage, &Default::default());
    if !items.external_projects.is_empty()
        || items
            .assets
            .iter()
            .filter_map(|a| a.file.as_ref())
            .any(|f| {
                !f.original.is_empty()
                    && (!f.is_embedded()
                        || !names.contains(Path::new(f.relative.as_deref().unwrap_or_default())))
            })
    {
        return Err("embed all exercise media and projects".into());
    }
    Ok(())
}

use bae_model::PrimPath;
use bae_ui::{PanelContext, data::Entry, files::ProjectFile, tr};
use std::path::PathBuf;
use std::sync::{Arc, mpsc};

pub(crate) struct Drag(pub Entry);

pub(crate) fn drop_on(
    ui: &egui::Ui,
    cx: &mut PanelContext<'_>,
    folder: impl FnOnce() -> Option<PrimPath>,
    viewer: bool,
    create: bool,
) -> bool {
    use egui::DragAndDrop;
    if !bae_ui::data::has_entries() || !DragAndDrop::has_payload_of_type::<Drag>(ui.ctx()) {
        return false;
    }
    crate::drag_feedback::accept(ui.ctx());
    if crate::drag_feedback::released(ui.ctx())
        && let Some(drag) = DragAndDrop::take_payload::<Drag>(ui.ctx())
        && let Some(entry) = bae_ui::data::installed()
            .iter()
            .find(|e| e.id == drag.0.id && Arc::ptr_eq(&e.payload, &drag.0.payload))
    {
        let comp = if viewer && !create {
            crate::common::session(cx.resources)
                .lock()
                .active_comp
                .clone()
        } else {
            None
        };
        start(cx, entry, folder(), comp, create);
    }
    true
}

type Ready = Result<(PathBuf, bae_import::Probed), String>;

/// Keep the slow share and the media probe off the event thread. Only the
/// dialog that started the copy may issue the import, in the same project.
#[derive(Clone, Debug)]
pub struct Import {
    result: Arc<parking_lot::Mutex<mpsc::Receiver<Ready>>>,
    stage: u64,
    project: Option<PathBuf>,
    name: String,
    defaults: bae_import::ImportDefaults,
    parent: Option<PrimPath>,
    comp: Option<PrimPath>,
    create: bool,
}

fn project(cx: &PanelContext<'_>) -> Option<PathBuf> {
    cx.resources.get::<ProjectFile>().and_then(ProjectFile::get)
}

pub(crate) fn start(
    cx: &mut PanelContext<'_>,
    entry: &Entry,
    parent: Option<PrimPath>,
    comp: Option<PrimPath>,
    create: bool,
) {
    match entry.kind.as_str() {
        "tutorial" => {
            return cx.invoke_with(
                bae_ui::action::ids::NEW_PROJECT,
                serde_json::json!({"template":entry.path}),
            );
        }
        "essential-graphics" => return crate::data::open_graphics(cx, entry),
        "graphic" => {
            crate::import::svg::import(cx, vec![&entry.path], Some(&entry.name), comp.as_ref());
            if create {
                crate::import::open_imported_comp(cx, &crate::common::session(cx.resources));
            }
            return;
        }
        _ => {}
    }
    let path = entry.path.clone();
    import_copy(cx, entry.name.clone(), parent, comp, create, move |dir| {
        bae_package::footage::keep(&path, dir).map_err(|e| e.to_string())
    });
}

pub(crate) fn import_copy(
    cx: &mut PanelContext<'_>,
    name: String,
    parent: Option<PrimPath>,
    comp: Option<PrimPath>,
    create: bool,
    keep: impl FnOnce(&Path) -> Result<PathBuf, String> + Send + 'static,
) {
    let project = project(cx);
    let Some(dir) = project
        .as_deref()
        .map(bae_model::project::folder_of)
        .or_else(|| {
            cx.resources
                .get::<bae_platform::AppDirs>()
                .map(|dirs| dirs.data.as_path())
        })
    else {
        return crate::dialogs::alert(cx, tr("Import File"), tr("File not found.").to_owned());
    };
    let dir = dir.to_owned();
    let (send, receive) = mpsc::channel();
    let defaults = bae_import::ImportDefaults::of(&crate::prefs::current(cx.resources));
    let settings = defaults.clone();
    let task = std::thread::Builder::new()
        .name("bae-import-footage".into())
        .spawn(move || {
            let ready = keep(&dir).map(|copy| {
                let found = bae_import::probe_selected(
                    std::slice::from_ref(&copy),
                    &settings,
                    bae_media::SequenceMode::Single,
                );
                (copy, found)
            });
            let _ = send.send(ready);
            bae_gpu::warm_up::request_redraw();
        });
    if let Err(e) = task {
        return crate::dialogs::file_error(cx, tr("Import File"), e.to_string());
    }
    let dialog = Import {
        result: Arc::new(parking_lot::Mutex::new(receive)),
        stage: cx.stage.instance_id(),
        project,
        name,
        defaults,
        parent,
        comp,
        create,
    };
    crate::dialogs::open(
        cx.resources,
        crate::dialogs::Dialog::ImportData(Box::new(dialog)),
    );
}

impl Import {
    pub(crate) fn ui(&self, ctx: &egui::Context, cx: &mut PanelContext<'_>) -> bool {
        if self.stage != cx.stage.instance_id() || self.project != project(cx) {
            return false;
        }
        let title = tr("Import File");
        match self.result.lock().try_recv() {
            Err(mpsc::TryRecvError::Empty) => {
                return !bae_ui::dialog::busy(
                    ctx,
                    egui::Id::new("market-import"),
                    title,
                    &self.name,
                    true,
                );
            }
            Err(e) => crate::dialogs::file_error(cx, title, e.to_string()),
            Ok(Err(e)) => crate::dialogs::file_error(cx, title, e),
            Ok(Ok((path, mut found))) => {
                for file in &mut found.files {
                    file.name = Some(self.name.clone());
                }
                crate::import::from_extension(
                    cx,
                    path,
                    self.defaults.clone(),
                    found,
                    self.parent.clone(),
                    self.comp.clone(),
                    self.create,
                );
            }
        }
        false
    }
}
