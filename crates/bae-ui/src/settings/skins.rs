//! Appearance ▸ Theme ▸ Skin: a grid of live-preview cards,
//! Duplicate as Custom Skin, Import / Export (one TOML file, run by the host)
//! and, for a custom skin, its name and key colors with the text contrast
//! they give (docs/ui/skins.md).

use bae_prefs::keys;
use egui::{Color32, RichText, Ui, vec2};

use super::{SettingsDialog, button_enabled, tr};
use crate::dialog;
use crate::skin::{self, KeyColor, Skin};
use crate::theme::color;

/// Host button: pick a skin file and hand its text to
/// [`SettingsDialog::import_skin`].
pub const IMPORT_SKIN: &str = "appearance.import_skin";
/// Host button: save [`SettingsDialog::skin_to_export`] to a file.
pub const EXPORT_SKIN: &str = "appearance.export_skin";

/// A key color being picked: the skin as it was, for Cancel.
pub(super) struct SkinEdit {
    key: KeyColor,
    before: Skin,
}

/// WCAG AA for body text.
const AA: f32 = 4.5;

/// A hover preview never enters the editable draft, so a mouse sweep,
/// changing pages or confirming another setting cannot save a transient skin.
#[derive(Default)]
pub(super) struct Hover {
    // Do not decode and validate the user's skin files on every repaint.
    pub(super) cards: Option<std::sync::Arc<[Skin]>>,
    pub(super) seen: bool,
    pending: Option<(String, f64)>,
    pub(super) preview: Option<bae_prefs::Preferences>,
}

const HOVER_DELAY: f64 = 0.15;

impl SettingsDialog {
    pub fn recover_skin(&mut self, current: &bae_prefs::Preferences) {
        self.recovered_skin = Some(current.str(keys::SKIN).to_owned());
    }

    pub fn apply_saved(&self, prefs: &bae_prefs::Preferences) {
        if self.recovered_skin.is_some() {
            super::apply_classic(prefs);
        } else {
            super::apply(prefs);
        }
    }

    pub(super) fn confirm_skin(&mut self, saved: &mut bae_prefs::Preferences) {
        if self.skin_chosen {
            self.recovered_skin = None;
        } else if let Some(id) = &self.recovered_skin {
            saved.set(keys::SKIN, id.as_str());
        }
    }

    pub fn refresh_skin_cards(&mut self) {
        self.skin_hover.cards = None;
    }

    pub(super) fn restore_skin(&mut self) {
        self.skin_hover.pending = None;
        self.display_changed |= self.skin_hover.preview.take().is_some();
    }

    fn hover_skin(&mut self, now: f64, id: &str) -> f64 {
        self.skin_hover.seen = true;
        if self
            .skin_hover
            .pending
            .as_ref()
            .is_none_or(|(old, _)| old != id)
        {
            self.restore_skin();
            self.skin_hover.pending = Some((id.to_owned(), now));
        }
        let since = self.skin_hover.pending.as_ref().unwrap().1;
        let remaining = since + HOVER_DELAY - now;
        if remaining <= 0. && self.skin_hover.preview.is_none() {
            let mut preview = self.draft.clone();
            preview.set(keys::SKIN, id);
            self.skin_hover.preview = Some(preview);
            self.display_changed = true;
        }
        remaining
    }

    pub(super) fn skin_control(&mut self, ui: &mut Ui) {
        let skins = self
            .skin_hover
            .cards
            .get_or_insert_with(|| skin::all(&self.draft).into())
            .clone();
        let current = self.draft.str(keys::SKIN).to_owned();
        let mut index = skins.iter().position(|s| s.id == current).unwrap_or(0);
        ui.label(tr("Skin"));
        // The page already scrolls vertically. Keep each thumbnail and its
        // hit target together, including the last row of installed skins.
        let gap = ui.spacing().item_spacing.x;
        // A long translated option above the group can expand its layout
        // beyond the page clip. Preserve the group's 10 pt right inset.
        let visible = ui.clip_rect().right() - ui.cursor().left() - 10.;
        let available = ui.available_width().min(visible).max(16.);
        let columns = ((available + gap) / (102. + gap)).floor().clamp(1., 5.) as usize;
        let width = ((available + gap) / columns as f32 - gap).floor().min(122.);
        for (row, group) in skins.chunks(columns).enumerate() {
            ui.horizontal(|ui| {
                for (col, skin) in group.iter().enumerate() {
                    let i = row * columns + col;
                    let response = ui
                        .push_id(&skin.id, |ui| card(ui, skin, index == i, width))
                        .inner;
                    if response.clicked() {
                        self.restore_skin();
                        self.skin_edit = None;
                        index = i;
                        self.set(keys::SKIN, skin.id.clone());
                    } else if response.hovered()
                        && index != i
                        && (response.is_pointer_button_down_on()
                            || !ui.input(|i| i.pointer.any_down()))
                    {
                        let delay = self.hover_skin(ui.input(|i| i.time), &skin.id);
                        if delay > 0. {
                            ui.ctx()
                                .request_repaint_after(std::time::Duration::from_secs_f64(delay));
                        }
                    }
                }
            });
        }
        let selected = skins[index].clone();
        ui.horizontal_wrapped(|ui| {
            ui.set_max_width(available);
            if dialog::button(ui, tr("Duplicate as Custom Skin"), 0.0).clicked() {
                self.duplicate_skin(&selected);
            }
            for (id, label) in [
                (IMPORT_SKIN, "Import Skin..."),
                (EXPORT_SKIN, "Export Skin..."),
            ] {
                if button_enabled(ui, self.handles(id), tr(label)) {
                    self.requests.push(id.to_owned());
                }
            }
            if selected
                .extension
                .as_ref()
                .is_some_and(|e| !e.layout.center.is_empty() || !e.layout.toolbar.is_empty())
            {
                if self.use_skin_layout() {
                    if dialog::button(ui, tr("Keep Current Layout"), 0.).clicked() {
                        self.suggested_for = None;
                    }
                } else if dialog::button(ui, tr("Suggested Layout..."), 0.).clicked() {
                    self.confirm_layout = true;
                }
            }
            if selected.is_custom() && dialog::button(ui, tr("Delete Skin"), 0.0).clicked() {
                self.delete_skin(&selected);
            }
        });
        if selected.is_custom() {
            self.custom_skin_editor(ui, selected);
        } else if selected.id != skin::ADOBE {
            ui.label(
                RichText::new(tr("Color Theme applies to the Classic skin."))
                    .color(color::TEXT_DIM),
            );
        }
        // Separate the brightness group from the last line of the grid.
        // The next heading should not peek through the bottom of the page.
        ui.add_space(2. * ui.spacing().item_spacing.y);
    }

    /// A new custom skin from `from`, selected.
    fn duplicate_skin(&mut self, from: &Skin) {
        let mut copy = from.clone();
        copy.id = skin::new_custom_id(&self.draft);
        copy.name = tr("{name} Copy")
            .replace("{name}", from.display_name())
            .chars()
            .take(64)
            .collect();
        copy.name_zh = String::new();
        if skin::preset(&from.id).is_some() {
            copy.base = from.id.clone();
        }
        self.store_skin(&copy);
        self.skin_edit = None;
        self.set(keys::SKIN, copy.id);
    }

    fn delete_skin(&mut self, skin: &Skin) {
        self.draft.remove_custom_skin(&skin.id);
        self.skin_hover.cards = None;
        let base = if skin::preset(&skin.base).is_some() {
            skin.base.clone()
        } else {
            skin::ADOBE.to_owned()
        };
        self.skin_edit = None;
        self.set(keys::SKIN, base);
        self.display_changed = true;
    }

    fn store_skin(&mut self, skin: &Skin) {
        if self.draft.set_custom_skin(&skin.id, skin.to_json()) {
            self.skin_hover.cards = None;
            self.display_changed = true;
        }
    }
}

/// Apply only changed fields. Unrelated widget metrics, layout and the
/// original color and label tables must survive editing a skin.
fn tune(skin: &mut Skin, section: &str, key: &str, value: toml::Value) -> Result<(), String> {
    let mut tables = skin
        .extension
        .as_ref()
        .map(|e| e.tables.clone())
        .unwrap_or_default();
    let table = tables
        .entry(section.to_owned())
        .or_insert_with(|| toml::Value::Table(Default::default()));
    table
        .as_table_mut()
        .ok_or("invalid skin table")?
        .insert(key.to_owned(), value);
    let extension = bae_prefs::skin::resolve_extension(tables)?;
    if skin::preset(&skin.base).is_none() {
        skin.base = skin::ADOBE.to_owned();
    }
    skin.extension = Some(std::sync::Arc::new(extension));
    Ok(())
}

impl SettingsDialog {
    fn tune_skin(&mut self, ui: &mut Ui, skin: &mut Skin) {
        use skin::Density;
        let s = skin.style();
        let mut change = None;
        ui.label(RichText::new(tr("Customize Skin")).color(color::TEXT_STRONG));
        let slider = |ui: &mut Ui, label: &str, mut v: f64, range, step: f64, unit: &str| {
            let mut changed = false;
            ui.horizontal(|ui| {
                ui.add_sized(vec2(118., 20.), egui::Label::new(tr(label)));
                let (rect, _) = ui.allocate_exact_size(vec2(176., 20.), egui::Sense::hover());
                changed = crate::widgets::ae_slider(ui, rect, &mut v, range, tr(label)).changed();
                v = (v / step).round() * step;
                ui.label(RichText::new(format!("{v}{unit}")).color(color::ACCENT));
            });
            changed.then_some(v)
        };
        if let Some(radius) = slider(
            ui,
            "Corner Radius",
            f64::from(s.shape.radius.unwrap_or(3)),
            0.0..=16.0,
            1.,
            "",
        ) {
            change = Some(("shape", "radius", toml::Value::Integer(radius as i64)));
        }
        let mut density = match s.shape.density {
            Density::Compact => 0,
            Density::Standard => 1,
            Density::Roomy => 2,
        };
        ui.horizontal(|ui| {
            ui.add_sized(vec2(118., 20.), egui::Label::new(tr("Spacing")));
            if crate::widgets::dropdown(
                ui,
                "skin-density",
                &mut density,
                &[tr("Compact"), tr("Standard"), tr("Roomy")],
                176.,
            )
            .changed()
            {
                let key = ["compact", "standard", "roomy"][density];
                change = Some(("shape", "density", toml::Value::String(key.to_owned())));
            }
        });
        if let Some(size) = slider(
            ui,
            "Interface Font Size",
            f64::from(s.font.size),
            f64::from(s.font.small.max(11.))..=16.0,
            0.5,
            "",
        ) {
            change = Some(("font", "size", toml::Value::Float(size)));
        }
        if let Some(percent) = slider(
            ui,
            "Panel Opacity",
            f64::from(s.background.opacity) * 100.,
            80.0..=100.0,
            1.,
            "%",
        ) {
            change = Some(("background", "opacity", toml::Value::Float(percent / 100.)));
        }
        if let Some((section, key, value)) = change {
            match tune(skin, section, key, value) {
                Ok(()) => self.store_skin(skin),
                Err(message) => tracing::warn!("skin edit rejected: {message}"),
            }
        }
    }

    /// Name, key colors and the contrast of body text.
    fn custom_skin_editor(&mut self, ui: &mut Ui, mut skin: Skin) {
        ui.horizontal(|ui| {
            self.label(ui, tr("Skin Name:"));
            let mut name = skin.name.clone();
            if ui
                .add(
                    egui::TextEdit::singleline(&mut name)
                        .char_limit(64)
                        .desired_width(200.0),
                )
                .changed()
                && !name.trim().is_empty()
            {
                skin.name = name;
                self.store_skin(&skin);
            }
        });
        ui.horizontal(|ui| {
            for key in KeyColor::ALL {
                let c = skin.key_color(key);
                let rgb = [c.r(), c.g(), c.b()].map(|v| f64::from(v) / 255.0);
                let mut picked = [rgb[0], rgb[1], rgb[2], 1.0];
                let label = tr(key.label());
                ui.label(label);
                let edit = crate::color_picker::color_button(
                    ui,
                    ("skin-key", key.token()),
                    &mut picked,
                    vec2(28.0, 16.0),
                    label,
                    label,
                );
                ui.add_space(8.0);
                use crate::color_picker::ColorEdit;
                let chosen = match edit {
                    ColorEdit::Live(c) | ColorEdit::Commit(c) => Some(c),
                    ColorEdit::Cancel => {
                        if let Some(edit) = self.skin_edit.take() {
                            self.store_skin(&edit.before);
                        }
                        None
                    }
                    ColorEdit::None => None,
                };
                if let Some(c) = chosen {
                    // Each step starts from the skin as it was when the picker
                    // opened, so the family moves once, not step by step.
                    if self.skin_edit.as_ref().is_none_or(|e| e.key != key) {
                        self.skin_edit = Some(SkinEdit {
                            key,
                            before: skin.clone(),
                        });
                    }
                    let mut edited = self
                        .skin_edit
                        .as_ref()
                        .map_or_else(|| skin.clone(), |e| e.before.clone());
                    let to = Color32::from_rgb(
                        (c[0] * 255.0).round() as u8,
                        (c[1] * 255.0).round() as u8,
                        (c[2] * 255.0).round() as u8,
                    );
                    edited.set_key_color(key, to);
                    edited.name = skin.name.clone();
                    self.store_skin(&edited);
                    if matches!(edit, ColorEdit::Commit(_)) {
                        self.skin_edit = None;
                    }
                }
            }
        });
        self.tune_skin(ui, &mut skin);
        let p = &skin.colors;
        let body = [p.panel, p.surface, p.field, p.row, p.selected]
            .into_iter()
            .map(|bg| skin::contrast(p.text, bg))
            .fold(f32::MAX, f32::min);
        let secondary = [p.panel, p.surface, p.row]
            .into_iter()
            .map(|bg| skin::contrast(p.text_dim, bg))
            .fold(f32::MAX, f32::min);
        let line = tr("Text contrast: body {body}:1, secondary {secondary}:1")
            .replace("{body}", &format!("{body:.1}"))
            .replace("{secondary}", &format!("{secondary:.1}"));
        ui.horizontal(|ui| {
            ui.label(RichText::new(line).color(color::TEXT_DIM));
            if body.min(secondary) < AA {
                ui.label(
                    RichText::new(tr("Below WCAG AA (4.5:1)")).color(crate::dialog::ALERT_WARNING),
                );
            }
        });
    }

    /// Adds the skin in `text` (an Import… file) as a custom skin and selects
    /// it; returns its name.
    pub fn import_skin(&mut self, text: &str) -> Result<String, skin::SkinError> {
        let id = skin::new_custom_id(&self.draft);
        Ok(self.import_resolved(Skin::from_toml(&id, text)?))
    }

    /// Select a fully validated file, including its already decoded assets.
    pub fn import_resolved(&mut self, mut imported: Skin) -> String {
        let id = imported.id.clone();
        if imported.name.trim().is_empty() {
            imported.name = tr("Imported Skin").to_owned();
        }
        let name = imported.name.clone();
        self.store_skin(&imported);
        self.skin_edit = None;
        self.set(keys::SKIN, id);
        name
    }

    /// The selected skin for Export…: a file name (without extension) and
    /// the file's text.
    pub fn skin_to_export(&self) -> Option<(String, String)> {
        self.skin_and_stem()
            .map(|(stem, skin)| (stem, skin.to_toml()))
    }

    /// The selected skin including its optional package resources.
    pub fn skin_and_stem(&self) -> Option<(String, Skin)> {
        let id = self.draft.str(keys::SKIN);
        let skin = skin::all(&self.draft).into_iter().find(|s| s.id == id)?;
        let stem: String = skin
            .display_name()
            .chars()
            .map(|c| if "/\\:*?\"<>|".contains(c) { '-' } else { c })
            .collect();
        Some((stem.trim().to_owned(), skin))
    }
}

/// A miniature of this skin, painted on a white texture to keep its own
/// palette even when another skin or a brighter theme is active.
fn card(ui: &mut Ui, skin: &Skin, selected: bool, width: f32) -> egui::Response {
    use egui::{Rect, Sense, Stroke, StrokeKind, WidgetInfo, WidgetType};
    let scale = (width - 10.) / 112.;
    let picture_h = (57. * scale).round();
    let (rect, response) = ui.allocate_exact_size(vec2(width, picture_h + 32.), Sense::click());
    let name = skin.display_name();
    response.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, selected, name));
    if skin.is_custom() {
        crate::a11y::value_source(&response, crate::a11y::VERBATIM_VALUE);
    }
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let painter = ui.painter();
    let border = if selected || response.has_focus() {
        color::ACCENT
    } else if response.hovered() {
        color::TEXT
    } else {
        color::DIVIDER
    };
    painter.rect_filled(
        rect,
        5.,
        if response.hovered() {
            color::HOVER
        } else {
            color::FIELD
        },
    );
    painter.rect_stroke(
        rect,
        5.,
        Stroke::new(if selected { 2. } else { 1. }, border),
        StrokeKind::Inside,
    );

    let p = &skin.colors;
    let style = skin.style();
    let mut mesh = crate::theme::true_color_mesh(ui.ctx());
    let mut tile = |x: f32, y: f32, w: f32, h: f32, color: Color32| {
        let point = |x: f32, y: f32| rect.min + vec2(5. + x * scale, 5. + y * scale);
        let area = Rect::from_min_max(point(x, y), point(x + w, y + h));
        mesh.add_rect_with_uv(
            area,
            Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
            color,
        );
    };
    let rgb = |[r, g, b]: [u8; 3]| Color32::from_rgb(r, g, b);
    let header = style.parts.header_fill.map_or(p.panel, rgb);
    let indicator = style.parts.tab_ink.map_or(p.text, rgb);
    tile(0., 0., 112., 57., p.window);
    tile(0., 0., 35., 34., p.panel);
    tile(36., 0., 76., 34., p.surface);
    tile(0., 0., 112., 7., header);
    tile(3., 3., 15., 1., p.text);
    tile(3., 6., 15., style.parts.tab_line, indicator);
    tile(39., 3., 18., 1., p.text_dim);
    tile(3., 10., 29., 5., p.field);
    for row in 0..3 {
        let y = 18. + 5. * row as f32;
        tile(3., y, 3., 3., skin.labels[row]);
        tile(8., y + 1., [17., 22., 14.][row], 1., p.text);
    }
    tile(50., 9., 48., 23., p.field);
    tile(61., 15., 26., 11., p.accent_dim);
    tile(68., 18., 12., 5., p.accent);
    tile(0., 35., 112., 22., p.surface);
    for row in 0..3 {
        let y = 39. + 6. * row as f32;
        tile(0., y, 35., 5., p.row);
        tile(3., y + 2., [16., 21., 13.][row], 1., p.text_dim);
        tile(
            [39., 54., 46.][row],
            y,
            [49., 52., 24.][row],
            4.,
            skin.labels[[7, 4, 0][row]],
        );
    }
    tile(63., 35., 1., 22., p.playhead);
    tile(61., 35., 5., 3., p.playhead);
    painter.add(egui::Shape::mesh(mesh));

    let mut job = egui::text::LayoutJob::simple_singleline(
        name.into(),
        crate::theme::small(),
        color::TEXT_STRONG,
    );
    job.wrap.max_width = rect.width() - 12.;
    job.wrap.max_rows = 1;
    let label = ui.fonts_mut(|f| f.layout_job(job));
    let pos = rect.center_bottom() - vec2(0.5 * label.size().x, 14. + 0.5 * label.size().y);
    let elided = label.elided;
    painter.galley(pos, label, color::TEXT_STRONG);
    if elided {
        response.on_hover_text(name)
    } else {
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tuning_round_trips_without_replacing_other_metrics_or_the_base() {
        let source = "skin_version = 2\nbase='nord'\n[parts]\nknob=9";
        let mut custom = Skin::from_toml("custom-1", source).unwrap();
        let colors = custom.colors;
        tune(&mut custom, "shape", "radius", 12_i64.into()).unwrap();
        tune(&mut custom, "font", "size", 14_f64.into()).unwrap();
        tune(&mut custom, "background", "opacity", 0.88_f64.into()).unwrap();
        let saved = Skin::from_json(&custom.id, &custom.to_json()).unwrap();
        assert_eq!(saved.base, "nord");
        assert_eq!(saved.colors, colors);
        assert_eq!(saved.style().parts.knob, 9.);
        assert_eq!(saved.style().shape.radius, Some(12));
        assert_eq!(saved.style().font.size, 14.);
        assert_eq!(saved.style().background.opacity, 0.88);
        assert!(tune(&mut custom, "font", "size", 100_f64.into()).is_err());
        assert_eq!(custom, saved);
    }

    #[test]
    fn hovering_waits_and_does_not_save_or_notify_the_project() {
        let mut dialog = SettingsDialog::default();
        let store = bae_prefs::PrefsStore::default();
        let generation = store.generation();
        dialog.open(Some("appearance"), &store.current());
        assert!(dialog.hover_skin(0., "nord") > 0.);
        assert!(dialog.hover_skin(0.149, "nord") > 0.);
        assert!(dialog.take_display_preview().is_none());
        assert!(dialog.hover_skin(0.150, "codex") > 0.);
        assert!(dialog.take_display_preview().is_none());
        dialog.hover_skin(0.301, "codex");
        store.preview_display(dialog.take_display_preview());
        assert_eq!(store.display().str(keys::SKIN), "codex");
        assert_eq!(store.current().str(keys::SKIN), skin::ADOBE);
        assert_eq!(dialog.draft().str(keys::SKIN), skin::ADOBE);
        dialog.restore_skin();
        store.preview_display(dialog.take_display_preview());
        assert_eq!(store.display().str(keys::SKIN), skin::ADOBE);
        assert_eq!(store.generation(), generation);
    }
}
