//! Performance levels where the user sees them: what each is for, and the window that asks
//! for one when BAE starts with them for the first time. Once, over whatever opens behind it.

use bae_gpu::level::{self, CARD_STEPS, Kind, Level, MEMORY_STEPS, Machine};
use bae_prefs::{Preferences, keys};
use bae_ui::theme::color;
use bae_ui::{dialog, widgets};
use egui::{Align, Key, Layout, RichText, vec2};

use crate::i18n::tr;

const WIDTH: f32 = 440.0;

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
fn is_for(level: Level, machine: Option<Machine>) -> String {
    let unified = machine.is_some_and(|machine| machine.kind == Kind::Unified);
    let steps = if unified { MEMORY_STEPS } else { CARD_STEPS };
    let at = level as usize;
    let text = match (at, unified) {
        (0, false) => {
            "For no graphics card and less than 16 GB of memory, or a card with less than {b} GB."
        }
        (1, false) => {
            "For a graphics card with {a} to {b} GB, or none and 16 GB of memory or more."
        }
        (0, true) => "For less than {b} GB of memory.",
        (4, false) => "For a graphics card with {a} GB and more.",
        (4, true) => "For {a} GB of memory and more.",
        (_, false) => "For a graphics card with {a} to {b} GB.",
        (_, true) => "For {a} to {b} GB of memory.",
    };
    let below = |n: u64| if at == 0 { n } else { n - 1 };
    let from = at.checked_sub(1).map_or(0, |i| steps[i]);
    let to = steps.get(at).map_or(0, |n| below(*n));
    (tr(text).replace("{a}", &from.to_string())).replace("{b}", &to.to_string())
}

fn does(level: Level) -> &'static str {
    tr(match level {
        Level::Low => "Plays at half size, 4K at a quarter, and keeps little.",
        Level::Medium => "4K plays at half size, HD as it is.",
        Level::High => "Plays at the size you choose.",
        Level::VeryHigh => "Keeps more of what it drew: going back and forth is faster.",
        Level::Ultra => "Keeps as much of it as there is room for.",
    })
}

/// What the level `key` of Preferences means on this computer.
pub fn about(key: &str) -> String {
    let machine = level::machine();
    match (key, Level::from_key(key)) {
        ("custom", _) => tr("Your own numbers, below under Details.").to_owned(),
        (_, Some(level)) => {
            // (Sentences follow each other without a space in Chinese.)
            let english = bae_ui::i18n::lang() == bae_ui::Lang::En;
            let gap = if english { " " } else { "" };
            format!("{}{gap}{}", is_for(level, machine), does(level))
        }
        (_, None) => {
            tr("BAE chooses for this computer, and again when it has another card.").to_owned()
        }
    }
}

/// What BAE draws with, in words. `card`: its name.
fn found(card: &str, machine: Machine) -> String {
    let (text, bytes) = match machine.kind {
        Kind::Software => (
            "No graphics card was found: the processor does its work.",
            0,
        ),
        Kind::Integrated => ("{card}, which uses the computer's memory", 0),
        Kind::Card(own) => ("{card}, {n} GB", own),
        Kind::Unified => ("{card}, {n} GB of memory", machine.ram),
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

    /// Draws it; true once it is answered (the button, Enter, Esc or the close button).
    pub fn show(&mut self, ctx: &egui::Context, card: &str, machine: Machine) -> bool {
        let id = egui::Id::new("bae.first-performance-level");
        let title = bae_ui::settings::text("Performance Level");
        let shown = dialog::window(ctx, id, title, |ui| {
            ui.set_width(WIDTH);
            let head = RichText::new(tr("Choose a Performance Level")).size(16.0);
            ui.label(head.color(color::TEXT_STRONG));
            ui.add_space(2.0);
            ui.label(RichText::new(found(card, machine)).color(color::TEXT));
            ui.add_space(8.0);
            for (i, key) in self.keys.iter().enumerate() {
                let label = match *key {
                    "auto" => tr("Automatic (recommended), here: {level}")
                        .replace("{level}", name(Level::of(machine).key())),
                    "custom" => tr("Custom: keep my settings").to_owned(),
                    key => name(key).to_owned(),
                };
                if widgets::radio(ui, self.chosen == i, &label).clicked() {
                    self.chosen = i;
                }
                ui.horizontal(|ui| {
                    ui.add_space(18.0);
                    let text = RichText::new(about(key)).color(color::TEXT_DIM);
                    ui.add(egui::Label::new(text).wrap());
                });
                ui.add_space(4.0);
            }
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(tr(
                    "What you export is the same with every level. You can change it later in Preferences > Memory & CPU.",
                ))
                .wrap(),
            );
            ui.add_space(8.0);
            let started = ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 24.0),
                Layout::right_to_left(Align::Center),
                |ui| {
                    let text = RichText::new(tr("Start")).color(color::TEXT_STRONG);
                    let button = egui::Button::new(text).min_size(vec2(88.0, 22.0));
                    ui.add(button.fill(color::ACCENT_DIM)).clicked()
                },
            );
            let step = |key| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
            let last = self.keys.len() - 1;
            if step(Key::ArrowDown) {
                self.chosen = (self.chosen + 1).min(last);
            }
            if step(Key::ArrowUp) {
                self.chosen = self.chosen.saturating_sub(1);
            }
            started.inner || dialog::keys(ui.ctx(), true) != dialog::Outcome::None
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
        let card = |gb| {
            let kind = Kind::Card(gb * GB);
            Some(Machine { kind, ram: 32 * GB })
        };
        let texts = Level::ALL.map(|level| is_for(level, card(8)));
        assert_eq!(
            texts,
            [
                "For no graphics card and less than 16 GB of memory, or a card with less than 4 GB.",
                "For a graphics card with 4 to 7 GB, or none and 16 GB of memory or more.",
                "For a graphics card with 8 to 11 GB.",
                "For a graphics card with 12 to 23 GB.",
                "For a graphics card with 24 GB and more.",
            ]
        );
        let kind = Kind::Unified;
        let mac = Some(Machine { kind, ram: 16 * GB });
        assert_eq!(is_for(Level::Medium, mac), "For 8 to 15 GB of memory.");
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
