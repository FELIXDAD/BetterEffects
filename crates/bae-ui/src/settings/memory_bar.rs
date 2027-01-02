//! Memory & CPU ▸ GPU Memory: who has how much of it, as one bar with a number for each.

use egui::{Color32, Rect, RichText, Sense, Ui, pos2, vec2};

use super::tr;
use crate::a11y::Accessible as _;
use crate::theme::{self, color};

/// One color for each, told apart by the color-blind, too, on the dialog's ground; the rest
/// of the bar is free.
const COLORS: [Color32; 3] = [
    color::ACCENT,
    Color32::from_rgb(0x19, 0x9e, 0x70),
    Color32::from_rgb(0xc9, 0x85, 0x00),
];
const HEIGHT: f32 = 12.0;
/// Between two parts.
const GAP: f32 = 2.0;

/// What the bar shows, in bytes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MemoryBar {
    /// The whole bar; 0: not known yet.
    pub total: u64,
    /// At most three: each a name, how much, and what the pointer on it says besides.
    pub parts: Vec<(String, u64, String)>,
    /// What nobody has, with its name, where that is known.
    pub free: Option<(String, u64)>,
}

impl MemoryBar {
    /// Round the endpoints, so adjacent amounts at one decimal add up to the total.
    pub fn gib(from: u64, bytes: u64) -> f64 {
        let tenths = |n: u64| (n as f64 * 10. / (1_u64 << 30) as f64).round();
        (tenths(from.saturating_add(bytes)) - tenths(from)) / 10.
    }

    fn amount(&self, index: usize, bytes: u64) -> f64 {
        let from = self.parts[..index]
            .iter()
            .fold(0u64, |sum, p| sum.saturating_add(p.1));
        Self::gib(from, bytes)
    }

    /// Where the parts are in a bar of `width`: from and to.
    fn places(&self, width: f32) -> Vec<(f32, f32)> {
        let mut from = 0.0;
        let mut out = Vec::new();
        for (_, bytes, _) in &self.parts {
            let share = *bytes as f64 / self.total.max(1) as f64;
            // (Something is seen of the smallest, and nothing leaves the bar.)
            let least = if *bytes > 0 { 2.0 } else { 0.0 };
            let to = (from + (share as f32 * width).max(least)).min(width);
            out.push((from, to));
            from = to;
        }
        out
    }

    /// The bar with the whole at its end, and the numbers below it, from `left` on.
    pub(super) fn show(&self, ui: &mut Ui, left: f32) {
        let whole = match self.total {
            0 => "—".to_owned(),
            total => format!("{:.1} GiB", Self::gib(0, total)),
        };
        let row = ui.spacing().interact_size.y;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), row), Sense::hover());
        let galley = (ui.painter()).layout_no_wrap(whole, theme::body(), color::TEXT);
        let at = pos2(
            rect.right() - galley.size().x,
            rect.center().y - galley.size().y / 2.0,
        );
        let right = at.x - 10.0;
        ui.painter().galley(at, galley, color::TEXT);
        let top = rect.center().y - HEIGHT / 2.0;
        let bar = Rect::from_min_max(pos2(rect.left() + left, top), pos2(right, top + HEIGHT));
        ui.painter().rect_filled(bar, 3.0, color::FIELD);
        for (i, (from, to)) in self.places(bar.width()).into_iter().enumerate() {
            let part = Rect::from_min_max(
                pos2(bar.left() + from, bar.top()),
                pos2(bar.left() + (to - GAP).max(from), bar.bottom()),
            );
            ui.painter().rect_filled(part, 3.0, COLORS[i.min(2)]);
            // (Easier to hit than it is high.)
            let id = ui.id().with(("bae.memory-bar", i));
            let over = ui.interact(part.expand2(vec2(0.0, 5.0)), id, Sense::hover());
            over.on_hover_text(self.said(i));
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            ui.add_space(left);
            for (i, (name, bytes, _)) in self.parts.iter().enumerate() {
                let (mark, _) = ui.allocate_exact_size(vec2(8.0, row), Sense::hover());
                let mark = Rect::from_center_size(mark.center(), vec2(8.0, 8.0));
                ui.painter().rect_filled(mark, 2.0, COLORS[i.min(2)]);
                let text = ui.label(format!("{name} {:.1}", self.amount(i, *bytes)));
                text.on_hover_text(self.said(i));
                ui.add_space(12.0);
            }
            if let Some((name, bytes)) = &self.free {
                ui.label(
                    RichText::new(format!(
                        "{name} {:.1}",
                        self.amount(self.parts.len(), *bytes)
                    ))
                    .color(color::TEXT_DIM),
                );
            }
        });
    }

    /// Part `i` in words.
    fn said(&self, i: usize) -> String {
        let (name, bytes, more) = &self.parts[i];
        let own = format!("{name}: {:.1} GiB", self.amount(i, *bytes));
        match more.is_empty() {
            true => own,
            false => format!("{own}\n{more}"),
        }
    }
}

/// The row of the bar, its label in a column of `column`.
pub(super) fn row(ui: &mut Ui, column: f32, bar: &MemoryBar) {
    let gap = ui.spacing().item_spacing.x;
    let label = tr("GPU Memory:");
    let y = ui.cursor().top();
    let size = vec2(column, ui.spacing().interact_size.y);
    let place = Rect::from_min_size(pos2(ui.max_rect().left(), y), size);
    let galley = (ui.painter()).layout_no_wrap(label.to_owned(), theme::body(), color::TEXT);
    let at = pos2(place.left(), place.center().y - galley.size().y / 2.0);
    ui.painter().galley(at, galley, color::TEXT);
    ui.interact(place, ui.id().with("bae.memory-bar"), Sense::hover())
        .labeled(egui::WidgetType::Label, label);
    bar.show(ui, column + gap);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_add_up_at_the_precision_shown() {
        let mib = 1u64 << 20;
        // Independent rounding would show 0.4 + 1.6 for this 1.9 GiB card.
        let bar = MemoryBar {
            total: 1960 * mib,
            parts: vec![(String::new(), 370 * mib, String::new())],
            free: Some((String::new(), 1590 * mib)),
        };
        assert_eq!(MemoryBar::gib(0, bar.total), 1.9);
        assert_eq!(bar.amount(0, 370 * mib), 0.4);
        assert_eq!(bar.amount(1, 1590 * mib), 1.5);
        assert!(bar.said(0).contains("0.4 GiB"));
    }

    #[test]
    fn the_parts_fill_the_bar_as_they_fill_the_card() {
        let part = |bytes| (String::new(), bytes, String::new());
        let bar = MemoryBar {
            total: 800,
            parts: vec![part(200), part(0), part(400)],
            free: None,
        };
        assert_eq!(bar.places(80.0), [(0.0, 20.0), (20.0, 20.0), (20.0, 60.0)]);
        // The least of all is still seen; more than there is stays inside.
        let bar = MemoryBar {
            total: 1000,
            parts: vec![part(1), part(5000)],
            free: None,
        };
        assert_eq!(bar.places(100.0), [(0.0, 2.0), (2.0, 100.0)]);
        assert!(MemoryBar::default().places(100.0).is_empty());
    }
}
