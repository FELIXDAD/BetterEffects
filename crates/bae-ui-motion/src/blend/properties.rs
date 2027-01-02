//! Icon tabs and the Transform panel: three rounded number cells per row.

use super::{scene, text, theme, widgets};
use crate::common;
use bae_model::{PrimPath, Stage, Time, Value};
use bae_motion::query;
use bae_ui::{Panel, PanelContext, PanelKind};
use egui::{Align2, Color32, Rect, Sense, Stroke, Ui, pos2, vec2};

const TABS: &[&str] = &[
    "Render",
    "Output",
    "View Layer",
    "Scene",
    "World",
    "Object",
    "Modifiers",
    "Material",
];

pub fn kind() -> PanelKind {
    PanelKind::new("Properties", |_| Box::new(Properties::default()))
}

struct Properties {
    eval: common::EvalCache,
    tab: usize,
    open: bool,
}

impl Default for Properties {
    fn default() -> Self {
        Self {
            eval: common::EvalCache::default(),
            tab: 5,
            open: true,
        }
    }
}

impl Panel for Properties {
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        let rect = ui.max_rect();
        widgets::fill(ui, rect, theme::PROPS);
        let header = Rect::from_min_size(rect.min, vec2(rect.width(), theme::HEADER));
        widgets::fill(ui, header, theme::HEADER_BG);
        let mark = Rect::from_min_size(header.min + vec2(4.0, 3.0), vec2(20.0, 20.0));
        if widgets::editor_mark(ui, "properties", mark).clicked() {
            widgets::unfinished(cx);
        }
        widgets::text_at(
            ui,
            header.left_center() + vec2(28.0, 0.0),
            Align2::LEFT_CENTER,
            &text("Properties"),
            theme::TEXT,
        );
        let tabs = Rect::from_min_max(
            pos2(rect.left(), header.bottom()),
            pos2(rect.left() + theme::PROPS_TAB, rect.bottom()),
        );
        widgets::fill(ui, tabs, theme::HEADER_BG);
        tab_column(ui, cx, tabs, &mut self.tab);
        let body = Rect::from_min_max(pos2(tabs.right(), header.bottom()), rect.max);
        let session = common::session(cx.resources);
        let (layer, time) = {
            let s = session.lock();
            (s.selected_layers.first().cloned(), s.active_time())
        };
        let content = body;
        let mut col =
            ui.new_child(egui::UiBuilder::new().max_rect(content.shrink2(vec2(4.0, 2.0))));
        if self.tab == 4 || self.tab == 0 {
            let comp = session.lock().active_comp.clone();
            if let Some(comp) = comp {
                let tab = self.tab;
                let properties: &[Field<'_>] = if tab == 4 {
                    &[
                        (
                            "World color",
                            "cycles:world",
                            Value::Color([0.19, 0.21, 0.25, 1.]),
                            None,
                        ),
                        (
                            "Transparent",
                            "cycles:transparent",
                            Value::Bool(false),
                            None,
                        ),
                    ]
                } else {
                    &[
                        (
                            "Rendered · Cycles",
                            "cycles:enabled",
                            Value::Bool(false),
                            None,
                        ),
                        (
                            "Samples",
                            "cycles:samples",
                            Value::Float(32.),
                            Some((1., 4096.)),
                        ),
                    ]
                };
                self.fields(&mut col, cx, &comp, time, properties);
            }
            return;
        }
        if self.tab != 5 && self.tab != 7 {
            widgets::text_at(
                &col,
                content.left_top() + vec2(8.0, 16.0),
                Align2::LEFT_TOP,
                &text("Not implemented yet."),
                theme::TEXT_DIM,
            );
            return;
        }
        let Some(layer) = layer else {
            widgets::text_at(
                &col,
                content.left_top() + vec2(8.0, 16.0),
                Align2::LEFT_TOP,
                &text("Select an object"),
                theme::TEXT_DIM,
            );
            return;
        };
        let name = scene::object_label(&query::display_name_of(cx.stage, &layer));
        object_heading(&mut col, cx.stage, &layer, &name);
        let kind = query::layer_kind(cx.stage, &layer);
        let active_comp = session.lock().active_comp.clone();
        if let Some(chosen) = super::objects::Selection::get(ui.ctx())
            .for_layer(&layer)
            .first()
            && let Some(model) = super::objects::model(cx, &layer)
            && let Some(i) = model.objects.resolve(chosen)
            && let Some(comp) = active_comp
            && let Ok(scene) =
                common::action_eval(cx.resources).evaluate_comp(cx.stage, &comp, time)
            && let Some(item) = scene.layer(&layer)
        {
            let instances = super::objects::state(&model, item, cx.stage);
            let mut object = instances[i]
                .edit
                .map(|k| item.objects[k].clone())
                .unwrap_or_else(|| bae_anim::model_objects::ObjectState::new(chosen.clone()));
            object.source = model.objects.nodes[i].key.clone();
            if let Some(Value::String(live)) = session.lock().preview_value(&layer, "model:preview")
                && let Ok(values) =
                    serde_json::from_str::<Vec<bae_anim::model_objects::ObjectState>>(live)
                && let Some(edit) = values
                    .into_iter()
                    .find(|e| e.source.path == object.source.path)
            {
                object = edit;
            }
            col.label(&object.source.name);
            if self.tab == 7 {
                let mut edits = item.objects.to_vec();
                if let Some(k) = instances[i].edit {
                    edits[k] = object.clone()
                } else {
                    edits.push(object.clone())
                }
                let instances = model.objects.instances(&edits, None);
                let slots = model.slots(&edits, &instances);
                egui::ScrollArea::vertical().show(&mut col, |ui| {
                    for p in model.objects.nodes[i].parts.clone() {
                        let slot = model.slot_key(p);
                        let m = &model.materials[model.parts[p].material];
                        let changed = slots.get(&p).map(|s| m.overridden(s));
                        let m = changed.as_ref().unwrap_or(m);
                        let title = if slot.name.is_empty() {
                            text("Material slot")
                        } else {
                            slot.name.clone()
                        };
                        ui.label(format!(
                            "{} · {}",
                            p + 1 - model.objects.nodes[i].parts.start,
                            title
                        ));
                        let [r, g, b, _] = m
                            .base_color
                            .map(|v| f64::from(egui::ecolor::gamma_from_linear(v)));
                        for (label, attr, value, range) in [
                            ("Base color", "slot:base", Value::Color([r, g, b, 1.]), None),
                            (
                                "Metallic",
                                "slot:metallic",
                                Value::Float(f64::from(m.metallic)),
                                Some((0., 1.)),
                            ),
                            (
                                "Roughness",
                                "slot:roughness",
                                Value::Float(f64::from(m.roughness)),
                                Some((0., 1.)),
                            ),
                            (
                                "Opacity",
                                "slot:opacity",
                                Value::Float(f64::from(m.base_color[3])),
                                Some((0., 1.)),
                            ),
                        ] {
                            let edit = field(
                                ui,
                                ui.id().with((&layer, p, attr)),
                                attr,
                                &value,
                                &text(label),
                                range,
                            );
                            edit_object(cx, &layer, time, &object, Some(&slot), attr, edit);
                        }
                    }
                });
            } else if section(&mut col, &text("Transform"), &mut self.open) {
                for (label, attr, current, speed, decimals, unit) in [
                    (
                        "Location",
                        "transform:position",
                        object.position,
                        0.005,
                        3,
                        " m",
                    ),
                    (
                        "Rotation",
                        "transform:orientation",
                        object.orientation,
                        0.25,
                        0,
                        "°",
                    ),
                    ("Scale", "transform:scale", object.scale, 0.0025, 3, ""),
                ] {
                    // File coordinates are glTF Y-up, shown as Blender Z-up.
                    // The numbers stay in the prototype's axes; only the cell
                    // draws the same metres and degrees as the object page.
                    let [x, y, z] = current;
                    let mut values = if attr == "transform:scale" {
                        [x / 100., z / 100., y / 100.]
                    } else {
                        [x, -z, y]
                    };
                    if let Some(live) =
                        vec3_row(&mut col, &text(label), &mut values, speed, decimals, unit)
                    {
                        let [x, y, z] = values;
                        let value = Value::Vec3(if attr == "transform:scale" {
                            [x * 100., z * 100., y * 100.]
                        } else {
                            [x, z, -y]
                        });
                        edit_object(
                            cx,
                            &layer,
                            time,
                            &object,
                            None,
                            attr,
                            if live {
                                common::Edit::Live(value)
                            } else {
                                common::Edit::Commit(value)
                            },
                        );
                    }
                }
            }
            return;
        }
        if self.tab == 7 || kind.as_deref() == Some("light") {
            if kind.as_deref() == Some("light") {
                self.fields(
                    &mut col,
                    cx,
                    &layer,
                    time,
                    &[
                        ("Light color", "light:color", Value::Color([1.; 4]), None),
                        (
                            "Intensity",
                            "light:intensity",
                            Value::Float(100.),
                            Some((0., 100000.)),
                        ),
                        ("Area light", "cycles:area", Value::Bool(false), None),
                        (
                            "Width",
                            "cycles:width",
                            Value::Float(4.),
                            Some((0.01, 1000.)),
                        ),
                        (
                            "Height",
                            "cycles:height",
                            Value::Float(3.),
                            Some((0.01, 1000.)),
                        ),
                    ],
                );
            } else if kind.as_deref() == Some("mesh") {
                self.fields(
                    &mut col,
                    cx,
                    &layer,
                    time,
                    &[
                        (
                            "Base color",
                            "mesh:base_color",
                            Value::Color([0.8, 0.8, 0.8, 1.]),
                            None,
                        ),
                        (
                            "Metallic",
                            "mesh:metallic",
                            Value::Float(30.),
                            Some((0., 100.)),
                        ),
                        (
                            "Roughness",
                            "mesh:roughness",
                            Value::Float(30.),
                            Some((0., 100.)),
                        ),
                        (
                            "Transmission",
                            "cycles:transmission",
                            Value::Float(0.),
                            Some((0., 1.)),
                        ),
                        (
                            "Emission",
                            "mesh:emission_color",
                            Value::Color([1.; 4]),
                            None,
                        ),
                        (
                            "Strength",
                            "mesh:emission_intensity",
                            Value::Float(0.),
                            Some((0., 100000.)),
                        ),
                    ],
                );
            }
            if self.tab == 7 {
                return;
            }
        }
        let open = section(&mut col, &text("Transform"), &mut self.open);
        if !open {
            return;
        }
        let Some(comp) = session.lock().active_comp.clone() else {
            return;
        };
        let units = super::units::Units::of(cx.stage, &comp);
        for (label, attr, speed, decimals, unit) in [
            ("Location", "transform:position", 0.005, 3, " m"),
            ("Rotation", "transform:orientation", 0.25, 0, "°"),
            ("Scale", "transform:scale", 0.0025, 3, ""),
        ] {
            let value = read_vec3(&mut self.eval, cx, &layer, attr, time);
            let mut values = units.display(
                attr,
                value.unwrap_or(if attr == "transform:scale" {
                    [100.; 3]
                } else {
                    [0.; 3]
                }),
            );
            if let Some(live) = vec3_row(&mut col, &text(label), &mut values, speed, decimals, unit)
            {
                let v = Value::Vec3(units.stored(attr, values));
                let edit = if live {
                    common::Edit::Live(v)
                } else {
                    common::Edit::Commit(v)
                };
                common::apply_edit(cx, &session, &layer, attr, time, edit);
            }
        }
    }
}

type Field<'a> = (&'a str, &'a str, Value, Option<(f64, f64)>);
impl Properties {
    fn fields(
        &mut self,
        ui: &mut Ui,
        cx: &mut PanelContext<'_>,
        path: &PrimPath,
        time: Time,
        fields: &[Field<'_>],
    ) {
        let session = common::session(cx.resources);
        for (label, attr, fallback, range) in fields {
            let value = session
                .lock()
                .preview_value(path, attr)
                .cloned()
                .or_else(|| {
                    common::current_value(self.eval.get(cx.stage), cx.stage, path, attr, time)
                })
                .unwrap_or_else(|| fallback.clone());
            let id = ui.id().with((path, attr));
            let label = text(label);
            let edit = field(ui, id, attr, &value, &label, *range);
            if *attr == "cycles:enabled"
                && let common::Edit::Commit(Value::Bool(on)) = &edit
            {
                super::cycles::select(ui, cx, *on);
            } else {
                common::apply_edit(cx, &session, path, attr, time, edit);
            }
        }
    }
}

fn tab_column(ui: &Ui, cx: &mut PanelContext<'_>, rect: Rect, tab: &mut usize) {
    let mut y = rect.top() + 4.0;
    for (i, name) in TABS.iter().enumerate() {
        let r = Rect::from_min_size(pos2(rect.left() + 2.0, y), vec2(rect.width() - 4.0, 28.0));
        let resp = ui.interact(r, ui.id().with(("prop-tab", i)), Sense::click());
        if *tab == i {
            ui.painter().rect_filled(r, 4.0, theme::TAB_ON);
        } else if resp.hovered() {
            ui.painter()
                .rect_filled(r, 4.0, Color32::from_white_alpha(16));
        }
        draw_tab(ui, r, i);
        if resp.hovered() {
            resp.clone().on_hover_text(text(name));
        }
        if resp.clicked() {
            *tab = i;
            if !matches!(i, 0 | 4 | 5 | 7) {
                widgets::unfinished(cx);
            }
        }
        y += 30.0;
    }
}

fn draw_tab(ui: &Ui, r: Rect, index: usize) {
    let p = ui.painter();
    let c = r.center();
    let color = theme::TEXT_DIM;
    match index {
        0 => {
            p.circle_stroke(c, 6.0, Stroke::new(1.2, color));
        }
        1 => {
            p.rect_stroke(
                Rect::from_center_size(c, vec2(10.0, 12.0)),
                1.0,
                Stroke::new(1.2, color),
                egui::StrokeKind::Inside,
            );
        }
        2 | 3 => {
            p.line_segment(
                [c + vec2(-6.0, -4.0), c + vec2(6.0, -4.0)],
                Stroke::new(1.2, color),
            );
            p.line_segment(
                [c + vec2(-6.0, 0.0), c + vec2(6.0, 0.0)],
                Stroke::new(1.2, color),
            );
            p.line_segment(
                [c + vec2(-6.0, 4.0), c + vec2(4.0, 4.0)],
                Stroke::new(1.2, color),
            );
        }
        4 => {
            p.circle_filled(c, 5.0, Color32::from_rgb(90, 140, 180));
        }
        5 => {
            p.circle_stroke(c + vec2(0.0, 2.0), 4.0, Stroke::new(1.2, color));
            p.line_segment(
                [c + vec2(-3.0, -2.0), c + vec2(0.0, -7.0)],
                Stroke::new(1.2, color),
            );
            p.line_segment(
                [c + vec2(3.0, -2.0), c + vec2(0.0, -7.0)],
                Stroke::new(1.2, color),
            );
        }
        6 => {
            p.rect_stroke(
                Rect::from_center_size(c, vec2(12.0, 8.0)),
                1.0,
                Stroke::new(1.2, color),
                egui::StrokeKind::Inside,
            );
        }
        _ => {
            p.circle_filled(c, 6.0, Color32::from_rgb(180, 90, 70));
        }
    }
}

fn section(ui: &mut Ui, title: &str, open: &mut bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
    ui.painter().rect_filled(rect, 0.0, theme::HEADER_BG);
    widgets::triangle(ui, rect.left_center() + vec2(10.0, 0.0), *open, theme::TEXT);
    widgets::text_at(
        ui,
        rect.left_center() + vec2(20.0, 0.0),
        Align2::LEFT_CENTER,
        title,
        theme::TEXT,
    );
    if resp.clicked() {
        *open = !*open;
    }
    *open
}

fn read_vec3(
    eval: &mut common::EvalCache,
    cx: &PanelContext<'_>,
    layer: &PrimPath,
    attr: &str,
    time: Time,
) -> Option<[f64; 3]> {
    let value = common::current_value(eval.get(cx.stage), cx.stage, layer, attr, time)?;
    match value {
        Value::Vec3(v) => Some(v),
        _ => None,
    }
}

/// One line of the property font at the current interface zoom.
/// The extra fraction keeps the next fill off the glyphs at every scale.
fn glyph_span(ui: &Ui, sample: &str) -> f32 {
    let font = egui::FontId::proportional(theme::FONT);
    let row = ui.painter().fonts_mut(|fonts| fonts.row_height(&font));
    let galley = ui
        .painter()
        .layout_no_wrap(sample.to_owned(), font, theme::TEXT);
    let logical = row.max(galley.size().y);
    let above = (galley.rect.min.y - galley.mesh_bounds.min.y).max(0.0);
    let below = (galley.mesh_bounds.max.y - galley.rect.max.y).max(0.0);
    let h = logical + above + below;
    h + h * 0.12
}

fn heading(ui: &mut Ui, label: &str, color: Color32, left: f32) {
    let h = glyph_span(ui, label);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    widgets::text_at(
        ui,
        pos2(rect.left() + left, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        color,
    );
}

fn object_heading(ui: &mut Ui, stage: &Stage, layer: &PrimPath, name: &str) {
    let icon = 16.0;
    let h = glyph_span(ui, name).max(icon);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let at = pos2(rect.left() + 4.0, rect.center().y - icon * 0.5);
    let has_icon = bae_ui::file_icon::paint(
        ui.painter(),
        stage,
        layer,
        Rect::from_min_size(at, vec2(icon, icon)),
    );
    let x = if has_icon { 4.0 + icon + 4.0 } else { 4.0 };
    widgets::text_at(
        ui,
        pos2(rect.left() + x, rect.center().y),
        Align2::LEFT_CENTER,
        name,
        theme::TEXT,
    );
}

fn vec3_row(
    ui: &mut Ui,
    label: &str,
    values: &mut [f64; 3],
    speed: f64,
    decimals: usize,
    unit: &str,
) -> Option<bool> {
    heading(ui, label, theme::TEXT_DIM, 4.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        let width = ((ui.available_width() - 6.0) / 3.0).max(36.0);
        let letters = ["X", "Y", "Z"];
        let colors = [theme::AXIS_X, theme::AXIS_Y, theme::AXIS_Z];
        let mut edit = None;
        for i in 0..3 {
            if let Some(live) = widgets::num_cell(
                ui,
                &mut values[i],
                letters[i],
                colors[i],
                width,
                speed,
                decimals,
                unit,
            ) {
                edit = Some(live);
            }
        }
        edit
    })
    .inner
}

fn field(
    ui: &mut Ui,
    id: egui::Id,
    attr: &str,
    value: &Value,
    label: &str,
    range: Option<(f64, f64)>,
) -> common::Edit {
    ui.horizontal(|ui| {
        let width = (ui.available_width() * 0.43).min(120.);
        ui.allocate_ui_with_layout(
            vec2(width, 20.),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                ui.small(label);
            },
        );
        common::value_editor(ui, id, attr, value, 1, label, None, range)
    })
    .inner
}

fn edit_object(
    cx: &mut PanelContext<'_>,
    layer: &PrimPath,
    time: Time,
    original: &bae_anim::model_objects::ObjectState,
    slot: Option<&bae_model::asset::MaterialKey>,
    attr: &str,
    edit: common::Edit,
) {
    let finish = matches!(edit, common::Edit::Commit(_));
    let session = common::session(cx.resources);
    if edit == common::Edit::Cancel || finish {
        common::apply_edit(
            cx,
            &session,
            layer,
            "model:preview",
            time,
            common::Edit::Cancel,
        );
    }
    let mut value = match edit {
        common::Edit::Live(value) | common::Edit::Commit(value) => value,
        _ => return,
    };
    if attr == "slot:base"
        && let Some(color) = bae_anim::model_objects::legacy_color(&value)
    {
        value = color;
    }
    if finish {
        let auto = session.lock().auto_key;
        let edit = bae_motion::model_objects::Edit {
            source: original.source.clone(),
            node: original.node.clone(),
            slot: slot.cloned(),
            values: vec![(attr.into(), value)],
        };
        super::objects::commit(cx, layer, time, vec![edit], auto);
        return;
    }
    let mut item = original.clone();
    if let Some(key) = slot {
        let i = item
            .materials
            .iter()
            .position(|v| v.key == *key)
            .unwrap_or_else(|| {
                item.materials.push(bae_anim::model_objects::Slot {
                    key: key.clone(),
                    ..Default::default()
                });
                item.materials.len() - 1
            });
        item.materials[i].set(attr, &value);
    } else if let Value::Vec3(v) = value {
        match attr {
            "transform:position" => item.position = v,
            "transform:orientation" => item.orientation = v,
            "transform:scale" => item.scale = v,
            _ => return,
        }
    }
    if let Ok(serialized) = serde_json::to_string(&[item]) {
        common::apply_edit(
            cx,
            &session,
            layer,
            "model:preview",
            time,
            common::Edit::Live(Value::String(serialized)),
        );
    }
}
