//! What is installed: updating, switching off, removing.

use std::collections::BTreeSet;
use std::sync::Arc;

use bae_market::catalog::{Catalog, Shelf};
use bae_market::{Address, Installed, Origin, Update};
use bae_ui::icons::{self, Icon};
use bae_ui::theme::{self, color};
use bae_ui::{Accessible as _, dialog, tr, widgets};
use egui::{Align, Layout, Rect, Sense, Ui, UiBuilder, pos2, vec2};

use crate::cards::{Offer, TOO_SLOW, empty, offer, offer_button, strip_with_button};
use crate::mine::{self, Entry, Mine, Order, Row};
use crate::panel::{MarketPanel, name_of};
use crate::service::Service;
use crate::{place, shelves};

const ROW_H: f32 = 62.0;
const HEAD_H: f32 = 30.0;
const GAP: f32 = 6.0;

/// A narrow row has its own action strip below the thumbnail and text.
pub(crate) const INLINE_ACTIONS: f32 = 520.0;
pub(crate) const ACTION_ROW: f32 = 36.0;

/// Installed packages and discovered products both reserve a full row for narrow actions.
pub(crate) fn action_row(
    ui: &mut Ui,
    header: Rect,
    inline_left: f32,
    padding: f32,
    id: &str,
) -> Ui {
    let compact = header.width() < INLINE_ACTIONS;
    let rect = if compact {
        Rect::from_min_size(
            header.left_bottom(),
            vec2(header.width(), dialog::CONTROL_H),
        )
    } else {
        Rect::from_min_max(pos2(inline_left, header.top()), header.max)
    };
    let mut row = ui.new_child(
        UiBuilder::new()
            .max_rect(rect.shrink2(vec2(padding, 0.)))
            .id_salt(id)
            .layout(Layout::right_to_left(Align::Center).with_main_wrap(compact)),
    );
    if compact {
        row.spacing_mut().item_spacing = vec2(6., 4.);
    }
    row
}

/// What is installed as the page needs it, and what it was made of. (That is kept: another one
/// cannot take its place in the memory, and pass for it.)
#[expect(clippy::rc_buffer, reason = "two of them are the service's own")]
pub(crate) struct Entries {
    installed: Arc<Vec<Installed>>,
    updates: Arc<Vec<Update>>,
    sources: Arc<bae_platform::discovered::Products>,
    pinned: Arc<BTreeSet<String>>,
    pub(crate) catalog: Option<Arc<Catalog>>,
    language: &'static str,
    pub(crate) all: Vec<Entry>,
}

/// Where `plugin` is listed first: as the market has it, else as its manifest says.
fn place(catalog: Option<&Catalog>, plugin: &Installed) -> Shelf {
    let listed = catalog.and_then(|catalog| catalog.get(plugin.id()));
    let listed = listed.and_then(|listing| shelves::places(listing).first().cloned());
    listed.unwrap_or_else(|| {
        let first = plugin.manifest.shelves().into_iter().next();
        let (kind, category) = first.unwrap_or(("effect", None));
        Shelf::new(kind, category.as_deref())
    })
}

impl MarketPanel {
    /// What is installed. Made anew only when something of it is another: there can be hundreds.
    pub(crate) fn entries(&mut self, service: &Service) -> Arc<Entries> {
        let (installed, updates, pinned, sizes, catalog) = {
            let s = service.state();
            (
                s.installed.clone(),
                s.updates.clone(),
                s.pinned.clone(),
                s.sizes.clone(),
                s.catalog.clone(),
            )
        };
        let language = bae_ui::i18n::lang().tag();
        let same = |e: &&Arc<Entries>| {
            let catalog = match (&e.catalog, &catalog) {
                (Some(was), Some(is)) => Arc::ptr_eq(was, is),
                (was, is) => was.is_none() && is.is_none(),
            };
            catalog
                && Arc::ptr_eq(&e.sources, &self.ae.snapshot)
                && Arc::ptr_eq(&e.installed, &installed)
                && Arc::ptr_eq(&e.updates, &updates)
                && Arc::ptr_eq(&e.pinned, &pinned)
                && e.language == language
        };
        if let Some(entries) = self.entries.as_ref().filter(same) {
            return Arc::clone(entries);
        }
        let groups = catalog.as_deref().map(shelves::groups).unwrap_or_default();
        let entry = |plugin: &Installed| {
            let (id, m) = (plugin.id(), &plugin.manifest);
            // (By all it is called, in every language, and by what is in it.)
            let mut words = vec![id.to_owned(), m.plugin.name.clone()];
            words.push(m.plugin.description.clone());
            words.extend(m.plugin.authors.iter().cloned());
            for path in [["plugin", "name"], ["plugin", "description"]] {
                words.extend(plugin.locale.all(&path).into_iter().map(|(_, text)| text));
            }
            words.extend(place::places(plugin).into_iter().map(|place| place.name));
            let counterpart = self.ae.snapshot.counterpart(id);
            if let Some(other) = counterpart {
                words.extend([other.name.clone(), other.vendor.clone()]);
                for (key, title) in &other.effects {
                    words.extend([key.clone(), title.clone()]);
                }
            }
            let place = place(catalog.as_deref(), plugin);
            let kind = groups
                .iter()
                .flat_map(|g| &g.kinds)
                .position(|k| k.id == place.kind());
            Entry {
                sort_name: name_of(plugin).to_lowercase(),
                place,
                kind: kind.unwrap_or(usize::MAX),
                words: words.join("\n").to_lowercase(),
                at: plugin.record.at,
                size: sizes.get(id).copied().unwrap_or_default(),
                has_update: updates.iter().any(|update| update.installed.id() == id)
                    || counterpart.is_some_and(|p| !p.update.is_empty()),
                pinned: pinned.contains(id),
            }
        };
        let all = installed.iter().map(entry).collect();
        let entries = Arc::new(Entries {
            sources: self.ae.snapshot.clone(),
            installed,
            updates,
            pinned,
            catalog,
            language,
            all,
        });
        self.entries = Some(entries.clone());
        entries
    }

    pub(crate) fn installed_ui(&mut self, ui: &mut Ui, service: &Arc<Service>, mine: &Mine) {
        // The indices and the rows belong to one snapshot, even during a background update.
        let snapshot = self.entries(service);
        let entries = &snapshot.all;
        let installed = &snapshot.installed;
        let updates = snapshot.updates.iter().filter(|u| !u.is_major()).count()
            + self.ae.updates(&snapshot.updates);
        let mut scanned = match mine {
            Mine::Updates => self.ae.filtered(0, &self.search, true),
            Mine::On(crate::shelves::On::All) => self.ae.filtered(0, &self.search, false),
            _ => Vec::new(),
        };
        scanned.retain(|p| {
            p.market
                .as_ref()
                .is_none_or(|id| !installed.iter().any(|m| m.id() == id))
        });
        let (notice, looking) = {
            let state = service.state();
            (state.notice.clone(), state.looking)
        };
        if let Some(notice) = notice {
            notice_ui(ui, service, &notice);
        }
        let interrupted = service.state().interrupted.clone();
        if let Some((id, path)) = interrupted {
            let text = tr("{id}: the last update did not finish. Files are in {folder}.")
                .replace("{id}", &id)
                .replace("{folder}", &path.display().to_string());
            if strip_with_button(ui, &text, true, tr("Try Again")) {
                service.retry_recovery();
            }
            if installed.is_empty() {
                return;
            }
        }
        if installed.is_empty() && scanned.is_empty() {
            empty(
                ui,
                tr("Nothing is installed yet. A .baeplugin file can be dropped here, too."),
            );
            return;
        }
        let (order, closed) = (self.order, &self.closed);
        let groups = snapshot
            .catalog
            .as_deref()
            .map(shelves::groups)
            .unwrap_or_default();
        let rows = mine::rows(&groups, entries, mine, &self.search, order, closed);
        let shown = rows.iter().map(|row| match row {
            Row::Kind(_, _, n, false) => *n,
            Row::Kind(..) => 0,
            Row::One(_) => 1,
        });
        let shown: usize = shown.sum::<usize>() + scanned.len();
        ui.horizontal(|ui| {
            let count = tr("{n} plug-ins").replace("{n}", &shown.to_string());
            ui.label(egui::RichText::new(count).color(color::TEXT_DIM));
            ui.with_layout(
                Layout::right_to_left(Align::Center).with_main_wrap(true),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let text = if looking { "Checking..." } else { "Check Now" };
                    if dialog::pill(ui, tr(text), false, !looking).clicked() {
                        service.check_now();
                        service.check_ae();
                    }
                    if updates > 0 {
                        let text = tr("Update All ({n})").replace("{n}", &updates.to_string());
                        if dialog::pill(ui, &text, true, true).clicked() {
                            service.update_all();
                            self.ae.update_all(service);
                        }
                    }
                    let titles = Order::ALL.map(|order| tr(order.title()));
                    let mut at = Order::ALL.iter().position(|o| *o == order).unwrap_or(0);
                    let width = widgets::dropdown_fit_width(ui, &titles);
                    widgets::dropdown(ui, "market order", &mut at, &titles, width);
                    self.order = Order::ALL[at];
                },
            );
        });
        ui.add_space(8.0);
        if rows.is_empty() && scanned.is_empty() {
            empty(ui, tr("Nothing that is installed is called like that."));
            return;
        }
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .id_salt(("market installed", mine.to_string()))
            .show_viewport(ui, |ui, view| {
                let compact = ui.available_width() - 10. < INLINE_ACTIONS;
                let height = |row: &Row| match row {
                    Row::Kind(..) => HEAD_H,
                    Row::One(n) if compact => {
                        let plugin = &installed[*n];
                        let extra = plugin.record.before.is_some()
                            || !plugin.manifest.templates.is_empty()
                            || entries[*n].has_update;
                        ROW_H + GAP + ACTION_ROW * if extra { 2. } else { 1. }
                    }
                    Row::One(_) => ROW_H + GAP,
                };
                let size = vec2(
                    (ui.available_width() - 10.0).max(0.),
                    rows.iter().map(height).sum::<f32>() + self.ae.height(&scanned, compact),
                );
                let (all, _) = ui.allocate_exact_size(size, Sense::hover());
                let mut top = 0.0;
                for row in &rows {
                    let at = top;
                    top += height(row);
                    // (Only what is to be seen: the rest costs nothing.)
                    if top < view.top() || at > view.bottom() {
                        continue;
                    }
                    let rect = Rect::from_min_size(
                        all.min + vec2(0.0, at),
                        vec2(all.width(), height(row)),
                    );
                    let builder = UiBuilder::new().max_rect(rect).id_salt(at.to_bits());
                    let ui = &mut ui.new_child(builder);
                    match row {
                        Row::Kind(id, name, count, open) => {
                            self.kind_row(ui, id, name, *count, *open);
                        }
                        Row::One(n) => {
                            self.installed_row(ui, service, &installed[*n], entries[*n].pinned);
                        }
                    }
                }
                let offset = vec2(0., top);
                self.ae.rows(
                    ui,
                    service,
                    all.translate(offset),
                    view.translate(-offset),
                    &scanned,
                    false,
                );
            });
    }

    /// The heading of a kind: it folds what is below it.
    fn kind_row(&mut self, ui: &mut Ui, id: &str, name: &str, count: usize, open: bool) {
        let (rect, resp) =
            ui.allocate_exact_size(vec2(ui.available_width(), HEAD_H), Sense::click());
        let resp = resp.labeled_toggle(egui::WidgetType::CollapsingHeader, name, open);
        let p = ui.painter();
        let ink = match resp.hovered() {
            true => color::TEXT_STRONG,
            false => color::TEXT,
        };
        let icon = if open {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        let mark = Rect::from_center_size(rect.left_center() + vec2(7.0, 0.0), vec2(11.0, 11.0));
        icons::paint(p, mark, icon, ink);
        let bold = theme::bold(ui.ctx(), 12.5).unwrap_or_else(theme::body);
        let text = format!("{name}  {count}");
        let at = rect.left_center() + vec2(19.0, 0.0);
        widgets::clipped_text(p, at, &text, bold, ink, rect.width() - 24.0);
        // (Nobody folds what a search found.)
        if resp.clicked() && self.search.trim().is_empty() && !self.closed.remove(id) {
            self.closed.insert(id.to_owned());
        }
    }

    fn installed_row(
        &mut self,
        ui: &mut Ui,
        service: &Arc<Service>,
        plugin: &Installed,
        pinned: bool,
    ) {
        let id = plugin.id();
        let name = name_of(plugin);
        let compact = ui.available_width() < INLINE_ACTIONS;
        let (background, resp) = ui.allocate_exact_size(
            vec2(ui.available_width(), ui.max_rect().height() - GAP),
            Sense::click(),
        );
        let mut rect = background;
        rect.set_height(ROW_H);
        let resp = resp.labeled(egui::WidgetType::Button, name);
        let hovered = ui.rect_contains_pointer(background);
        ui.painter().rect_filled(
            background,
            6.0,
            if hovered {
                color::ROW
            } else {
                color::TIMELINE_BG
            },
        );
        let (cover, listed) = {
            let state = service.state();
            let listing = state.catalog.as_ref().and_then(|c| c.get(id));
            (listing.and_then(|l| l.cover.clone()), listing.is_some())
        };
        let picture = Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(82.0, ROW_H - 16.0));
        self.picture(ui, service, cover.as_ref(), picture, 4.0);
        // From the right: the switch, optional settings, Remove, Update.
        let mut row = action_row(ui, rect, picture.right(), 14., id);
        if !compact {
            row.spacing_mut().item_spacing.x = 10.;
        }
        let mut on = plugin.enabled;
        let switch = widgets::switch(&mut row, &mut on, tr("Enabled"));
        let label = format!("{} {name}", tr("Enabled"));
        let switch = switch.labeled_toggle(egui::WidgetType::Checkbox, &label, on);
        if switch.clicked() {
            service.enable(id, on);
        }
        let actor = service.state().actors.get(id).copied();
        if crate::settings::available(plugin, actor) {
            let text = tr("Plug-in Settings");
            if icons::button(&mut row, Icon::Settings, 24., false)
                .labeled(egui::WidgetType::Button, &format!("{text} {name}"))
                .on_hover_text(text)
                .clicked()
            {
                self.editor = Some(crate::settings::Editor::open(service, plugin, actor));
            }
        }
        // (What came with BAE is only switched off.)
        if !plugin.built_in {
            self.remove_ui(&mut row, service, id, name, "");
        }
        // (Whoever went back can have the newer one again: where it is offered as an update, by that.)
        let offered = service.state().update(id).map(|u| u.version.clone());
        let before = plugin.record.before.as_ref();
        if let Some(before) = before.filter(|b| offered.as_ref() != Some(&b.version)) {
            let text = match before.version < plugin.record.version {
                true => tr("Go Back to {version}"),
                false => tr("Change to {version}"),
            };
            let text = text.replace("{version}", &before.version.to_string());
            let button = dialog::pill(&mut row, &text, false, true);
            let button = button.labeled(egui::WidgetType::Button, &format!("{text} {name}"));
            if button.clicked() {
                service.go_back(id);
            }
        }
        let products = self.ae.snapshot.clone();
        let other = products.counterpart(id);
        if let Some(p) = other {
            crate::scanned::update_ae(&mut row, service, p);
        }
        let places = place::places(plugin);
        self.begin_ui(&mut row, plugin, &places);
        let offer = offer(service, id);
        let moved = service.state().moved.get(id).cloned();
        if matches!(offer, Offer::Update | Offer::Working(_)) && offer_button(&mut row, offer, name)
        {
            Self::take(service, offer, id);
        } else if let Some((to, _)) = &moved
            && dialog::pill(&mut row, tr("Update from There"), false, true).clicked()
        {
            service.install_from(&Address {
                repository: to.clone(),
                tag: None,
            });
        }
        let mut left = picture.right() + 12.0;
        let end = if compact {
            rect.right() - 12.
        } else {
            row.min_rect().left() - 10.0
        };
        // The star: at the top. It is there for those that are, and where the pointer is.
        if pinned || hovered {
            let star =
                Rect::from_center_size(pos2(left + 6.0, rect.center().y - 9.0), vec2(13.0, 13.0));
            let text = tr(if pinned {
                "Not at the Top Any More"
            } else {
                "Keep at the Top"
            });
            let resp = ui.interact(star.expand(3.0), ui.id().with("star"), Sense::click());
            let resp =
                resp.labeled_toggle(egui::WidgetType::Button, &format!("{text} {name}"), pinned);
            let ink = match (pinned, resp.hovered()) {
                (true, _) => color::ACCENT,
                (false, true) => color::TEXT_STRONG,
                (false, false) => color::TEXT_DIM,
            };
            icons::paint(ui.painter(), star, Icon::StarTool, ink);
            if resp.on_hover_text(text).clicked() {
                service.pin(id, !pinned);
            }
            left = star.right() + 6.0;
        }
        let (room, below) = (end - left, picture.right() + 12.0);
        let p = ui.painter();
        let ink = if plugin.enabled {
            color::TEXT_STRONG
        } else {
            color::TEXT_DIM
        };
        let bold = theme::bold(ui.ctx(), 12.5).unwrap_or_else(theme::body);
        let line = |x: f32, y: f32| pos2(x, rect.center().y + y);
        let title = Rect::from_min_size(line(left, -18.), vec2(room, 18.));
        crate::cards::clipped(&resp, p, title, name, bold, ink);
        let speed = service.state().jobs.get(id).map(|job| job.speed());
        let failed = service.state().failed.get(id).cloned();
        let (about, ink) = match (failed.or(moved.map(|(_, said)| said)), speed) {
            (Some(problem), _) => (problem, color::TRAFFIC_CLOSE),
            (_, Some(speed)) => (speed, color::TEXT_DIM),
            _ if plugin.too_slow => (tr(TOO_SLOW).to_owned(), color::TRAFFIC_CLOSE),
            _ => (about(service, plugin, other), color::TEXT_DIM),
        };
        let fine = ink == color::TEXT_DIM;
        let words = crate::cards::lines(p, &about, (end - below).max(0.0), 1, ink);
        if words.elided
            && resp
                .hover_pos()
                .is_some_and(|at| at.y >= rect.center().y && at.y < rect.bottom())
        {
            resp.clone().on_hover_text(&about);
        }
        let after = below + words.size().x;
        let at = line(below, 9.0) - vec2(0.0, words.size().y / 2.0);
        p.galley(at, words, ink);
        // Where it is, and there with a click.
        let place = place::together(plugin, &places);
        if let Some((at, shows)) = place.filter(|_| fine && plugin.enabled && after + 60.0 < end) {
            let dot = Rect::from_min_max(line(after, 0.0), pos2(end, rect.bottom() - 4.0));
            let builder = UiBuilder::new().max_rect(dot).id_salt("place");
            let builder = builder.layout(Layout::left_to_right(Align::Center));
            let ui = &mut ui.new_child(builder);
            ui.set_clip_rect(dot.intersect(ui.clip_rect()));
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.label(egui::RichText::new(" · ").color(color::TEXT_DIM));
            if compact {
                self.place_link(ui, &at, shows);
            } else if let Some(shows) = shows {
                if widgets::link(ui, &at).clicked() {
                    self.wanted.push(shows);
                }
            } else {
                ui.label(egui::RichText::new(at).color(color::TEXT_DIM));
            }
        }
        if resp.clicked() && listed {
            self.open(id);
        }
    }

    /// Whether this row is asking for confirmation. Details use a question mark in the accessible name.
    pub(crate) fn remove_ui(
        &mut self,
        ui: &mut Ui,
        service: &Arc<Service>,
        id: &str,
        name: &str,
        suffix: &str,
    ) -> bool {
        let asked = self.removing.as_deref() == Some(id);
        let (text, suffix) = if asked {
            ("Uninstall", suffix)
        } else {
            ("Uninstall...", "")
        };
        let button = dialog::pill(ui, tr(text), asked, true);
        let button = button.labeled(
            egui::WidgetType::Button,
            &format!("{} {name}{suffix}", tr(text)),
        );
        if asked && dialog::pill(ui, tr("Keep"), false, true).clicked() {
            self.removing = None;
        } else if button.clicked() {
            self.removing = match asked {
                true => {
                    service.remove(id);
                    None
                }
                false => Some(id.to_owned()),
            };
        }
        asked
    }
}

/// `1.0.0 → 1.1.0 · BAE · from a file`.
fn about(
    service: &Service,
    plugin: &Installed,
    other: Option<&bae_platform::discovered::Product>,
) -> String {
    let state = service.state();
    let mut parts = vec![match state.update(plugin.id()) {
        Some(update) => format!("{} → {}", plugin.record.version, update.version),
        None => plugin.record.version.to_string(),
    }];
    if let Some(p) = other {
        let version = if p.update.is_empty() {
            p.version.clone()
        } else {
            format!("{} → {}", p.version, p.update)
        };
        parts.insert(
            0,
            format!("{} · AE {version}", crate::scanned::source_label(p)),
        );
    }
    if state.update(plugin.id()).is_some_and(|u| u.is_major()) {
        parts.push(tr("pictures may look different with it").to_owned());
    } else if let (true, Some(before)) = (plugin.record.by_itself, &plugin.record.before) {
        let text = tr("updated by itself on {day}, it was {version}");
        let text = text.replace("{day}", &bae_platform::day_of(plugin.record.at));
        parts.push(text.replace("{version}", &before.version.to_string()));
    }
    let authors = &plugin.manifest.plugin.authors;
    if !authors.is_empty() {
        parts.push(authors.join(", "));
    }
    if plugin.built_in {
        parts.push(tr("Comes with BAE").to_owned());
    }
    match &plugin.record.origin {
        Origin::File => parts.push(tr("from a file").to_owned()),
        Origin::GitHub { repository, .. } => parts.push(format!("GitHub: {repository}")),
        Origin::Catalog(_) => {}
    }
    if !plugin.enabled {
        parts.push(tr("Disabled").to_owned());
    }
    parts.join(" · ")
}

fn notice_ui(ui: &mut Ui, service: &Arc<Service>, notice: &str) {
    if strip_with_button(ui, notice, true, tr("OK")) {
        service.state().notice = None;
    }
}
