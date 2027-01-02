//! Changes are sampled after a UI pass only for visible, subscribed views.
//! No timer, polling script or serialization of an unchanged selection.

use bae_agent::Selection;
use bae_model::{PrimPath, Stage, Time};
use bae_script::ProjectAccess;
use bae_ui::{i18n, theme};
use bae_ui_motion::{Session, SharedSession};
use serde_json::{Value, json};
use wry::WebView;

const PROJECT: u8 = 1;
const SELECTION: u8 = 2;
const TIME: u8 = 4;
const LOOK: u8 = 8;
const SETTINGS: u8 = 16;

type Appearance = (i18n::Lang, u64, theme::Appearance, bool, u32);

#[derive(Default)]
pub(super) struct Events {
    pub(super) density: f32,
    mask: u8,
    settings_revision: u64,
    initial: u8,
    revision: Option<u64>,
    selection: Option<Selection>,
    clock: Option<(Option<PrimPath>, Option<Time>, bool)>,
    look: Option<Appearance>,
}

fn same(a: &Selection, b: &Session) -> bool {
    a.comp == b.active_comp
        && a.layers == b.selected_layers
        && a.properties == b.selected_props
        && a.effects == b.selected_effects
        && a.project_items == b.selected_items
        && a.keyframes.len() == b.selected_keys.len()
        && a.keyframes
            .iter()
            .zip(&b.selected_keys)
            .all(|((p, a, t), k)| *p == k.path && *a == k.attr && *t == k.time)
}

pub(super) fn selection(stage: &Stage, s: &Selection) -> Value {
    let mut result = bae_agent::selection_json(stage, s);
    result["time"] = json!(s.time);
    if let Some(keys) = result["keyframes"].as_array_mut() {
        for (key, (_, _, time)) in keys.iter_mut().zip(&s.keyframes) {
            key["time"] = json!(time);
        }
    }
    result
}

impl Events {
    pub(super) fn appearance(&self) -> Value {
        use theme::color::*;
        let hex = |c: egui::Color32| format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
        json!({
            "language":i18n::lang().tag(),
            "radius":theme::metrics::CONTROL_RADIUS, "fontSize":theme::metrics::FONT_SIZE,
            "density":self.density,
            "colors":{"background":hex(theme::shade(PANEL)), "field":hex(theme::shade(FIELD)),
                "text":hex(theme::shade_text(TEXT)), "accent":hex(theme::shade(ACCENT)),
                "surface":hex(theme::shade(TIMELINE_BG)), "border":hex(theme::shade(DIVIDER)),
                "textDim":hex(theme::shade_text(TEXT_DIM)), "hover":hex(theme::shade(HOVER)),
                "selected":hex(theme::shade(ROW_SELECTED)),
                "warning":hex(theme::shade(bae_ui::dialog::ALERT_WARNING)),
                "error":hex(theme::shade(bae_ui::dialog::ALERT_ERROR))}
        })
    }

    pub(super) fn initial_pending(&self) -> bool {
        self.initial & self.mask != 0
    }

    pub(super) fn listen(
        &mut self,
        access: ProjectAccess,
        request: &Value,
    ) -> Result<Value, String> {
        let bit = match request["name"].as_str() {
            Some("appearanceChanged") => LOOK,
            Some("settingsChanged") => SETTINGS,
            _ if access == ProjectAccess::None => {
                return Err("project read permission required".into());
            }
            Some("projectChanged") => PROJECT,
            Some("selectionChanged") => SELECTION,
            Some("timeChanged") => TIME,
            _ => return Err("unknown panel event".into()),
        };
        if request["enabled"] == true {
            self.mask |= bit;
            self.initial |= bit;
        } else {
            self.mask &= !bit;
            self.initial &= !bit;
        }
        Ok(Value::Null)
    }

    pub(super) fn observe(
        &mut self,
        web: &WebView,
        stage: &Stage,
        app: &bae_app::App,
        visible: bool,
        settings: Option<&bae_plugin::settings::Controls>,
    ) {
        if self.mask == 0 {
            return;
        }
        if !visible {
            self.initial = self.mask;
            return;
        }
        let initial = std::mem::take(&mut self.initial);
        let send = |name: &str, detail: Value| {
            let _ = web.evaluate_script(&format!(
                "dispatchEvent(new CustomEvent('{name}',{{detail:{detail}}}))"
            ));
        };
        if self.mask & SETTINGS != 0 {
            let revision = settings.map_or(0, |s| s.local.revision());
            if initial & SETTINGS != 0 || self.settings_revision != revision {
                self.settings_revision = revision;
                send(
                    "settingsChanged",
                    settings.map_or_else(|| json!({}), |s| s.values()),
                );
            }
        }
        if self.mask & LOOK != 0 {
            let now = (
                i18n::lang(),
                theme::skin_generation(),
                theme::appearance(),
                theme::accessible_contrast(),
                self.density.to_bits(),
            );
            if self.look.replace(now) != Some(now) || initial & LOOK != 0 {
                send("appearanceChanged", self.appearance());
            }
        }
        if self.mask & PROJECT != 0 {
            let before = self.revision.replace(stage.revision());
            if before != self.revision || initial & PROJECT != 0 {
                let full = initial & PROJECT != 0
                    || before.is_none_or(|r| stage.changes_since(r).is_none());
                send(
                    "projectChanged",
                    json!({"full":full,"revision":stage.revision()}),
                );
            }
        }
        if self.mask & (SELECTION | TIME) == 0 {
            return;
        }
        let Some(shared) = app.resource::<SharedSession>() else {
            return;
        };
        let s = shared.lock();
        let selection_changed = self.mask & SELECTION != 0
            && (initial & SELECTION != 0
                || self.selection.as_ref().is_none_or(|old| !same(old, &s)));
        let time = s.active_comp.as_ref().map(|p| s.time(p));
        let playing = s.is_playing();
        let changed = self.mask & TIME != 0
            && (initial & TIME != 0
                || self
                    .clock
                    .as_ref()
                    .is_none_or(|(c, t, p)| *c != s.active_comp || *t != time || *p != playing));
        if changed {
            self.clock = Some((s.active_comp.clone(), time, playing));
        }
        drop(s);
        if selection_changed {
            let selected = crate::shell::agent_selection(
                bae_ui::workspace::MOTION,
                shared.craft().selection(),
            );
            send("selectionChanged", selection(stage, &selected));
            self.selection = Some(selected);
        }
        if changed && let Some((comp, time, playing)) = &self.clock {
            send(
                "timeChanged",
                json!({"comp":comp,"time":time,"playing":playing}),
            );
        }
    }
}
