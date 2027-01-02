//! Scene collection: eye, camera, type icon, name, selected-row fill.

use super::{scene, text, theme, widgets};
use crate::{actions, common};
use bae_model::Value;
use bae_motion::query;
use bae_ui::{Panel, PanelContext, PanelKind};
use egui::{Align2, Id, Rect, Sense, Ui, pos2, vec2};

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
        egui::ScrollArea::vertical().show_rows(&mut body, 22., rows.len() + 1, |ui, range| {
            for index in range {
                if index == 0 {
                    let row =
                        Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 22.0));
                    ui.allocate_exact_size(row.size(), Sense::hover());
                    widgets::triangle(
                        ui,
                        row.left_center() + vec2(10.0, 0.0),
                        true,
                        theme::TEXT_DIM,
                    );
                    widgets::text_at(
                        ui,
                        row.left_center() + vec2(20.0, 0.0),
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
                    .allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click())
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
                let eye = Rect::from_min_size(row.min + vec2(8.0, 1.0), vec2(18.0, 20.0));
                let cam = Rect::from_min_size(row.min + vec2(26.0, 1.0), vec2(18.0, 20.0));
                let offset = (item.depth.min(12) as f32) * 12.;
                let icon =
                    Rect::from_min_size(row.min + vec2(46.0 + offset, 1.0), vec2(18.0, 20.0));
                let enabled = match &item.kind {
                    Kind::Object(o) => !o.hidden,
                    _ => scene::enabled(cx.stage, &layer),
                };
                let renders = !hidden.iter().any(|p| p == layer.as_str());
                if matches!(item.kind, Kind::Layer | Kind::Object(_)) {
                    widgets::eye(ui, eye, enabled);
                }
                if matches!(item.kind, Kind::Layer) {
                    widgets::camera_icon(ui, cam, renders);
                }
                let kind = query::layer_kind(cx.stage, &layer).unwrap_or_default();
                if let Some((_, open)) = item.branch {
                    widgets::triangle(ui, icon.center(), open, theme::TEXT_DIM);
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
                    row.left_center() + vec2(66.0 + offset, 0.0),
                    Align2::LEFT_CENTER,
                    shown,
                    if enabled {
                        theme::TEXT
                    } else {
                        theme::TEXT_DIM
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
                    if let Some((id, open)) = item.branch
                        && (icon.contains(pos) || matches!(item.kind, Kind::Collection))
                    {
                        ui.ctx().data_mut(|d| d.insert_temp(id, open));
                    } else if !matches!(item.kind, Kind::Layer) {
                        item.choose(
                            ui.ctx(),
                            cx,
                            ui.input(|i| i.modifiers.shift),
                            eye.contains(pos),
                        );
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
