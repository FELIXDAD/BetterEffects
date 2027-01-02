//! The Modes column (AE Transfer Controls): blending mode, T (Preserve Underlying
//! Transparency) and Track Matte (AE 2023+: pick whip, matte layer, Alpha / Luma,
//! Inverted). F4 alternates the Switches and Modes columns, Shift+F4 shows or hides
//! Parent & Link. A change on a selected layer applies to every selected layer.

use std::sync::OnceLock;

use super::*;

// T, pick whip, two matte toggles and field margins do not stretch.
const FIXED: f32 = SW + 8.0 + 16.0 + 36.0 + 2.0 + 2.0;
pub(super) const MIN_WIDTH: f32 = 211.0;

pub(super) fn preferred_width(ui: &Ui) -> f32 {
    let labels = [
        "Normal",
        "Multiply",
        "Screen",
        "Soft Light",
        "Linear Dodge",
        "No Track Matte",
        "Classic Color Dodge",
    ]
    .map(tr);
    (2.0 * widgets::dropdown_fit_width(ui, &labels) + FIXED).clamp(MIN_WIDTH, 640.0)
}

impl Cols {
    pub(super) fn mode_end(&self) -> f32 {
        2.0 + ((self.width(Column::Modes) - FIXED) * 0.5).floor()
    }
}

/// The blending modes in AE's menu order with their English names (the Layer ▸
/// Blending Mode items of the command catalog).
fn blend_modes() -> &'static [(&'static str, String)] {
    static MODES: OnceLock<Vec<(&'static str, String)>> = OnceLock::new();
    MODES.get_or_init(|| match menus::catalog_entry("Layer", "Blending Mode") {
        Some(crate::catalog::Node::Submenu(sub)) => menus::modes_in(sub.children),
        _ => Vec::new(),
    })
}

/// A blending mode's name in the interface's language.
pub(crate) fn blend_mode_name(token: &str) -> Option<&'static str> {
    let (title, _) = blend_modes().iter().find(|(_, mode)| mode == token)?;
    Some(tr(title))
}

fn enum_attr(stage: &Stage, layer: &PrimPath, attr: &str, default: &str) -> String {
    stage
        .prim(layer)
        .and_then(|v| query::static_value(&v, attr))
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_else(|| default.to_owned())
}

/// A layer's explicitly assigned matte, if still in this comp.
fn matte_source(stage: &Stage, layer: &PrimPath, comp_layers: &[PrimPath]) -> Option<PrimPath> {
    stage
        .prim(layer)
        .and_then(|v| {
            v.value("track_matte_layer")
                .and_then(|v| v.as_prim_ref())
                .cloned()
        })
        .filter(|source| source != layer && comp_layers.contains(source))
}

/// The matte type with Alpha / Luma or Inverted flipped.
pub(crate) fn flip_matte(matte: &str, luma: bool, inverted: bool) -> String {
    let is_luma = matte.starts_with("luma");
    let is_inv = matte.ends_with("inverted");
    let l = if luma { !is_luma } else { is_luma };
    let i = if inverted { !is_inv } else { is_inv };
    format!(
        "{}{}",
        if l { "luma" } else { "alpha" },
        if i { "_inverted" } else { "" }
    )
}

/// Collect the editable selection only when the user changes a control.
pub(super) fn row_targets(
    stage: &Stage,
    session: &SharedSession,
    layer: &PrimPath,
    selected: bool,
) -> Vec<PrimPath> {
    if selected {
        session
            .lock()
            .selected_layers
            .iter()
            .filter(|l| !query::is_locked(stage, l))
            .cloned()
            .collect()
    } else {
        vec![layer.clone()]
    }
}

pub(super) enum MatteEdit<'a> {
    Source(Option<&'a PrimPath>),
    Luma(bool),
    Invert(bool),
}

/// AE 26.2.1: choosing a source retains each layer's mode. A toggle sets
/// only that bit to the clicked row's new value on layers with a matte.
pub(super) fn edit_mattes(cx: &mut PanelContext<'_>, targets: &[PrimPath], edit: MatteEdit<'_>) {
    let source = match edit {
        MatteEdit::Source(source) => source,
        _ => None,
    };
    let mut groups: Vec<(String, Vec<&PrimPath>)> = Vec::new();
    for layer in targets {
        if Some(layer) == source || !switches::has_switch(cx.stage, layer, "blend_mode") {
            continue;
        }
        let current = enum_attr(cx.stage, layer, "track_matte", "none");
        let kind = match edit {
            MatteEdit::Source(None) => "none".into(),
            MatteEdit::Source(Some(_)) if current == "none" => "alpha".into(),
            MatteEdit::Source(Some(_)) => current,
            _ if current == "none"
                || !cx
                    .stage
                    .prim(layer)
                    .and_then(|p| {
                        p.value("track_matte_layer")
                            .and_then(|v| v.as_prim_ref().cloned())
                    })
                    .is_some_and(|s| query::is_layer(cx.stage, &s)) =>
            {
                continue;
            }
            MatteEdit::Luma(on) => flip_matte(&current, current.starts_with("luma") != on, false),
            MatteEdit::Invert(on) => {
                flip_matte(&current, false, current.ends_with("inverted") != on)
            }
        };
        if let Some((_, layers)) = groups.iter_mut().find(|(k, _)| *k == kind) {
            layers.push(layer);
        } else {
            groups.push((kind, vec![layer]));
        }
    }
    cx.one_step(|cx| {
        for (matte, layers) in groups {
            cx.invoke_with(
                "layer.set_track_matte",
                json!({"layers": layers, "matte": matte, "source": source}),
            );
        }
    });
}

impl TimelinePanel {
    /// The Modes cells of a layer row.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn modes_cells(
        &mut self,
        ui: &mut Ui,
        cx: &mut PanelContext<'_>,
        session: &SharedSession,
        cols: &Cols,
        rect: Rect,
        layer: &PrimPath,
        layers: &TimelineLayers,
        selected: bool,
        layer_ctx: &str,
        base: Id,
    ) {
        let stage = cx.stage;
        let x0 = rect.left() + cols.x(Column::Modes);
        let mode_end = cols.mode_end();
        let cy = rect.center().y;
        let comp_layers = &layers.paths;
        let targets = || row_targets(stage, session, layer, selected);
        let locked = query::is_locked(stage, layer);

        // Mode.
        let modes = blend_modes();
        let current = enum_attr(stage, layer, "blend_mode", "normal");
        let names: Vec<&str> = modes.iter().map(|(t, _)| tr(t)).collect();
        let mut sel = modes.iter().position(|(_, m)| *m == current).unwrap_or(0);
        let before = sel;
        let r = Rect::from_min_max(
            pos2(x0 + 2.0, rect.top() + 1.0),
            pos2(x0 + mode_end, rect.bottom() - 1.0),
        );
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(r)
                .id_salt(base.with("mode")),
        );
        child.add_enabled_ui(!locked, |ui| {
            let field =
                widgets::grouped_dropdown_in_row(ui, base.with("mode_dd"), &mut sel, &names, r)
                    .labeled_value(
                        egui::WidgetType::ComboBox,
                        &bae_ui::a11y::context(&[layer_ctx, tr("Mode")]),
                        names.get(sel).copied().unwrap_or(""),
                    );
            let inset = if field.rect.height() > 18.0 {
                30.0
            } else {
                24.0
            };
            super::rows::full_name(
                ui,
                &field,
                names.get(sel).copied().unwrap_or(""),
                r.width() - inset,
            );
        });
        if sel != before {
            cx.invoke_with(
                "layer.set_attr",
                json!({"layers": targets(), "attr": "blend_mode", "value": {"type": "enum", "value": modes[sel].1}}),
            );
        }

        // T: Preserve Underlying Transparency.
        let t = Rect::from_center_size(pos2(x0 + mode_end + 4.0 + SW / 2.0, cy), vec2(12.0, 12.0));
        let on = bool_attr(stage, layer, "preserve_transparency");
        let resp = ui
            // (As high as the row: above and below it is an empty place.)
            .interact(
                Rect::from_x_y_ranges(t.x_range().expand(2.0), rect.y_range()),
                base.with("t"),
                Sense::click(),
            )
            .labeled_toggle(
                egui::WidgetType::Checkbox,
                &bae_ui::a11y::context(&[layer_ctx, tr("Preserve Underlying Transparency")]),
                on,
            );
        ui.painter().rect_stroke(
            t,
            2.0,
            Stroke::new(1.0, color::ICON_DIM),
            egui::StrokeKind::Inside,
        );
        if on {
            widgets::paint_check(ui.painter(), t.shrink(1.0), color::TEXT_STRONG);
        }
        if resp.clicked() {
            // A locked layer's is refused, and the status bar says why.
            let layers = if locked {
                vec![layer.clone()]
            } else {
                targets()
            };
            cx.invoke_with(
                "layer.set_attr",
                json!({"layers": layers, "attr": "preserve_transparency", "value": {"type": "bool", "value": !on}}),
            );
        }

        // Track Matte: pick whip, matte layer, Alpha / Luma, Inverted.
        let tx0 = x0 + mode_end + SW + 8.0;
        let matte = enum_attr(stage, layer, "track_matte", "none");
        let source = matte_source(stage, layer, comp_layers).filter(|_| matte != "none");
        let whip = Rect::from_center_size(pos2(tx0 + 7.0, cy), vec2(14.0, 14.0));
        icons::paint(ui.painter(), whip, Icon::Pickwhip, color::ICON);
        let wresp = ui
            .interact(
                Rect::from_x_y_ranges(whip.x_range(), rect.y_range()),
                base.with("matte_whip"),
                Sense::drag(),
            )
            .labeled(
                egui::WidgetType::Button,
                &bae_ui::a11y::context(&[layer_ctx, tr("Track Matte Pick Whip")]),
            );
        if wresp.drag_started_by(egui::PointerButton::Primary) && !locked {
            self.drag = Some(Drag::MatteWhip {
                layer: layer.clone(),
                targets: targets(),
                origin: whip.center(),
            });
        }
        let mut items = vec![tr("No Track Matte")];
        let mut others = Vec::with_capacity(comp_layers.len());
        for (path, label) in comp_layers.iter().zip(&layers.parent_labels) {
            if path != layer {
                others.push(path);
                items.push(label.as_str());
            }
        }
        let mut sel = source
            .as_ref()
            .and_then(|s| others.iter().position(|o| *o == s))
            .map_or(0, |i| i + 1);
        let before = sel;
        let toggles_x = x0 + cols.width(Column::Modes) - 36.0;
        #[cfg(test)]
        self.last_modes
            .push((layer.clone(), t, whip.center(), pos2(toggles_x + 8.0, cy)));
        let dr = Rect::from_min_max(
            pos2(tx0 + 16.0, rect.top() + 1.0),
            pos2(toggles_x - 2.0, rect.bottom() - 1.0),
        );
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(dr)
                .id_salt(base.with("matte")),
        );
        child.add_enabled_ui(!locked, |ui| {
            let field = widgets::dropdown_in_row(ui, base.with("matte_dd"), &mut sel, &items, dr)
                .labeled_value(
                    egui::WidgetType::ComboBox,
                    &bae_ui::a11y::context(&[layer_ctx, tr("Track Matte")]),
                    items.get(sel).copied().unwrap_or(""),
                );
            let inset = if field.rect.height() > 18.0 {
                30.0
            } else {
                24.0
            };
            super::rows::full_name(
                ui,
                &field,
                items.get(sel).copied().unwrap_or(""),
                dr.width() - inset,
            );
        });
        if sel != before {
            let source = sel.checked_sub(1).map(|i| others[i]);
            edit_mattes(cx, &targets(), MatteEdit::Source(source));
        }
        // Alpha / Luma and Inverted toggles (only with a matte layer: AE 26
        // keeps the type of a removed matte, and it does nothing).
        if source.is_none() {
            return;
        }
        for (i, label) in ["Alpha / Luma Matte", "Invert Matte"]
            .into_iter()
            .enumerate()
        {
            let luma = i == 0;
            let b = Rect::from_min_size(
                pos2(toggles_x + i as f32 * 17.0, rect.top()),
                vec2(17.0, rect.height()),
            );
            let on = if luma {
                matte.starts_with("luma")
            } else {
                matte.ends_with("inverted")
            };
            let resp = ui
                .interact(
                    b,
                    base.with(("matte_toggle", i)),
                    if locked {
                        Sense::hover()
                    } else {
                        Sense::click()
                    },
                )
                .labeled_toggle(
                    egui::WidgetType::Button,
                    &bae_ui::a11y::context(&[layer_ctx, tr(label)]),
                    on,
                );
            let center = pos2(b.left() + 8.0, cy);
            let p = ui.painter();
            super::switches::paint_cell(p, Rect::from_center_size(center, vec2(15., 15.)), true);
            let sq = Rect::from_center_size(center, vec2(11., 11.));
            let ink = color::TEXT_STRONG;
            if luma && !on {
                p.rect_filled(sq, 1.0, ink);
                p.circle_filled(center, 3.2, color::SWITCH_BG);
            } else if luma {
                p.rect_stroke(sq, 1.0, Stroke::new(1.0, ink), egui::StrokeKind::Inside);
                for i in 0..3 {
                    let a = center + vec2(i as f32 * 3.0 - 3.0, 3.0);
                    p.line_segment(
                        [a, a - vec2(0., 2.0 + i as f32 * 2.)],
                        Stroke::new(1.5, ink),
                    );
                }
            } else if on {
                p.add(Shape::convex_polygon(
                    vec![sq.left_top(), sq.right_top(), sq.left_bottom()],
                    ink,
                    Stroke::NONE,
                ));
                p.circle_filled(center, 3.0, ink);
                p.line_segment(
                    [sq.left_bottom(), sq.right_top()],
                    Stroke::new(1.5, color::SWITCH_BG),
                );
            }
            if resp.clicked() && !locked {
                let edit = if luma {
                    MatteEdit::Luma(!matte.starts_with("luma"))
                } else {
                    MatteEdit::Invert(!matte.ends_with("inverted"))
                };
                edit_mattes(cx, &targets(), edit);
            }
        }
    }
}
