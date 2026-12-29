//! The window that asks for a performance level when BAE starts with them for the first time.
//! Once, over whatever opens behind it.

use bae_gpu::level::{self, CARD_STEPS, Kind, Level, MEMORY_STEPS, Machine};
use bae_prefs::{Preferences, keys};
use bae_ui::theme::{self, color};
use bae_ui::{dialog, widgets};
use egui::{Key, RichText, Sense, Ui, vec2};

use crate::i18n::tr;

/// The size of the window's own heading.
const HEAD: f32 = 16.0;

/// The next lower level from now on: what the notice that the graphics memory is not enough
/// offers.
pub(crate) const LOWER: &str = "app.lower_performance_level";

/// The level below the one in effect, if there is one, in `prefs`.
pub fn lower(prefs: &mut Preferences) {
    if let Some(lower) = level::level().lower() {
        prefs.set(keys::PERFORMANCE_LEVEL, lower.key());
        prefs.show_level(&bae_host::prefs::level_details(lower.key()));
    }
}

/// The name of the level `key`, as Preferences have it.
fn name(key: &str) -> &'static str {
    bae_ui::settings::text(match key {
        "low" => "Low",
        "medium" => "Medium",
        "high" => "High",
        "very_high" => "Very High",
        "ultra" => "Ultra",
        "custom" => "Custom",
        _ => "Automatic",
    })
}

/// Which computers `level` is for.
fn is_for(level: Level, machine: Machine) -> String {
    let unified = machine.kind == Kind::Unified;
    let steps = if unified { MEMORY_STEPS } else { CARD_STEPS };
    let at = level as usize;
    let text = match at {
        0 if unified => "Less than {b} GB of memory",
        0 => "No graphics card, or less than {b} GB",
        4 => "{a} GB and more",
        _ => "{a} to {b} GB",
    };
    let from = at.checked_sub(1).map_or(0, |i| steps[i]);
    let to = steps
        .get(at)
        .map_or(0, |n| if at == 0 { *n } else { n - 1 });
    (tr(text).replace("{a}", &from.to_string())).replace("{b}", &to.to_string())
}

/// What BAE draws with, in words. `card`: its name.
fn found(card: &str, machine: Machine) -> String {
    let (text, bytes) = match machine.kind {
        Kind::Software => ("No graphics card was found", 0),
        Kind::Card(own) => ("{card}, {n} GB", own),
        Kind::Integrated | Kind::Unified => ("{card}, {n} GB of memory", machine.ram),
    };
    let n = level::gb(bytes).to_string();
    tr(text).replace("{card}", card).replace("{n}", &n)
}

/// The window while it is open.
#[derive(Debug, Clone)]
pub struct FirstLevel {
    keys: Vec<&'static str>,
    chosen: usize,
}

impl FirstLevel {
    /// `None`: it was asked before.
    pub fn new(prefs: &Preferences) -> Option<Self> {
        if prefs.bool(keys::LEVEL_ASKED) {
            return None;
        }
        let mut all = vec!["auto"];
        all.extend(Level::ALL.map(Level::key));
        let now = prefs.str(keys::PERFORMANCE_LEVEL);
        // (Whoever had set the graphics memory before there were levels.)
        if now == "custom" {
            all.push("custom");
        }
        let chosen = all.iter().position(|key| *key == now).unwrap_or(0);
        Some(FirstLevel { keys: all, chosen })
    }

    /// What was chosen, and that it need not be asked again.
    pub fn answer(&self, prefs: &mut Preferences) {
        let key = self.keys[self.chosen];
        if key != "custom" {
            prefs.set(keys::PERFORMANCE_LEVEL, key);
            prefs.show_level(&bae_host::prefs::level_details(key));
        }
        prefs.set(keys::LEVEL_ASKED, true);
    }

    /// A line for each: its name, and whom it is for.
    fn lines(&self, machine: Machine) -> Vec<(String, String)> {
        let line = |key: &&'static str| match (*key, Level::from_key(key)) {
            (_, Some(level)) => (name(key).to_owned(), is_for(level, machine)),
            ("custom", _) => (tr("Keep my settings").to_owned(), String::new()),
            _ => (
                tr("Automatic (recommended)").to_owned(),
                tr("This computer: {level}").replace("{level}", name(Level::of(machine).key())),
            ),
        };
        self.keys.iter().map(line).collect()
    }

    /// Draws it; true once it is answered (the button, Enter, Esc or the close button).
    pub fn show(&mut self, ctx: &egui::Context, card: &str, machine: Machine) -> bool {
        let id = egui::Id::new("bae.first-performance-level");
        let lines = self.lines(machine);
        let shown = dialog::window(ctx, id, bae_platform::APP_NAME, |ui| {
            let width = |ui: &Ui, text: &str| {
                let font = theme::body();
                let galley = ui
                    .painter()
                    .layout_no_wrap(text.to_owned(), font, color::TEXT);
                galley.size().x.ceil()
            };
            ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
            let head = RichText::new(tr("Choose a Performance Level")).size(HEAD);
            ui.label(head.color(color::TEXT_STRONG));
            ui.label(RichText::new(found(card, machine)).color(color::TEXT_DIM));
            ui.add_space(8.0);
            // Whom they are for begins where the longest name ends.
            let names = lines.iter().map(|line| width(ui, &line.0));
            let column = names.fold(0.0, f32::max) + 48.0;
            for (i, (name, whom)) in lines.iter().enumerate() {
                ui.horizontal(|ui| {
                    let left = ui.cursor().left();
                    let mut chosen = widgets::radio(ui, self.chosen == i, name).clicked();
                    ui.add_space(left + column - ui.cursor().left());
                    let whom = RichText::new(whom).color(color::TEXT_DIM);
                    let whom = egui::Label::new(whom).selectable(false);
                    chosen |= ui.add(whom.sense(Sense::click())).clicked();
                    if chosen {
                        self.chosen = i;
                    }
                });
            }
            ui.add_space(10.0);
            let foot = tr("Exports are the same. You can change it in Preferences.");
            let mut started = false;
            ui.horizontal(|ui| {
                ui.label(RichText::new(foot).color(color::TEXT_DIM));
                ui.add_space(16.0);
                let text = RichText::new(tr("Start Using BAE")).color(color::TEXT_STRONG);
                let button = egui::Button::new(text).min_size(vec2(88.0, dialog::CONTROL_H));
                started = ui.add(button.fill(color::ACCENT_DIM)).clicked();
            });
            let step = |key| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
            if step(Key::ArrowDown) {
                self.chosen = (self.chosen + 1).min(lines.len() - 1);
            }
            if step(Key::ArrowUp) {
                self.chosen = self.chosen.saturating_sub(1);
            }
            started || dialog::keys(ui.ctx(), true) != dialog::Outcome::None
        });
        shown.unwrap_or_else(|| dialog::closed_by_title_bar(ctx, id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1 << 30;

    #[test]
    fn every_level_says_which_computers_it_is_for() {
        let kind = Kind::Card(8 * GB);
        let ram = 32 * GB;
        let texts = Level::ALL.map(|level| is_for(level, Machine { kind, ram }));
        assert_eq!(
            texts,
            [
                "No graphics card, or less than 4 GB",
                "4 to 7 GB",
                "8 to 11 GB",
                "12 to 23 GB",
                "24 GB and more",
            ]
        );
        let kind = Kind::Unified;
        assert_eq!(is_for(Level::Medium, Machine { kind, ram }), "8 to 15 GB");
        let first = FirstLevel::new(&Preferences::default()).unwrap();
        let lines = first.lines(Machine {
            kind: Kind::Card(8 * GB),
            ram,
        });
        assert_eq!(lines[0].1, "This computer: High");
        assert_eq!(lines.len(), 6);
    }

    #[test]
    fn it_is_asked_once_and_keeps_what_somebody_set_before() {
        let mut prefs = Preferences::default();
        let first = FirstLevel::new(&prefs).unwrap();
        assert_eq!(first.keys[first.chosen], "auto");
        assert!(!first.keys.contains(&"custom"));
        first.answer(&mut prefs);
        assert_eq!(prefs.str(keys::PERFORMANCE_LEVEL), "auto");
        assert!(FirstLevel::new(&prefs).is_none());

        let mut prefs = Preferences::default();
        prefs.set(keys::MAX_GPU_MEMORY_PERCENT, 95);
        let first = FirstLevel::new(&prefs).unwrap();
        assert_eq!(first.keys[first.chosen], "custom");
        first.answer(&mut prefs);
        assert_eq!(prefs.int(keys::MAX_GPU_MEMORY_PERCENT), 95);
        assert_eq!(prefs.str(keys::PERFORMANCE_LEVEL), "custom");
    }
}
