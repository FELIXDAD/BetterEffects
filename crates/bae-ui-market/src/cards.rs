//! The plug-ins there are, as cards with their picture.

use std::sync::Arc;

use bae_market::{Address, Listing};
use bae_ui::icons::{self, Icon};
use bae_ui::theme::{self, color};
use bae_ui::{Accessible as _, dialog, tr, widgets};
use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::panel::{MarketPanel, PAD};
use crate::place::{self, Place};
use crate::service::Service;
use crate::shelves::{self, On};

const GAP: f32 = 14.0;
const NARROWEST: f32 = 214.0;
/// Below the picture: the name, two lines of what it is, who made it, and where it is.
const TEXT_H: f32 = 122.0;
const RADIUS: f32 = 6.0;

/// What the button of a plug-in is for now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Offer {
    Install,
    Update,
    /// So much of it is here.
    Working(f32),
    There,
    /// It came with BAE.
    BuiltIn,
    Disabled,
}

pub(crate) fn offer(service: &Service, id: &str) -> Offer {
    let state = service.state();
    if let Some(job) = state.jobs.get(id) {
        return Offer::Working(job.progress());
    }
    match state.installed(id) {
        None => Offer::Install,
        Some(_) if state.update(id).is_some() => Offer::Update,
        Some(there) if !there.enabled => Offer::Disabled,
        Some(there) if there.built_in => Offer::BuiltIn,
        Some(_) => Offer::There,
    }
}

/// The same for a repository.
fn offer_from(service: &Service, address: &Address) -> Offer {
    let state = service.state();
    if let Some(job) = state.jobs.get(&address.repository.key()) {
        return Offer::Working(job.progress());
    }
    match state.installed_from(&address.repository) {
        // (A version somebody names may be another one.)
        Some(_) if address.tag.is_none() => Offer::There,
        _ => Offer::Install,
    }
}

/// The author distributes the plug-in. Open only the address in the signed catalog.
pub(crate) fn website_button(ui: &mut Ui, site: &str, name: &str) {
    let text = tr("Visit Website");
    let button = dialog::pill(ui, text, true, true);
    if button
        .labeled(egui::WidgetType::Button, &format!("{text} {name}"))
        .on_hover_text(site)
        .clicked()
    {
        ui.ctx().open_url(egui::OpenUrl::new_tab(site));
    }
}

/// The button for `offer`, its right edge at `right`: whether it was clicked.
pub(crate) fn offer_button(ui: &mut Ui, offer: Offer, name: &str) -> bool {
    match offer {
        Offer::Install | Offer::Update => {
            let text = match offer {
                Offer::Install => "Install",
                _ => "Update",
            };
            let button = dialog::pill(ui, tr(text), true, true);
            button
                .labeled(egui::WidgetType::Button, &format!("{} {name}", tr(text)))
                .clicked()
        }
        Offer::Working(part) => {
            let (rect, resp) =
                ui.allocate_exact_size(vec2(64.0, dialog::CONTROL_H), Sense::click());
            let resp = resp.labeled(egui::WidgetType::Button, &format!("{} {name}", tr("Stop")));
            let p = ui.painter();
            let bar = Rect::from_center_size(rect.center(), vec2(64.0, 6.0));
            p.rect_filled(bar, 3.0, color::FIELD);
            let mut done = bar;
            done.set_width(bar.width() * part.clamp(0.04, 1.0));
            p.rect_filled(done, 3.0, color::ACCENT);
            if resp.hovered() {
                resp.clone().on_hover_text(tr("Stop"));
            }
            ui.ctx().request_repaint_after_secs(0.1);
            resp.clicked()
        }
        Offer::There | Offer::BuiltIn | Offer::Disabled => {
            let there = offer != Offer::Disabled;
            let text = tr(match offer {
                Offer::There => "Installed",
                Offer::BuiltIn => "Comes with BAE",
                _ => "Disabled",
            });
            let galley =
                ui.painter()
                    .layout_no_wrap(text.to_owned(), theme::body(), Color32::WHITE);
            let mark = if there { 16.0 } else { 0.0 };
            let size = vec2(galley.size().x + mark, dialog::CONTROL_H);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let p = ui.painter();
            if there {
                let check =
                    Rect::from_center_size(rect.left_center() + vec2(5.0, 0.0), vec2(11.0, 11.0));
                icons::paint(p, check, Icon::Checkmark, color::CACHE_GREEN);
            }
            let at = pos2(rect.left() + mark, rect.center().y - galley.size().y / 2.0);
            p.galley_with_override_text_color(at, galley, color::TEXT_DIM);
            false
        }
    }
}

impl MarketPanel {
    /// Does what [`offer_button`] was clicked for.
    pub(crate) fn take(service: &Arc<Service>, offer: Offer, id: &str) {
        match offer {
            Offer::Install | Offer::Update => service.install(id),
            Offer::Working(_) => service.stop(id),
            Offer::There | Offer::BuiltIn | Offer::Disabled => {}
        }
    }

    pub(crate) fn cards_ui(&mut self, ui: &mut Ui, service: &Arc<Service>, on: On) {
        let (catalog, looking, offline) = {
            let state = service.state();
            (state.catalog.clone(), state.looking, state.offline.clone())
        };
        let area = ui.max_rect().shrink2(vec2(PAD, 0.0));
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(area));
        let ui = &mut ui;
        ui.add_space(12.0);
        if let Some(offline) = &offline {
            match catalog.as_ref().map(|c| c.published.as_str()) {
                Some(date) if offline.away => away_ui(ui, service, date),
                date => offline_ui(ui, service, &offline.why, date),
            }
        }
        let address = Address::parse(&self.search);
        let is_address = !matches!(address, Ok(None));
        match address {
            Ok(Some(address)) => address_ui(ui, service, &address),
            Err(problem) => strip(ui, |ui| {
                ui.add(egui::Label::new(problem.sentence()).wrap());
            }),
            Ok(None) => {}
        }
        let Some(catalog) = catalog else {
            if looking {
                empty(ui, tr("Asking the plug-in market..."));
            } else if offline.is_none() {
                empty(ui, tr("The plug-in market is empty."));
            }
            return;
        };
        let groups = shelves::groups(&catalog);
        let mut found = catalog.search(&self.search, None);
        found.retain(|listing| on.has(&groups, &listing.places()));
        if self.search.trim().is_empty() {
            // (What is not there yet comes first: the rest is found where it is used.)
            let state = service.state();
            let ours = |l: &&Listing| state.installed(&l.id).is_some_and(|i| i.built_in);
            let (ours, others): (Vec<_>, Vec<_>) = found.into_iter().partition(ours);
            found = others.into_iter().chain(ours).collect();
        }
        if found.is_empty() {
            if !is_address {
                let text = tr(
                    "Nothing was found. The address of a repository on GitHub can be pasted here, too.",
                );
                empty(ui, text);
            }
            return;
        }
        let width = (ui.available_width() - 10.0).max(0.0);
        let columns = (((width + GAP) / (NARROWEST + GAP)).floor() as usize).max(1);
        let card = (width - GAP * (columns - 1) as f32) / columns as f32;
        let picture_h = (card * 9.0 / 16.0).round();
        let extra = if self.stacked {
            dialog::CONTROL_H + 4.0
        } else {
            0.0
        };
        let size = vec2(card, picture_h + TEXT_H + extra);
        let rows = found.len().div_ceil(columns);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .id_salt(("market cards", on))
            .show_viewport(ui, |ui, view| {
                let height = rows as f32 * (size.y + GAP) + 6.0;
                let (all, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                for (n, listing) in found.iter().enumerate() {
                    let at = vec2(
                        (n % columns) as f32 * (size.x + GAP),
                        (n / columns) as f32 * (size.y + GAP),
                    );
                    // (Only what is to be seen: pictures are fetched when they are.)
                    if at.y + size.y < view.top() || at.y > view.bottom() {
                        continue;
                    }
                    let rect = Rect::from_min_size(all.min + at, size);
                    self.card_ui(ui, service, listing, rect, picture_h);
                }
            });
    }

    fn card_ui(
        &mut self,
        ui: &mut Ui,
        service: &Arc<Service>,
        listing: &Listing,
        rect: Rect,
        picture_h: f32,
    ) {
        let id = ui.id().with(("market card", &listing.id));
        let name = listing.name.get();
        let resp = ui.interact(rect, id, Sense::click());
        let resp = resp.labeled(egui::WidgetType::Button, name);
        let hovered = ui.rect_contains_pointer(rect);
        let p = ui.painter();
        p.rect_filled(
            rect,
            RADIUS,
            if hovered {
                color::ROW
            } else {
                color::TIMELINE_BG
            },
        );
        let edge = if hovered {
            color::UNDERLINE
        } else {
            color::FIELD_BORDER
        };
        let mut picture = rect;
        picture.set_height(picture_h);
        self.picture(
            ui,
            service,
            listing.cover.as_ref(),
            picture.shrink(1.0),
            RADIUS - 1.0,
        );
        ui.painter()
            .rect_stroke(rect, RADIUS, Stroke::new(1.0, edge), StrokeKind::Inside);
        let text = Rect::from_min_max(pos2(rect.left(), picture.bottom()), rect.max)
            .shrink2(vec2(11.0, 9.0));
        // On a narrow panel the title has its own line.
        let offer = offer(service, &listing.id);
        let mut row = text;
        row.set_height(dialog::CONTROL_H);
        let mut title = row;
        if self.stacked {
            row = row.translate(vec2(0., dialog::CONTROL_H + 4.));
        }
        let mut buttons = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(row)
                .id_salt(&listing.id)
                .layout(if self.stacked {
                    egui::Layout::left_to_right(egui::Align::Center)
                } else {
                    egui::Layout::right_to_left(egui::Align::Center)
                }),
        );
        let taken = if let Some(site) = listing.website() {
            website_button(&mut buttons, site, name);
            false
        } else {
            offer_button(&mut buttons, offer, name)
        };
        if !self.stacked {
            title.max.x = buttons.min_rect().left() - 8.;
        }
        let bold = theme::bold(ui.ctx(), 12.5).unwrap_or_else(theme::body);
        let p = ui.painter();
        clipped(&resp, p, title, name, bold, color::TEXT_STRONG);
        let speed = service.state().jobs.get(&listing.id).map(|job| job.speed());
        let failed = service.state().failed.get(&listing.id).cloned();
        let (words, ink) = match &failed {
            Some(problem) => (problem.as_str(), color::TRAFFIC_CLOSE),
            None => (
                speed.as_deref().unwrap_or_else(|| listing.summary.get()),
                color::TEXT,
            ),
        };
        let about = lines(p, words, text.width(), 2, ink);
        p.galley(pos2(text.left(), row.bottom() + 5.0), about, ink);
        let mut by = byline(service, listing);
        if listing.sealed {
            by += &format!(" · {}", tr("Source Not Public"));
        }
        let mut foot = text;
        foot.min.y = text.bottom() - dialog::CONTROL_H + 4.0;
        let mut by_row = text;
        by_row.max.y = foot.top() - 5.;
        by_row.min.y = by_row.max.y - ui.fonts_mut(|f| f.row_height(&theme::small()));
        clipped(&resp, p, by_row, &by, theme::small(), color::TEXT_DIM);
        let mut foot = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(foot)
                .id_salt((&listing.id, "where"))
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        self.where_ui(&mut foot, service, listing);
        if taken {
            Self::take(service, offer, &listing.id);
        } else if resp.clicked() {
            self.open(&listing.id);
        }
    }
}

impl MarketPanel {
    /// The last line of a card: where it is or will be, and the button for its kind.
    fn where_ui(&mut self, ui: &mut Ui, service: &Arc<Service>, listing: &Listing) {
        if let Some(site) = listing.website() {
            line_ui(ui, site, color::TEXT_DIM);
            return;
        }
        let name = listing.name.get();
        let there = service.state().installed(&listing.id).cloned();
        #[cfg(target_os = "linux")]
        if place::panels_only(listing) {
            line_ui(ui, tr(crate::PANEL_UNAVAILABLE), color::TEXT_DIM);
            return;
        }
        let Some(there) = there else {
            let text = tr("Will be in {place}");
            let text = text.replace("{place}", &place::destination(listing));
            line_ui(ui, &text, color::TEXT_DIM);
            return;
        };
        if !there.enabled {
            let enable = dialog::pill(ui, tr("Enable"), false, true);
            let label = format!("{} {name}", tr("Enable"));
            if enable.labeled(egui::WidgetType::Button, &label).clicked() {
                service.enable(&listing.id, true);
            }
            if there.too_slow {
                line_ui(ui, tr(TOO_SLOW), color::TRAFFIC_CLOSE);
            }
            return;
        }
        let places = place::places(&there);
        // (Of several one is chosen on its page.)
        if let [one] = &places[..] {
            self.place_button(ui, one);
        }
        if let Some((at, shows)) = place::together(&there, &places) {
            self.place_link(ui, &at, shows);
        }
    }

    /// The button for something in a plug-in: onto the selected layers, run, a new project.
    pub(crate) fn place_button(&mut self, ui: &mut Ui, place: &Place) {
        let button = &place.button;
        let ready = !button.wants_layers || self.has_layers;
        let mut resp = dialog::pill(ui, tr(button.text), false, ready);
        if !ready {
            // (A click on it is answered, and is none on what is behind it.)
            resp = resp.interact(Sense::click());
        }
        let label = format!("{} {}", tr(button.text), place.name);
        let resp = resp.labeled(egui::WidgetType::Button, &label);
        let first = tr("Select a layer first.");
        if resp.clicked() {
            self.wanted.push(match ready {
                true => button.does.clone(),
                false => bae_ui::Invocation::with_params(
                    bae_ui::action::ids::NOTICE,
                    serde_json::json!({ "text": first }),
                ),
            });
        } else if !ready {
            resp.on_hover_text(first);
        }
    }

    /// Where something is: a click opens it there, if that can be.
    pub(crate) fn place_link(&mut self, ui: &mut Ui, at: &str, shows: Option<bae_ui::Invocation>) {
        let Some(shows) = shows else {
            line_ui(ui, at, color::TEXT_DIM);
            return;
        };
        let ink = color::ACCENT;
        let galley = lines(ui.painter(), at, ui.available_width(), 1, ink);
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::click());
        let resp = resp.labeled(egui::WidgetType::Link, at);
        let ink = if resp.hovered() {
            color::ACCENT_HOVER
        } else {
            ink
        };
        let pos = pos2(rect.left(), rect.center().y - galley.size().y / 2.0);
        ui.painter()
            .galley_with_override_text_color(pos, galley, ink);
        if resp.on_hover_text(at).clicked() {
            self.wanted.push(shows);
        }
    }
}

pub(crate) const TOO_SLOW: &str = "Too slow for this graphics card, switched off";

/// Single-line card labels use the whole row as a hover target, even on the ellipsis.
pub(crate) fn clipped(
    response: &egui::Response,
    p: &egui::Painter,
    row: Rect,
    text: &str,
    font: egui::FontId,
    ink: Color32,
) {
    if row.width() < 1. {
        return;
    }
    if response.hover_pos().is_some_and(|at| row.contains(at))
        && p.layout_no_wrap(text.to_owned(), font.clone(), ink)
            .size()
            .x
            > row.width()
    {
        response.clone().on_hover_text(text);
    }
    widgets::clipped_text(p, row.left_center(), text, font, ink, row.width());
}

/// `text` in what is left of a row, cut where it ends.
fn line_ui(ui: &mut Ui, text: &str, ink: Color32) {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
    let resp = resp.labeled(egui::WidgetType::Label, text);
    let galley = lines(ui.painter(), text, rect.width(), 1, ink);
    let pos = pos2(rect.left(), rect.center().y - galley.size().y / 2.0);
    let whole = !galley.elided;
    ui.painter().galley(pos, galley, ink);
    if !whole {
        resp.on_hover_text(text);
    }
}

pub(crate) fn byline(service: &Service, listing: &Listing) -> String {
    let state = service.state();
    let kind = state
        .catalog
        .iter()
        .flat_map(|c| &c.groups)
        .flat_map(|g| &g.kinds)
        .find(|k| k.id == listing.primary_kind());
    let name = kind.map_or_else(|| original_title(listing), |k| k.name.get());
    format!("{} · {name}", listing.author.name)
}

fn original_title(listing: &Listing) -> &'static str {
    use bae_market::catalog::Kind;
    tr(match listing.kind {
        Kind::Effect => "Effect",
        Kind::Preset => "Animation Presets",
        Kind::Template => "Project Template",
        Kind::Script => "Script",
        Kind::AePlugin => "AE Plug-in",
        Kind::AeScript => "AE Script",
        Kind::AeExtension => "AE Extension Panel",
        Kind::Font => "Font",
        Kind::Skin => "Skin",
    })
}

/// `text` in at most `rows` lines, the last one ending in "…" if there is more.
pub(crate) fn lines(
    p: &egui::Painter,
    text: &str,
    width: f32,
    rows: usize,
    ink: Color32,
) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), theme::body(), ink, width);
    job.wrap.max_rows = rows;
    p.layout_job(job)
}

/// A line in the middle of an empty page.
pub(crate) fn empty(ui: &Ui, text: &str) {
    let rect = ui.available_rect_before_wrap();
    let words = ui.painter().layout(
        text.to_owned(),
        theme::body(),
        color::TEXT_DIM,
        rect.width().max(0.),
    );
    let center = pos2(rect.center().x, rect.top() + rect.height() * 0.4);
    ui.painter().galley(
        Align2::CENTER_CENTER.anchor_size(center, words.size()).min,
        words,
        color::TEXT_DIM,
    );
}

/// The market does not answer, and there is one to show: a line says of when it is.
fn away_ui(ui: &mut Ui, service: &Arc<Service>, date: &str) {
    let text = tr("GitHub cannot be reached now. This is the list of {date}.");
    let text = egui::RichText::new(text.replace("{date}", date));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.add(egui::Label::new(text.font(theme::small()).color(color::TEXT_DIM)).wrap());
        if widgets::link(ui, tr("Try Again")).clicked() {
            service.check_now();
        }
    });
    ui.add_space(8.0);
}

/// The market does not answer: why, how old what is shown is, and trying again.
fn offline_ui(ui: &mut Ui, service: &Arc<Service>, problem: &str, date: Option<&str>) {
    let mut text = problem.to_owned();
    if let Some(date) = date {
        let old = tr("This is the list of {date}.").replace("{date}", date);
        text = format!("{text} {old}");
    }
    if strip_with_button(ui, &text, false, tr("Try Again")) {
        service.check_now();
    }
}

/// `text` with a button to its right, above what the page shows; in several lines if it `wraps`.
/// Whether the button was clicked.
pub(crate) fn strip_with_button(ui: &mut Ui, text: &str, wraps: bool, button: &str) -> bool {
    let mut clicked = false;
    strip(ui, |ui| {
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                clicked = dialog::pill(ui, button, false, true).clicked();
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let label = egui::Label::new(text);
                    ui.add(if wraps {
                        label.wrap()
                    } else {
                        label.truncate()
                    });
                });
            });
        });
    });
    clicked
}

/// Something above the cards, as wide as they are.
fn strip(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(color::FIELD)
        .corner_radius(4.0)
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width() - 10.0);
            content(ui);
        });
    ui.add_space(10.0);
}

/// Somebody typed or pasted where a repository is: installing from it, and whose it is.
fn address_ui(ui: &mut Ui, service: &Arc<Service>, address: &Address) {
    let offer = offer_from(service, address);
    let failed = service.state().failed.get(&address.to_string()).cloned();
    let bold = theme::bold(ui.ctx(), 12.5).unwrap_or_else(theme::body);
    let title = tr("Install {repository} from GitHub");
    let title = title.replace("{repository}", &address.to_string());
    // (Whose it is stays there when something went wrong: another try is one click away.)
    let whose = tr("Published by {owner}. Nobody at BAE has looked at it.");
    let whose = whose.replace("{owner}", address.repository.owner());
    let whose = format!("{whose} {}", tr(bae_market::github::MAY_HANG));
    strip(ui, |ui| {
        // (Two lines high: the button is in the middle of both.)
        let size = vec2(ui.available_width(), 34.0);
        let layout = egui::Layout::right_to_left(egui::Align::Center);
        ui.allocate_ui_with_layout(size, layout, |ui| {
            if offer_button(ui, offer, &address.to_string()) {
                match offer {
                    Offer::Working(_) => service.stop(&address.repository.key()),
                    _ => service.install_from(address),
                }
            }
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                let title = egui::RichText::new(title).font(bold);
                ui.add(egui::Label::new(title.color(color::TEXT_STRONG)).truncate());
                let failed = failed.map(|problem| (problem, color::TRAFFIC_CLOSE));
                let whose = Some((whose, color::TEXT_DIM));
                for (text, ink) in failed.into_iter().chain(whose) {
                    ui.add(egui::Label::new(egui::RichText::new(text).color(ink)).wrap());
                }
            });
        });
    });
}
