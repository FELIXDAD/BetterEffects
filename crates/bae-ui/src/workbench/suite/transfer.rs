//! Cross-workspace actions keep the project path, including any subtree selected.
use super::*;
use egui::{Event, Id, LayerId, Order, Stroke, StrokeKind};

const DETAILS: &str = "suite.drop.details";
const ROW: &str = "suite.copy.row";

/// Panels can supply precise timeline times and viewer coordinates.
pub fn file_target(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(Id::new(DETAILS)) == Some(true))
}

pub fn target_details(ctx: &Context, details: serde_json::Value) {
    ctx.data_mut(|d| d.insert_temp(Id::new(DETAILS), details));
}

/// A Layers or Artboards panel can have its own selection distinct from the canvas.
pub fn select_for_copy(ctx: &Context, path: PrimPath) {
    ctx.data_mut(|d| d.insert_temp(Id::new(ROW), path));
}

/// A document change invalidates a row chosen before the dialog opened.
pub fn clear_copy_row(ctx: &Context) {
    ctx.data_mut(|d| d.remove::<PrimPath>(Id::new(ROW)));
}

pub(in crate::workbench) fn take(ctx: &Context) -> Vec<PathBuf> {
    let mut files = Vec::new();
    ctx.input_mut(|i| {
        i.raw.dropped_files.retain(|f| {
            let path = f.path();
            let known = path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                ["psd", "psb", "ai", "svg", "pdf", "png"]
                    .iter()
                    .any(|k| e.eq_ignore_ascii_case(k))
            });
            if known {
                files.push(path.to_owned());
            }
            !known
        });
    });
    if !files.is_empty() {
        ctx.data_mut(|d| d.insert_temp(Id::new(DETAILS), true));
    }
    files
}

fn target(panel: &str) -> Option<&'static str> {
    match panel {
        "composition" | "timeline" => Some("composition"),
        "edit_program" | "edit_timeline" | "grade.clips" => Some("edit"),
        "edit_source" => Some("monitor"),
        "canvas" | "ps.canvas" | "ai.layers" | "ps.layers" | "ai.artboards" => Some("document"),
        "project" | "edit_project" | "grade.pool" | "blend.objects" => Some("project"),
        _ => None,
    }
}

impl Workbench {
    pub(in crate::workbench) fn dropped(
        &mut self,
        ctx: &Context,
        cx: &WorkbenchContext<'_>,
        files: Vec<PathBuf>,
    ) {
        let carrying = egui::DragAndDrop::has_payload_of_type::<crate::drag::ItemDrag>(ctx);
        if !carrying && files.is_empty() && ctx.input(|i| i.raw.hovered_files.is_empty()) {
            return;
        }
        let Some(suite) = cx.resources.get::<Suite>() else {
            return;
        };
        let hit = ctx.pointer_latest_pos().and_then(|pos| {
            self.dock
                .suite_paint
                .as_ref()?
                .iter()
                .find(|f| f.rect.contains(pos))
        });
        let destination = hit.and_then(|f| target(f.panel.kind()));
        if carrying {
            if destination != Some("composition")
                || self.craft().and_then(|c| c.selection().open).is_some()
            {
                return;
            }
            let Some(items) = egui::DragAndDrop::payload::<crate::drag::ItemDrag>(ctx) else {
                return;
            };
            if !items.0.iter().all(|p| {
                cx.stage
                    .prim(p)
                    .is_some_and(|v| bae_model::document::is_still(&v))
            }) {
                return;
            }
            crate::drag::accept(ctx);
            if ctx.input(|i| i.pointer.primary_released()) {
                let sources: Vec<_> = items.0.iter().map(|p| json!({"existing":p})).collect();
                let params = json!({"target":"composition","sources":sources});
                self.requests
                    .invocations
                    .push(Invocation::with_params("suite.place", params));
                egui::DragAndDrop::clear_payload(ctx);
            }
        }
        if let Some(frame) = hit
            && destination.is_some()
        {
            let painter =
                ctx.layer_painter(LayerId::new(Order::Tooltip, Id::new("suite.file_drop")));
            painter.rect_stroke(
                frame.rect.shrink(2.),
                1.,
                Stroke::new(2., color::ACCENT),
                StrokeKind::Inside,
            );
        }
        if !carrying && hit.is_some() && destination.is_none() {
            if let Some(pos) = ctx.pointer_latest_pos() {
                let painter =
                    ctx.layer_painter(LayerId::new(Order::Tooltip, Id::new("suite.file_drop")));
                let text = tr("This panel cannot accept files");
                let galley = painter.layout_no_wrap(
                    text.into(),
                    crate::theme::small(),
                    egui::Color32::WHITE,
                );
                let mut rect =
                    Rect::from_min_size(pos + vec2(12., 16.), galley.size() + vec2(12., 8.));
                rect = rect.translate(vec2(
                    (ctx.content_rect().right() - rect.right()).min(0.),
                    (ctx.content_rect().bottom() - rect.bottom()).min(0.),
                ));
                painter.rect_filled(rect, 3., egui::Color32::from_gray(38));
                painter.galley(rect.min + vec2(6., 4.), galley, egui::Color32::WHITE);
                ctx.set_cursor_icon(egui::CursorIcon::NotAllowed);
            }
            ctx.data_mut(|d| d.remove::<bool>(Id::new(DETAILS)));
            return;
        }
        if files.is_empty() {
            return;
        }
        let selection = self.craft().map(|c| c.selection()).unwrap_or_default();
        let mut params = json!({"target":destination.unwrap_or("project"),"open":selection.open,"at":selection.time});
        let details = ctx.data_mut(|d| {
            d.remove::<bool>(Id::new(DETAILS));
            d.remove_temp::<serde_json::Value>(Id::new(DETAILS))
        });
        if let Some(serde_json::Value::Object(fields)) = details {
            params.as_object_mut().unwrap().extend(fields);
        }
        (suite.prepare)(cx.resources, files, params);
    }

    pub(super) fn clipboard(&mut self, ctx: &Context, stage: &Stage) {
        if ctx.input(|i| i.pointer.any_pressed()) {
            clear_copy_row(ctx);
        }
        if ctx.input(|i| i.modifiers.alt || i.modifiers.shift) {
            return;
        }
        let key = |event: &Event, key: Key| matches!(event,Event::Key{key:k,pressed:true,modifiers,..} if *k==key && (modifiers.command||modifiers.ctrl) && !modifiers.shift && !modifiers.alt);
        let copy = |e: &Event| matches!(e, Event::Copy) || key(e, Key::C);
        let paste = |e: &Event| matches!(e, Event::Paste(_)) || key(e, Key::V);
        let (copying, pasting) =
            ctx.input(|i| (i.events.iter().any(copy), i.events.iter().any(paste)));
        if !copying && !pasting {
            if ctx.input(|i| i.events.iter().any(|e| matches!(e, Event::Cut))) {
                self.suite.as_mut().unwrap().copied.clear();
            }
            return;
        }
        let index = self.suite_index();
        if copying {
            let selected = self.craft().map(|c| c.selection()).unwrap_or_default();
            let still = |p: &PrimPath| {
                stage
                    .prim(p)
                    .is_some_and(|v| bae_model::document::is_still(&v))
            };
            let mut items: Vec<_> = selected
                .parts
                .iter()
                .map(|p| p.prim())
                .filter(|p| still(p))
                .cloned()
                .collect();
            if let Some(row) = ctx.data(|d| d.get_temp::<PrimPath>(Id::new(ROW)))
                && still(&row)
            {
                items = vec![row];
            }
            items.dedup();
            if items.is_empty() && matches!(index, 1 | 3) {
                items.extend(selected.open.filter(still));
            }
            self.suite.as_mut().unwrap().copied = items;
        }
        if pasting && matches!(index, 0 | 2 | 4 | 5) {
            let copied = &self.suite.as_ref().unwrap().copied;
            if copied.is_empty() || copied.iter().any(|p| stage.prim(p).is_none()) {
                return;
            }
            let sources: Vec<_> = copied.iter().map(|p| json!({"existing":p})).collect();
            let selected = self.craft().map(|c| c.selection()).unwrap_or_default();
            let target = if matches!(index, 2 | 4) {
                "edit"
            } else {
                "composition"
            };
            let params =
                json!({"target":target,"open":selected.open,"at":selected.time,"sources":sources});
            self.requests
                .invocations
                .push(Invocation::with_params("suite.place", params));
            ctx.input_mut(|i| i.events.retain(|e| !paste(e)));
        }
    }
}
