//! One plug-in: its pictures, what it does, what it may do, its versions.

use std::sync::Arc;

use bae_market::catalog::language_name;
use bae_market::{Listing, Release, Review};
use bae_ui::icons::{self, Icon};
use bae_ui::theme::{self, color};
use bae_ui::{Accessible as _, dialog, tr, widgets};
use egui::{Align, Layout, Rect, RichText, Sense, Ui, UiBuilder, vec2};

use crate::cards::{Offer, TOO_SLOW, byline, offer, offer_button};
use crate::panel::MarketPanel;
use crate::place;
use crate::service::{Service, has_code};
use crate::shelves;

/// Keep at most the current release's text. A stale worker can only update
/// the result that belonged to its own page.
pub(crate) struct License {
    fingerprint: String,
    pub result: Arc<std::sync::OnceLock<Option<(String, String)>>>,
    open: bool,
}

impl License {
    pub fn new(release: &Release) -> Self {
        Self {
            fingerprint: release.fingerprint.clone(),
            result: Arc::default(),
            open: false,
        }
    }

    fn title(&self) -> Option<&str> {
        let (file, text) = self.result.get()?.as_ref()?;
        let title = text
            .trim_start_matches('\u{feff}')
            .lines()
            .next()?
            .trim_start_matches('#')
            .trim();
        if !title.is_empty() && !title.starts_with("LicenseRef") && title.chars().count() <= 60 {
            return Some(title);
        }
        Some(file)
    }

    fn show(&mut self, ctx: &egui::Context) {
        if !self.open {
            return;
        }
        let Some(result) = self.result.get() else {
            return;
        };
        let modal = egui::Modal::new(egui::Id::new("market-license")).show(ctx, |ui| {
            let size = ctx.content_rect().size();
            ui.set_width((size.x - 56.).clamp(120., 580.));
            heading(ui, tr("License"));
            ui.separator();
            match result {
                Some((_, text)) => {
                    egui::ScrollArea::vertical()
                        .max_height(size.y * 0.6)
                        .show(ui, |ui| {
                            ui.add(egui::Label::new(text.as_str()).wrap().selectable(true));
                        });
                }
                None => {
                    ui.label(tr("Could not read the license file."));
                }
            }
            dialog::pill(ui, tr("Close"), true, true).clicked()
        });
        self.open = !modal.inner && !modal.should_close();
    }
}

const FACTS_W: f32 = 250.0;
const SHOT: egui::Vec2 = vec2(224.0, 126.0);

impl MarketPanel {
    pub(crate) fn details_ui(&mut self, ui: &mut Ui, service: &Arc<Service>, id: &str) {
        let catalog = service.state().catalog.clone();
        let listing = catalog.as_ref().and_then(|c| c.get(id));
        if back(ui).clicked() || listing.is_none() {
            self.page = self.before.clone();
            self.removing = None;
            return;
        }
        let Some(listing) = listing.filter(|l| l.available()) else {
            return;
        };
        ui.add_space(8.0);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .id_salt(("market details", id))
            .show(ui, |ui| {
                ui.set_width((ui.available_width() - 10.0).max(0.));
                self.head_ui(ui, service, listing);
                ui.add_space(18.0);
                if let Some(release) = listing.newest() {
                    self.body_ui(ui, service, listing, release);
                } else {
                    let width = ui.available_width().min(640.0);
                    self.pictures_ui(ui, service, listing, width);
                    self.about_ui(ui, service, listing, None);
                }
                ui.add_space(24.0);
            });
    }

    /// The name, who made it, and the buttons.
    fn head_ui(&mut self, ui: &mut Ui, service: &Arc<Service>, listing: &Listing) {
        let name = listing.name.get();
        let offer = offer(service, &listing.id);
        let title = |ui: &mut Ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            let large = theme::bold(ui.ctx(), 20.0).unwrap_or_else(|| theme::font(20.0));
            ui.add(
                egui::Label::new(RichText::new(name).font(large).color(color::TEXT_STRONG)).wrap(),
            );
            let by = byline(service, listing);
            ui.add(egui::Label::new(RichText::new(by).color(color::TEXT_DIM)).wrap());
        };
        let buttons = |ui: &mut Ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if let Some(site) = listing.website() {
                crate::cards::website_button(ui, site, name);
                return;
            }
            if offer_button(ui, offer, name) {
                Self::take(service, offer, &listing.id);
            }
            let there = service.state().installed(&listing.id).cloned();
            if let (Some(there), false) = (there, matches!(offer, Offer::Working(_))) {
                self.manage_ui(ui, service, &there, name);
            }
        };
        if ui.available_width() < 380.0 {
            ui.vertical(title);
            ui.add_space(6.);
            ui.horizontal_wrapped(buttons);
        } else {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width() - 260.0);
                    title(ui);
                });
                ui.with_layout(
                    Layout::right_to_left(Align::TOP).with_main_wrap(true),
                    buttons,
                );
            });
        }
        if let Some(job) = service.state().jobs.get(&listing.id) {
            ui.label(job.speed());
        }
        let failed = service.state().failed.get(&listing.id).cloned();
        if let Some(problem) = failed {
            ui.add_space(6.0);
            ui.label(RichText::new(problem).color(color::TRAFFIC_CLOSE));
        }
        if let Some(site) = listing.website() {
            ui.add(egui::Label::new(site).wrap());
            if listing.sealed {
                ui.label(tr("Source Not Public"));
            }
            return;
        }
        ui.add_space(12.0);
        self.places_ui(ui, service, listing);
    }

    /// Where it is, and the button if there is one thing in it; where it will be before it is
    /// installed.
    fn places_ui(&mut self, ui: &mut Ui, service: &Arc<Service>, listing: &Listing) {
        let there = service.state().installed(&listing.id).cloned();
        #[cfg(target_os = "linux")]
        if place::panels_only(listing) {
            ui.add(egui::Label::new(tr(crate::PANEL_UNAVAILABLE)).wrap());
            return;
        }
        let Some(there) = there else {
            let text = tr("Will be in {place}");
            let text = text.replace("{place}", &place::destination(listing));
            ui.label(RichText::new(text).color(color::TEXT_DIM));
            return;
        };
        if !there.enabled {
            if there.too_slow {
                ui.label(RichText::new(tr(TOO_SLOW)).color(color::TRAFFIC_CLOSE));
            }
            return;
        }
        let places = place::places(&there);
        let Some((at, shows)) = place::together(&there, &places) else {
            return;
        };
        let mut row = place_row(ui, "place");
        if let [one] = &places[..] {
            self.place_button(&mut row, one);
        }
        self.place_link(&mut row, &at, shows);
    }

    /// Everything in it, each with its button.
    fn inside_ui(&mut self, ui: &mut Ui, service: &Arc<Service>, id: &str) {
        let there = service.state().installed(id).cloned();
        let places = there.filter(|there| there.enabled);
        let places = places.map_or_else(Vec::new, |there| place::places(&there));
        if places.len() < 2 {
            return;
        }
        ui.add_space(14.0);
        heading(ui, tr("What Is in It"));
        for place in &places {
            let mut row = place_row(ui, &place.name);
            self.place_button(&mut row, place);
            row.add(
                egui::Label::new(RichText::new(&place.name).color(color::TEXT_STRONG)).truncate(),
            );
        }
    }

    /// Remove and Disable of an installed plug-in. (From right to left.)
    pub(crate) fn manage_ui(
        &mut self,
        ui: &mut Ui,
        service: &Arc<Service>,
        plugin: &bae_market::Installed,
        name: &str,
    ) {
        let (id, enabled) = (plugin.id(), plugin.enabled);
        if !plugin.built_in && self.remove_ui(ui, service, id, name, "?") {
            return;
        }
        let text = if enabled { "Disable" } else { "Enable" };
        let toggle = dialog::pill(ui, tr(text), false, true);
        let toggle = toggle.labeled(egui::WidgetType::Button, &format!("{} {name}", tr(text)));
        if toggle.clicked() {
            service.enable(id, !enabled);
        }
    }

    /// The button of a plug-in with a template: a new project begins from it.
    pub(crate) fn begin_ui(
        &mut self,
        ui: &mut Ui,
        plugin: &bae_market::Installed,
        places: &[place::Place],
    ) {
        if !plugin.enabled || plugin.manifest.templates.is_empty() {
            return;
        }
        let new = |place: &&place::Place| place.button.does.id == bae_ui::action::ids::NEW_PROJECT;
        if let Some(place) = places.iter().find(new) {
            self.place_button(ui, place);
        }
    }

    fn body_ui(
        &mut self,
        ui: &mut Ui,
        service: &Arc<Service>,
        listing: &Listing,
        release: &Release,
    ) {
        let width = ui.available_width();
        let wide = width > FACTS_W + 380.0;
        let category = {
            let state = service.state();
            let groups = state
                .catalog
                .as_ref()
                .map(|catalog| shelves::groups(catalog));
            shelves::places(listing)
                .first()
                .and_then(|place| shelves::title(&groups.unwrap_or_default(), place))
        };
        let custom = listing.license.starts_with("LicenseRef");
        if self
            .license
            .as_ref()
            .is_some_and(|f| f.fingerprint != release.fingerprint)
        {
            self.license = None;
        }
        if custom && self.license.is_none() {
            self.license = service.read_license(listing, release);
        }
        let mut clicked = false;
        let main = if wide { width - FACTS_W - 24.0 } else { width };
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 24.0;
            ui.vertical(|ui| {
                ui.set_width(main);
                self.pictures_ui(ui, service, listing, main);
                if !wide {
                    ui.add_space(18.);
                    clicked = facts_ui(
                        ui,
                        listing,
                        release,
                        category.as_deref(),
                        self.license.as_ref(),
                    );
                }
                self.about_ui(ui, service, listing, Some(release));
            });
            if wide {
                ui.vertical(|ui| {
                    ui.set_width(FACTS_W);
                    clicked = facts_ui(
                        ui,
                        listing,
                        release,
                        category.as_deref(),
                        self.license.as_ref(),
                    );
                });
            }
        });
        if clicked {
            if let Some(file) = &mut self.license {
                file.open = true;
            } else if let Some(source) = &listing.repository {
                ui.ctx().open_url(egui::OpenUrl::new_tab(source));
            }
        }
        if let Some(file) = &mut self.license {
            file.show(ui.ctx());
        }
    }

    fn pictures_ui(&mut self, ui: &mut Ui, service: &Arc<Service>, listing: &Listing, width: f32) {
        let size = vec2(width, (width * 9.0 / 16.0).min(360.0).round());
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        self.picture(ui, service, listing.cover.as_ref(), rect, 6.0);
        if !listing.screenshots.is_empty() {
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                for picture in &listing.screenshots {
                    let size = SHOT * (width / SHOT.x).min(1.0);
                    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                    self.picture(ui, service, Some(picture), rect, 4.0);
                }
            });
        }
    }

    fn about_ui(
        &mut self,
        ui: &mut Ui,
        service: &Arc<Service>,
        listing: &Listing,
        release: Option<&Release>,
    ) {
        ui.add_space(14.0);
        let about = match listing.about.is_empty() {
            true => listing.summary.get(),
            false => listing.about.get(),
        };
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.add(egui::Label::new(RichText::new(about).color(color::TEXT_STRONG)).wrap());
        let Some(release) = release else { return };
        self.inside_ui(ui, service, &listing.id);
        ui.add_space(14.0);
        heading(ui, tr("What It Can Do on This Computer"));
        may_ui(ui, release);
        ui.add_space(14.0);
        heading(ui, tr("Versions"));
        for release in &listing.versions {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.label(RichText::new(release.version.to_string()).color(color::TEXT_STRONG));
                ui.label(RichText::new(&release.published).color(color::TEXT_DIM));
                if !release.fits() {
                    let needs = release.bae.as_ref().map(ToString::to_string);
                    let needs = needs.unwrap_or_else(|| release.platforms.join(", "));
                    let text = tr("Needs {what}").replace("{what}", &needs);
                    ui.add(egui::Label::new(RichText::new(text).color(color::TEXT_DIM)).wrap());
                }
            });
            if !release.changes.is_empty() {
                ui.add(egui::Label::new(release.changes.get()).wrap());
            }
        }
    }
}

/// A line for a button and what is beside it.
fn place_row(ui: &mut Ui, of: &str) -> Ui {
    let size = vec2(ui.available_width(), dialog::CONTROL_H);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let mut row = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .id_salt(("place", of))
            .layout(Layout::left_to_right(Align::Center)),
    );
    row.spacing_mut().item_spacing.x = 12.0;
    row
}

/// What a version may do, in words.
fn may_ui(ui: &mut Ui, release: &Release) {
    if !has_code(release.level) {
        crate::ask::line(
            ui,
            Icon::Checkmark,
            color::CACHE_GREEN,
            tr(
                "Nothing but draw: it carries no code. It cannot read files, connect to anything or change BAE.",
            ),
        );
        return;
    }
    crate::ask::permissions(ui, &bae_market::Grant::of_keys(&release.permissions));
    let asked = tr("You will be asked to allow these permissions before installation.");
    ui.label(RichText::new(asked).color(color::TEXT_DIM));
}

fn heading(ui: &mut Ui, text: &str) {
    let bold = theme::bold(ui.ctx(), 12.5).unwrap_or_else(theme::body);
    ui.label(RichText::new(text).font(bold).color(color::TEXT_STRONG));
}

/// The version, its size, the licence, where it comes from.
fn facts_ui(
    ui: &mut Ui,
    listing: &Listing,
    release: &Release,
    category: Option<&str>,
    license: Option<&License>,
) -> bool {
    let mut clicked = false;
    egui::Frame::new()
        .fill(color::TIMELINE_BG)
        .corner_radius(6.0)
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 9.0;
            let mut fact = |name: &str, value: &str| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr(name)).color(color::TEXT_DIM));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if name == "License" && value.starts_with("LicenseRef") {
                            let title = match license {
                                Some(l) if l.open && l.result.get().is_none() => {
                                    tr("Reading license…")
                                }
                                other => other
                                    .and_then(License::title)
                                    .unwrap_or_else(|| tr("See license file")),
                            };
                            if license.is_none() && listing.repository.is_none() {
                                ui.label(title);
                                return;
                            }
                            let link = egui::Label::new(RichText::new(title).color(color::ACCENT))
                                .truncate()
                                .sense(Sense::click());
                            clicked = ui
                                .add(link)
                                .labeled(egui::WidgetType::Link, title)
                                .clicked();
                            return;
                        }
                        let value = RichText::new(value).color(color::TEXT_STRONG);
                        ui.add(egui::Label::new(value).truncate());
                    });
                });
            };
            fact("Version", &release.version.to_string());
            fact("Updated", &release.published);
            fact("Size", &size_text(release.package.size));
            if let Some(category) = category {
                fact("Category", category);
            }
            if !listing.languages.is_empty() {
                let names = listing.languages.iter().map(|tag| language_name(tag));
                fact("Languages", &names.collect::<Vec<_>>().join(", "));
            }
            fact("License", &listing.license);
            if let Some(needs) = &release.bae {
                fact("Needs BAE", &needs.to_string());
            }
            match release.review {
                Some(Review::Person) => fact("Checked", tr("by a person")),
                Some(Review::Machine) => fact("Checked", tr("by machine")),
                Some(Review::Other) | None => {}
            }
            if let Some(source) = &listing.repository
                && widgets::link(
                    ui,
                    tr(if listing.sealed {
                        "Website or Release Page"
                    } else {
                        "Source Code"
                    }),
                )
                .clicked()
            {
                ui.ctx().open_url(egui::OpenUrl::new_tab(source));
            }
            if widgets::link(ui, tr("Report a Problem")).clicked() {
                ui.ctx()
                    .open_url(egui::OpenUrl::new_tab(report(&listing.id)));
            }
        });
    clicked
}

/// Where a plug-in is reported: the page of a new issue with its id. Nothing of the user or
/// the computer is in it.
fn report(id: &str) -> String {
    let project = bae_platform::links::REPOSITORY;
    format!("{project}/issues/new?labels=market&title=Plug-in%20market%3A%20{id}")
}

pub(crate) fn size_text(bytes: u64) -> String {
    match bytes {
        0..1_000_000 => format!("{} KB", bytes.div_ceil(1000)),
        _ => format!("{:.1} MB", bytes as f64 / 1e6),
    }
}

/// The way back to where the plug-in was found.
pub(crate) fn back(ui: &mut Ui) -> egui::Response {
    let text = tr("Back");
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), theme::body(), color::ACCENT);
    let (rect, resp) = ui.allocate_exact_size(galley.size() + vec2(14.0, 4.0), Sense::click());
    let resp = resp.labeled(egui::WidgetType::Button, text);
    let ink = if resp.hovered() {
        color::ACCENT_HOVER
    } else {
        color::ACCENT
    };
    let p = ui.painter();
    let mark = Rect::from_center_size(rect.left_center() + vec2(4.0, 0.0), vec2(9.0, 9.0));
    icons::paint(p, mark, Icon::ChevronLeft, ink);
    p.galley_with_override_text_color(rect.min + vec2(13.0, 2.0), galley, ink);
    resp
}
