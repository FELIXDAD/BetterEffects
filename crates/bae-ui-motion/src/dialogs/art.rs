//! The import dialog of an Illustrator or PDF file with layers (AE's): footage, whole or one
//! layer of it, or a composition of its layers.
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use bae_model::PrimPath;
use bae_motion::art_import::ArtDocument;
use bae_motion::photoshop::ImportKind;
use bae_ui::{
    PanelContext,
    dialog::{self, Outcome},
    tr,
};

use crate::import::ImportDefaults;

#[derive(Clone, Debug)]
pub struct ArtDialog {
    path: PathBuf,
    parent: Option<PrimPath>,
    comp: Option<PrimPath>,
    folder: Option<String>,
    defaults: ImportDefaults,
    kind: ImportKind,
    /// The footage item that gives way to a composition of the file's layers.
    replace: Option<PrimPath>,
    loaded: Option<Arc<OnceLock<Result<ArtDocument, String>>>>,
    /// Footage is one layer of the file.
    single: bool,
    /// Which, from the top.
    layer: usize,
    own_size: bool,
}

impl ArtDialog {
    pub(crate) fn new(
        path: PathBuf,
        parent: Option<PrimPath>,
        comp: Option<PrimPath>,
        folder: Option<String>,
        defaults: ImportDefaults,
        kind: ImportKind,
    ) -> Self {
        Self {
            path,
            parent,
            comp,
            folder,
            defaults,
            kind,
            replace: None,
            loaded: None,
            single: false,
            layer: 0,
            own_size: true,
        }
    }

    /// Replace Footage ▸ With Layered Comp, as of a Photoshop file.
    pub(crate) fn replace_with_comp(&mut self, item: PrimPath) {
        self.kind = ImportKind::RetainSize;
        self.replace = Some(item);
    }

    /// Whether it stays open.
    pub(crate) fn ui(&mut self, ctx: &egui::Context, cx: &mut PanelContext<'_>) -> bool {
        let path = self.path.clone();
        let slot = self.loaded.get_or_insert_with(|| read(path, ctx)).clone();
        let id = egui::Id::new("motion.art.import");
        let title = tr("Import Illustrator File");
        let Some(result) = slot.get() else {
            return dialog::window(ctx, id, title, |ui| {
                ui.spinner();
                ui.label(tr("Reading layers..."));
                dialog::buttons(ui, false)
            }) != Some(Outcome::Cancel)
                && !dialog::closed_by_title_bar(ctx, id);
        };
        let document = match result {
            Ok(document) => document,
            Err(e) => {
                super::alert(cx, title, format!("{}\n{e}", self.path.display()));
                return false;
            }
        };
        if self.replace.is_some() {
            if document.layers.is_empty() {
                let file = self.path.display();
                let text = format!("{file}\n{}", tr("The file has no layers."));
                super::alert(cx, tr("Replace Footage File"), text);
            } else {
                self.commit(cx, document);
            }
            return false;
        }
        let title = self.path.file_name().unwrap_or_default();
        let title = title.to_string_lossy().into_owned();
        // As in Illustrator's panel, the uppermost first.
        let names: Vec<&str> = (document.layers.iter().rev())
            .map(|l| l.name.as_str())
            .collect();
        let outcome = dialog::window(ctx, id, &title, |ui| {
            egui::ComboBox::from_label(tr("Import Kind"))
                .selected_text(tr(super::photoshop::label(self.kind)))
                .show_ui(ui, |ui| {
                    for kind in [
                        ImportKind::Footage,
                        ImportKind::Composition,
                        ImportKind::RetainSize,
                    ] {
                        let label = tr(super::photoshop::label(kind));
                        ui.selectable_value(&mut self.kind, kind, label);
                    }
                });
            if self.kind == ImportKind::Footage {
                self.footage_ui(ui, &names);
            }
            dialog::buttons(ui, true)
        });
        if dialog::closed_by_title_bar(ctx, id) || outcome == Some(Outcome::Cancel) {
            return false;
        }
        if outcome == Some(Outcome::Ok) {
            self.commit(cx, document);
            return false;
        }
        true
    }

    fn footage_ui(&mut self, ui: &mut egui::Ui, names: &[&str]) {
        use bae_ui::widgets::radio_value;
        radio_value(ui, &mut self.single, false, tr("Merged Layers"));
        ui.add_enabled_ui(!names.is_empty(), |ui| {
            radio_value(ui, &mut self.single, true, tr("Choose Layer"));
        });
        if !self.single {
            return;
        }
        egui::ComboBox::from_label(tr("Layer"))
            .selected_text(names.get(self.layer).copied().unwrap_or_default())
            .show_ui(ui, |ui| {
                for (i, name) in names.iter().enumerate() {
                    ui.push_id(i, |ui| ui.selectable_value(&mut self.layer, i, *name));
                }
            });
        ui.label(tr("Footage Dimensions"));
        radio_value(ui, &mut self.own_size, true, tr("Layer Size"));
        radio_value(ui, &mut self.own_size, false, tr("Document Size"));
    }

    fn commit(&self, cx: &mut PanelContext<'_>, document: &ArtDocument) {
        let prefs = crate::prefs::current(cx.resources);
        let from_below = (document.layers.len()).checked_sub(self.layer + 1);
        let layer = from_below.filter(|_| self.kind == ImportKind::Footage && self.single);
        cx.invoke_with(
            "item.import_art",
            serde_json::json!({
                "file": self.path, "document": document, "kind": self.kind,
                "layer": layer, "own_size": self.own_size,
                "parent": self.parent, "comp": self.comp, "folder": self.folder,
                "replace": self.replace,
                "folder_label": prefs.int("labels.label_default_folder"),
                "fps": self.defaults.sequence_fps, "duration": self.defaults.still_duration,
                "label": self.defaults.labels.map(|labels| labels[0]),
            }),
        );
    }
}

/// Reads the layers in the background.
fn read(path: PathBuf, ctx: &egui::Context) -> Arc<OnceLock<Result<ArtDocument, String>>> {
    let slot = Arc::new(OnceLock::new());
    let (result, redraw) = (slot.clone(), ctx.clone());
    let read = move || {
        let _ = result.set(bae_import::read_layers(&path));
        redraw.request_repaint();
    };
    let thread = std::thread::Builder::new().name("art-import".into());
    if let Err(e) = thread.spawn(read) {
        let _ = slot.set(Err(e.to_string()));
    }
    slot
}

/// Whether the file at `path`, of these layers, is asked about when it is imported: with one
/// layer or none there is nothing to choose.
pub(crate) fn asks(path: &Path, layers: Option<&Vec<String>>) -> bool {
    bae_import::is_vector(path) && layers.is_some_and(|names| names.len() > 1)
}

pub(crate) const ZH: &[(&str, &str)] = &[
    ("Import Illustrator File", "导入 Illustrator 文件"),
    ("Footage Dimensions", "素材尺寸"),
    ("Layer Size", "图层大小"),
    ("Document Size", "文档大小"),
];
