//! Scene collection: eye, camera, type icon, name, selected-row fill.

use super::{scene, text, theme, widgets};
use crate::{actions, common};
use bae_model::{PrimPath, Value};
use bae_motion::query;
use bae_ui::{Panel, PanelContext, PanelKind};
use egui::{Align2, Id, Rect, Sense, Ui, pos2, vec2};
use std::collections::HashMap;

pub fn kind() -> PanelKind {
    PanelKind::new("Outliner", |_| Box::new(Outliner))
}

struct Outliner;

impl Panel for Outliner {
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        let rect = ui.max_rect();
        widgets::fill(ui, rect, theme::OUTLINER);
        let header = Rect::from_min_size(rect.min, vec2(rect.width(), theme::HEADER));
        widgets::fill(ui, header, theme::HEADER_BG);
        let mark = Rect::from_min_size(header.min + vec2(4.0, 3.0), vec2(20.0, 20.0));
        if widgets::editor_mark(ui, "outliner", mark).clicked() {
            widgets::unfinished(cx);
        }
        widgets::text_at(
            ui,
            header.left_center() + vec2(28.0, 0.0),
            Align2::LEFT_CENTER,
            &text("Outliner"),
            theme::TEXT,
        );
        let mut search = ui
            .ctx()
            .data(|d| d.get_temp::<String>(Id::new("blend.search")))
            .unwrap_or_default();
        let search_rect = Rect::from_min_size(
            pos2(rect.left() + 6.0, header.bottom() + 4.0),
            vec2(rect.width() - 12.0, theme::NUM_H),
        );
        ui.painter()
            .rect_filled(search_rect, f32::from(theme::RADIUS), theme::NUM);
        let edit =
            ui.new_child(egui::UiBuilder::new().max_rect(search_rect.shrink2(vec2(6.0, 1.0))));
        let mut edit = edit;
        if edit
            .add(egui::TextEdit::singleline(&mut search).hint_text(text("Search")))
            .changed()
        {
            ui.ctx()
                .data_mut(|d| d.insert_temp(Id::new("blend.search"), search.clone()));
        }
        let session = common::session(cx.resources);
        let (comp, selected) = {
            let mut s = session.lock();
            s.sync(cx.stage);
            (s.active_comp.clone(), s.selected_layers.clone())
        };
        let Some(comp) = comp else {
            return;
        };
        let list = Rect::from_min_max(pos2(rect.left(), search_rect.bottom() + 4.0), rect.max);
        let mut body = ui.new_child(egui::UiBuilder::new().max_rect(list));
        let hidden = scene::render_hidden(ui.ctx());
        let query_text = search.to_lowercase();
        use super::objects::{self, Kind};
        let parts = objects::Selection::get(ui.ctx());
        let rows = objects::rows(ui.ctx(), cx, &comp, &query_text);
        let mut models = HashMap::<PrimPath, Option<(Vec<String>, Vec<String>)>>::new();
        egui::ScrollArea::vertical().show_rows(&mut body, theme::ROW, rows.len() + 1, |ui, range| {
            for index in range {
                if index == 0 {
                    let row = Rect::from_min_size(
                        ui.cursor().min,
                        vec2(ui.available_width(), theme::ROW),
                    );
                    ui.allocate_exact_size(row.size(), Sense::hover());
                    widgets::triangle(
                        ui,
                        row.left_center() + vec2(10.0, 0.0),
                        true,
                        theme::TEXT_DIM,
                    );
                    widgets::collection_mark(
                        ui,
                        Rect::from_center_size(
                            row.left_center() + vec2(26.0, 0.0),
                            vec2(16.0, 16.0),
                        ),
                        None,
                    );
                    widgets::text_at(
                        ui,
                        row.left_center() + vec2(38.0, 0.0),
                        Align2::LEFT_CENTER,
                        &text("Scene Collection"),
                        theme::TEXT,
                    );
                    continue;
                }
                let item = &rows[index - 1];
                let layer = item.layer.clone();
                let shown = &item.name;
                let on = selected.contains(&layer)
                    && match &item.kind {
                        Kind::Layer => parts.for_layer(&layer).is_empty(),
                        Kind::Object(o) => parts.for_layer(&layer).contains(&o.source),
                        _ => false,
                    };
                let row = ui
                    .allocate_exact_size(vec2(ui.available_width(), theme::ROW), Sense::click())
                    .0;
                if on {
                    ui.painter().rect_filled(row, 2.0, theme::OUTLINER_SEL);
                } else if ui
                    .input(|i| i.pointer.hover_pos())
                    .is_some_and(|p| row.contains(p))
                {
                    ui.painter()
                        .rect_filled(row, 2.0, egui::Color32::from_white_alpha(12));
                }
                let (check, eye, cam) = restriction_columns(&row);
                let offset = (item.depth.min(12) as f32) * 14.;
                let icon =
                    Rect::from_min_size(row.min + vec2(22.0 + offset, 1.0), vec2(18.0, 20.0));
                let enabled = match &item.kind {
                    Kind::Object(o) => !o.hidden,
                    _ => scene::enabled(cx.stage, &layer),
                };
                let renders = !hidden.iter().any(|p| p == layer.as_str());
                widgets::check_box(ui, check, true);
                if matches!(item.kind, Kind::Layer | Kind::Object(_) | Kind::Collection) {
                    widgets::eye(ui, eye, enabled);
                }
                if matches!(
                    item.kind,
                    Kind::Layer | Kind::Object(_) | Kind::Collection
                ) {
                    widgets::camera_icon(ui, cam, renders);
                }
                let kind = query::layer_kind(cx.stage, &layer).unwrap_or_default();
                let mark = row.left_center() + vec2(12.0 + offset, 0.0);
                if let Some((_, open)) = item.branch {
                    widgets::triangle(ui, mark, open, theme::TEXT_DIM);
                }
                if matches!(item.kind, Kind::Collection) {
                    // No collection color is in the scene data yet, so the box stays empty.
                    widgets::collection_mark(ui, icon, None);
                } else if let Kind::Object(object) = &item.kind {
                    widgets::kind_icon(
                        ui,
                        icon,
                        object_icon(cx, &mut models, &layer, &object.source.name),
                    );
                } else if kind == "camera" || kind == "light" {
                    // These layers share one file icon. The row shows the kind instead.
                    widgets::kind_icon(ui, icon, &kind);
                } else if !matches!(item.kind, Kind::Layer) {
                    widgets::kind_icon(ui, icon, "mesh");
                } else if !bae_ui::file_icon::paint(
                    ui.painter(),
                    cx.stage,
                    &layer,
                    Rect::from_center_size(icon.center(), vec2(16., 16.)),
                ) {
                    widgets::kind_icon(ui, icon, &kind);
                }
                widgets::text_at(
                    ui,
                    row.left_center() + vec2(42.0 + offset, 0.0),
                    Align2::LEFT_CENTER,
                    shown,
                    if !enabled {
                        theme::TEXT_DIM
                    } else if on {
                        theme::ORANGE
                    } else {
                        theme::TEXT
                    },
                );
                if matches!(item.kind, Kind::Orphan(_)) {
                    ui.interact(row, ui.id().with(index), Sense::hover())
                        .on_hover_text(text("Relink to selected object"));
                }
                if let Some(pos) = ui.input(|i| i.pointer.interact_pos())
                    && ui.input(|i| i.pointer.primary_clicked())
                    && row.contains(pos)
                    && ui.clip_rect().contains(pos)
                {
                    let disclosure = Rect::from_center_size(mark, vec2(14.0, row.height()));
                    if let Some((id, open)) = item.branch
                        && (disclosure.contains(pos)
                            || icon.contains(pos)
                            || matches!(item.kind, Kind::Collection))
                    {
                        ui.ctx().data_mut(|d| d.insert_temp(id, open));
                    } else if !matches!(item.kind, Kind::Layer) {
                        // Object rows mirror the layer's render column. There is
                        // no per-part render flag, so that icon does not select.
                        if !cam.contains(pos) {
                            item.choose(
                                ui.ctx(),
                                cx,
                                ui.input(|i| i.modifiers.shift),
                                eye.contains(pos),
                            );
                        }
                    } else if eye.contains(pos) {
                        actions::set_layer_switch(
                            cx,
                            vec![layer.clone()],
                            "enabled",
                            Value::Bool(!enabled),
                        );
                    } else if cam.contains(pos) {
                        scene::toggle_render(ui.ctx(), layer.as_str());
                    } else {
                        objects::Selection::default().save(ui.ctx());
                        let mut s = session.lock();
                        if !ui.input(|i| i.modifiers.shift) {
                            s.selected_layers.clear();
                        }
                        if s.selected_layers.contains(&layer) {
                            s.selected_layers.retain(|p| p != &layer);
                        } else {
                            s.selected_layers.push(layer);
                        }
                        s.selected_props.clear();
                        s.selected_effects.clear();
                        s.selected_keys.clear();
                    }
                }
            }
        });
    }
}

/// Camera and light icons come from the lists already on the model.
/// Anything else stays a mesh. The lists are read once per layer.
fn object_icon(
    cx: &PanelContext<'_>,
    seen: &mut HashMap<PrimPath, Option<(Vec<String>, Vec<String>)>>,
    layer: &PrimPath,
    name: &str,
) -> &'static str {
    let lists = seen.entry(layer.clone()).or_insert_with(|| {
        super::objects::model(cx, layer).map(|model| {
            (
                model.cameras.iter().map(|camera| camera.name.clone()).collect(),
                model.lights.iter().map(|light| light.name.clone()).collect(),
            )
        })
    });
    let Some((cameras, lights)) = lists.as_ref() else {
        return "mesh";
    };
    if cameras.iter().any(|camera| camera == name) {
        "camera"
    } else if lights.iter().any(|light| light == name) {
        "light"
    } else {
        "mesh"
    }
}

fn restriction_columns(row: &Rect) -> (Rect, Rect, Rect) {
    let right = row.right() - 2.0;
    let cam = Rect::from_min_size(pos2(right - 18.0, row.top()), vec2(18.0, row.height()));
    let eye = Rect::from_min_size(pos2(right - 36.0, row.top()), vec2(18.0, row.height()));
    let check = Rect::from_min_size(pos2(right - 54.0, row.top()), vec2(18.0, row.height()));
    (check, eye, cam)
}
