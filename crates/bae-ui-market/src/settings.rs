//! The installed list and the detail page share one registration. Loading
//! disabled packs, including their first preview, stays off the UI thread.
use std::sync::{Arc, OnceLock};

use bae_market::Installed;
use bae_plugin::{DirSource, PackageSource, settings::Controls};
use bae_ui::{
    Accessible as _, dialog, pointers,
    skin::{self, Skin},
    theme::color,
    tr, widgets,
};
use egui::{Align, Layout, RichText, Ui, vec2};
use serde_json::{Value, json};

use crate::{
    panel::{MarketPanel, name_of},
    service::Service,
};

pub(super) fn actor(plugin: &Installed) -> Option<(String, usize)> {
    let index = plugin.manifest.skins.iter().position(|file| {
        let source = DirSource::new(&plugin.path);
        source
            .read_text(&file.file)
            .ok()
            .and_then(|text| Skin::from_toml("", &text).ok())
            .and_then(|s| s.extension)
            .is_some_and(|e| !e.actors.is_empty())
    })?;
    Some((plugin.id().to_owned(), index))
}

pub(super) fn available(plugin: &Installed, actor: Option<usize>) -> bool {
    let m = &plugin.manifest;
    m.ae_plugins.is_empty()
        && m.ae_extensions.is_empty()
        && (!m.settings.is_empty() || actor.is_some())
}

pub(super) struct Editor {
    plugin: Installed,
    actor: Option<usize>,
    ready: Arc<OnceLock<(Controls, Option<Skin>)>>,
}

impl Editor {
    pub(super) fn open(service: &Arc<Service>, plugin: &Installed, actor: Option<usize>) -> Self {
        let editor = Self {
            plugin: plugin.clone(),
            actor,
            ready: Arc::default(),
        };
        let ready = editor.ready.clone();
        let package = plugin.clone();
        service.thread("plugin-settings", move |service| {
            let controls = Controls::new(Some(&service.config), &package.manifest);
            let preview = actor.and_then(|i| {
                let file = package.manifest.skins.get(i)?;
                let id = format!("{}{}/{}", skin::PLUGGED_PREFIX, package.id(), file.id);
                skin::selected_plugin(&id).or_else(|| {
                    bae_plugin::id::check_package_path(&file.file).ok()?;
                    Skin::from_path(&id, &package.path.join(&file.file)).ok()
                })
            });
            let _ = ready.set((controls, preview));
            service.told();
        });
        editor
    }

    fn rows(&self, ui: &mut Ui, service: &Service) {
        let Some((controls, preview)) = self.ready.get() else {
            ui.spinner();
            return;
        };
        let local = &controls.local;
        let revision = local.revision();
        let mut values = controls.values();
        if self.actor.is_some() {
            let size = tr("Size");
            row(
                ui,
                size,
                tr("Scale the Agent and its pointer together."),
                &mut |ui| {
                    pointers::size_control(ui, local, size);
                },
            );
            if let Some(skin) = preview {
                pointers::preview(ui, local, skin);
            }
            let name = tr("Show Name");
            row(
                ui,
                name,
                tr("Show the Agent’s name beside the pointer."),
                &mut |ui| {
                    let mut visible = local.get(pointers::SHOW_NAME).as_bool().unwrap_or(true);
                    if toggle(ui, name, &mut visible) {
                        local.change(&json!({(pointers::SHOW_NAME):visible}), false);
                    }
                },
            );
            values[pointers::SIZE] = Value::Null;
            values[pointers::SHOW_NAME] = Value::Null;
        }
        for item in &self.plugin.manifest.settings {
            let key = item["key"].as_str().unwrap();
            let name = label(&item["name"]);
            row(ui, name, label(&item["help"]), &mut |ui| {
                let mut value = values[key].clone();
                control(ui, item, name, &mut value);
                if value != values[key] && bae_plugin::manifest::valid_setting_value(item, &value) {
                    local.change(&json!({(key):value}), false);
                }
            });
        }
        ui.separator();
        ui.add_space(6.);
        dialog::line(ui, 24., |ui| {
            let width = ui.available_width();
            if width >= 430. {
                dialog::at_x(ui, (width - 210.).min(320.) + 18.);
            }
            if dialog::button(ui, tr("Restore Defaults"), 0.).clicked() {
                local.change(&values, true);
            }
        });
        if revision != local.revision() {
            // A floating editor also needs to wake the viewer and web panels.
            service.told();
            ui.ctx().request_repaint();
        }
    }
}

impl MarketPanel {
    pub(super) fn settings_ui(&mut self, ui: &mut Ui, service: &Arc<Service>) -> bool {
        let mut editor = self.editor.take().unwrap();
        let id = editor.plugin.id();
        let state = service.state();
        let Some(plugin) = state.installed(id) else {
            return false;
        };
        let cover = state
            .catalog
            .as_ref()
            .and_then(|c| c.get(id))
            .and_then(|l| l.cover.clone());
        if !Arc::ptr_eq(&plugin.manifest, &editor.plugin.manifest) {
            let actor = state.actors.get(id).copied();
            if !available(plugin, actor) {
                return false;
            }
            editor = Editor::open(service, plugin, actor);
        }
        drop(state);
        let mut back = false;
        egui::Frame::NONE.inner_margin(14).show(ui, |ui| {
            dialog::line(ui, 36., |ui| {
                back = crate::details::back(ui).clicked();
                ui.add_space(14.);
                let (_, picture) = ui.allocate_space(vec2(38., 30.));
                self.picture(ui, service, cover.as_ref(), picture, 4.);
                ui.add_space(10.);
                let name = name_of(&editor.plugin);
                ui.add(egui::Label::new(RichText::new(name).strong()).truncate())
                    .on_hover_text(name);
            });
            ui.spacing_mut().item_spacing.y = 1.;
            egui::ScrollArea::vertical()
                .id_salt(editor.plugin.id())
                .auto_shrink([false, false])
                .show(ui, |ui| editor.rows(ui, service));
        });
        if !back {
            self.editor = Some(editor);
        }
        true
    }
}

fn label(v: &Value) -> &str {
    let tag = bae_ui::i18n::current_tag();
    let language = tag.split('-').next().unwrap();
    v[tag]
        .as_str()
        .or_else(|| v[language].as_str())
        .or_else(|| v["en"].as_str())
        .unwrap_or_default()
}

fn row(ui: &mut Ui, name: &str, help: &str, control: &mut dyn FnMut(&mut Ui)) {
    let width = ui.available_width();
    let narrow = width < 430.;
    let labels = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing.y = 3.;
        ui.add(egui::Label::new(RichText::new(name).color(color::TEXT_STRONG)).wrap());
        if !help.is_empty() {
            ui.add(egui::Label::new(RichText::new(help).color(color::TEXT_DIM)).wrap());
        }
    };
    ui.separator();
    ui.add_space(4.);
    if narrow {
        ui.vertical(labels);
        dialog::line(ui, 24., control);
    } else {
        dialog::line(ui, 48., |ui| {
            ui.allocate_ui_with_layout(
                vec2((width - 210.).min(320.), 6.),
                Layout::top_down(Align::Max),
                labels,
            );
            ui.add_space(18.);
            control(ui);
        });
    }
    ui.add_space(2.);
}

fn toggle(ui: &mut Ui, name: &str, value: &mut bool) -> bool {
    widgets::switch(ui, value, "")
        .labeled_toggle(egui::WidgetType::Checkbox, name, *value)
        .changed()
}

fn control(ui: &mut Ui, item: &Value, name: &str, value: &mut Value) {
    let width = ui.available_width().min(190.);
    match item["type"].as_str().unwrap() {
        "toggle" => {
            let mut on = value.as_bool().unwrap();
            if toggle(ui, name, &mut on) {
                *value = Value::Bool(on);
            }
        }
        "slider" => {
            let min = item["min"].as_f64().unwrap();
            let max = item["max"].as_f64().unwrap();
            let step = item["step"].as_f64().unwrap();
            let mut v = value.as_f64().unwrap();
            let (_, rect) = ui.allocate_space(vec2((width - 70.).max(60.), 24.));
            if widgets::ae_slider(ui, rect, &mut v, min..=max, name).changed() {
                let steps = ((v - min) / step)
                    .round()
                    .min(((max - min) / step + 1e-8).floor());
                v = (min + steps * step).clamp(min, max);
                *value = Value::from(v);
            }
            ui.add_space(8.);
            let unit = item["unit"].as_str().unwrap_or_default();
            let text = format!("{v:.6}");
            let text = format!("{}{unit}", text.trim_end_matches('0').trim_end_matches('.'));
            ui.add(egui::Label::new(text.as_str()).truncate())
                .on_hover_text(text);
        }
        "choice" => {
            let options = item["options"].as_array().unwrap();
            let names: Vec<_> = options.iter().map(|o| label(&o["name"])).collect();
            let mut index = options.iter().position(|o| o["value"] == *value).unwrap();
            if widgets::dropdown(ui, item["key"].as_str().unwrap(), &mut index, &names, width)
                .changed()
            {
                *value = options[index]["value"].clone();
            }
        }
        "text" => {
            let mut text = value.as_str().unwrap().to_owned();
            if ui
                .add(
                    egui::TextEdit::singleline(&mut text)
                        .char_limit(256)
                        .desired_width(width - 12.),
                )
                .labeled(egui::WidgetType::TextEdit, name)
                .changed()
            {
                *value = Value::String(text);
            }
        }
        "color" => {
            let rgb = bae_ui::color_picker::parse_hex(value.as_str().unwrap()).unwrap();
            let mut bytes = rgb.map(|c| (c * 255.).round() as u8);
            if ui.color_edit_button_srgb(&mut bytes).changed() {
                let [r, g, b] = bytes;
                *value = Value::String(skin::hex(egui::Color32::from_rgb(r, g, b)));
            }
        }
        _ => unreachable!("checked settings"),
    }
}
