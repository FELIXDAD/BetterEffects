//! The panel: the categories on the left, a search field above, and on the right the plug-ins
//! there are, one of them, or those that are installed.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use bae_market::Installed;
use bae_market::catalog::Remote;
use bae_ui::files::{OpenRequest, SharedFilePicker};
use bae_ui::i18n::lang;
use bae_ui::icons::{self, Icon};
use bae_ui::theme::{self, color};
use bae_ui::{Accessible as _, Invocation, Panel, PanelContext, dialog, tr, widgets};
use egui::{Align, Color32, Layout, Rect, Sense, Ui, UiBuilder, pos2, vec2};

use crate::installed::Entries;
use crate::mine::{self, Mine, Order};
use crate::service::{Picture, SMALL, Service};
use crate::shelves::{self, On};

pub(crate) const SIDE_W: f32 = 176.0;
const BAR_H: f32 = 44.0;
const ENTRY_H: f32 = 26.0;
/// Below the kinds: the way to the guide.
const FOOT_H: f32 = 38.0;
pub(crate) const PAD: f32 = 18.0;

/// What the right side shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    /// Those of a group, a kind or a category.
    Found(On),
    /// Those that are installed.
    Installed(Mine),
    /// One plug-in, by its id.
    One(String),
}

pub(crate) struct MarketPanel {
    pub(crate) ae: crate::scanned::View,
    pub(crate) page: Page,
    /// Where the way back from [`Page::One`] leads.
    pub(crate) before: Page,
    pub(crate) search: String,
    /// The plug-in whose removal is being asked about.
    pub(crate) removing: Option<String>,
    pub(crate) license: Option<crate::details::License>,
    /// What was clicked: it is done after everything was drawn.
    pub(crate) wanted: Vec<Invocation>,
    /// A layer is selected that something can be put onto.
    pub(crate) has_layers: bool,
    /// What of the installed ones was looked at last; `None`: they were not yet.
    pub(crate) mine: Option<Mine>,
    pub(crate) order: Order,
    /// The kinds of the installed ones that are folded, by id.
    pub(crate) closed: BTreeSet<String>,
    pub(crate) entries: Option<Arc<Entries>>,
    /// By what is in them, and whether it is the small one.
    opened: bool,
    textures: HashMap<(String, bool), egui::TextureHandle>,
}

impl MarketPanel {
    pub(crate) fn new(state: Option<&serde_json::Value>) -> Self {
        let text = |key: &str| state.and_then(|s| s[key].as_str()).unwrap_or_default();
        let mine = Mine::parse(text("mine"));
        let installed = state.and_then(|s| s["installed"].as_bool()) == Some(true);
        let page = match (installed, &mine) {
            (true, Some(mine)) => Page::Installed(mine.clone()),
            (true, None) => Page::Installed(Mine::On(On::All)),
            (false, _) => Page::Found(On::All),
        };
        let order = Order::ALL.into_iter().find(|o| o.id() == text("order"));
        let closed = state
            .and_then(|s| s["closed"].as_array())
            .into_iter()
            .flatten();
        let closed = closed
            .filter_map(|id| Some(id.as_str()?.to_owned()))
            .collect();
        Self {
            opened: false,
            ae: Default::default(),
            before: page.clone(),
            page,
            search: String::new(),
            removing: None,
            license: None,
            mine,
            order: order.unwrap_or_default(),
            closed,
            entries: None,
            wanted: Vec::new(),
            has_layers: false,
            textures: HashMap::new(),
        }
    }

    /// What is installed, where the user was last; the first time where the most of it is.
    pub(crate) fn show_installed(&mut self, service: &Arc<Service>) {
        let mine = self.mine.clone().unwrap_or_else(|| {
            let entries = self.entries(service);
            let groups = entries.catalog.as_deref().map(shelves::groups);
            mine::most(&groups.unwrap_or_default(), &entries.all)
        });
        self.mine = Some(mine.clone());
        self.page = Page::Installed(mine);
        self.removing = None;
    }

    pub(crate) fn open(&mut self, id: &str) {
        if !matches!(self.page, Page::One(_)) {
            self.before = self.page.clone();
        }
        self.license = None;
        self.page = Page::One(id.to_owned());
    }

    /// A picture of the catalog's in `rect`, filling it; its place while it is not here.
    pub(crate) fn picture(
        &mut self,
        ui: &Ui,
        service: &Arc<Service>,
        picture: Option<&Remote>,
        rect: Rect,
        radius: f32,
    ) {
        let p = ui.painter();
        if !ui.is_rect_visible(rect) {
            return;
        }
        let small = rect.width() * ui.pixels_per_point() <= SMALL as f32 * 1.2;
        let texture = picture.and_then(|picture| {
            let key = (picture.sha256.clone(), small);
            if let Some(texture) = self.textures.get(&key) {
                return Some(texture.clone());
            }
            let Picture::Ready(large, little) = service.picture(picture) else {
                return None;
            };
            let image = if small { little } else { large };
            let options = egui::TextureOptions::LINEAR;
            let texture = ui.ctx().load_texture("market picture", image, options);
            self.textures.insert(key, texture.clone());
            Some(texture)
        });
        let Some(texture) = texture else {
            p.rect_filled(rect, radius, color::FIELD);
            let icon = Rect::from_center_size(rect.center(), vec2(22.0, 22.0));
            icons::paint(p, icon, Icon::Graphic, color::TEXT_DISABLED);
            return;
        };
        // The middle of it, as much as fits the shape of `rect`.
        let size = texture.size_vec2();
        let scale = (rect.width() / size.x).max(rect.height() / size.y);
        let part = rect.size() / (size * scale);
        let uv = Rect::from_center_size(pos2(0.5, 0.5), part);
        egui::Image::new(&texture)
            .uv(uv)
            .corner_radius(radius)
            .paint_at(ui, rect);
    }
}

/// The name of an installed plug-in in the user's language.
pub(crate) fn name_of(plugin: &Installed) -> &str {
    let theirs = plugin.locale.get(&["plugin", "name"]);
    theirs.unwrap_or(&plugin.manifest.plugin.name)
}

impl Panel for MarketPanel {
    fn search(&mut self, text: &str) {
        self.search = text.to_owned();
        self.page = Page::Found(On::All);
    }

    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        let Some(service) = cx.resources.get::<Arc<Service>>().cloned() else {
            return;
        };
        if std::mem::take(&mut service.state().show_ae) {
            self.page = Page::Installed(Mine::AfterEffects(0));
            self.mine = Some(Mine::AfterEffects(0));
            self.search.clear();
        }
        let installed = matches!(self.page, Page::Installed(_));
        if installed && !self.ae.open {
            service.check_ae();
        }
        if !matches!(self.page, Page::Installed(Mine::AfterEffects(_)))
            && std::mem::take(&mut self.ae.acknowledged)
            && let Some(s) = service.sources()
        {
            s.list.acknowledge();
        }
        self.ae.open = installed;
        self.ae.snapshot = service.sources().map(|s| s.list.get()).unwrap_or_default();
        service.shown(!std::mem::replace(&mut self.opened, true));
        if service.state().offline.is_some() {
            ui.ctx().request_repaint_after(crate::service::AGAIN);
        }
        if std::mem::take(&mut service.state().show_installed) {
            self.show_installed(&service);
        }
        // (Each frame: a click in the Timeline is no event here.)
        let view = cx.resources.get::<Arc<dyn bae_script::ScriptView>>();
        self.has_layers = view.is_some_and(|view| !view.selection().layers.is_empty());
        let whole = ui.available_rect_before_wrap();
        let side = Rect::from_min_size(whole.min, vec2(SIDE_W, whole.height()));
        let right = Rect::from_min_max(pos2(side.right() + 1.0, whole.top()), whole.max);
        let bar = Rect::from_min_size(right.min, vec2(right.width(), BAR_H));
        let page = Rect::from_min_max(pos2(right.left(), bar.bottom()), right.max);
        let line = egui::Stroke::new(1.0, color::SEPARATOR);
        ui.painter()
            .vline(side.right() + 0.5, whole.y_range(), line);
        ui.painter()
            .hline(right.x_range(), bar.bottom() - 0.5, line);
        let foot = Rect::from_min_max(pos2(side.left(), side.bottom() - FOOT_H), side.max);
        let list = Rect::from_min_max(side.min, foot.right_top());
        let mut list_ui = ui.new_child(UiBuilder::new().max_rect(list));
        list_ui.set_clip_rect(list.intersect(ui.clip_rect()));
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .id_salt("market kinds")
            .show(&mut list_ui, |ui| self.side_ui(ui, &service));
        ui.painter().hline(foot.x_range(), foot.top() + 0.5, line);
        let mut foot_ui = ui.new_child(UiBuilder::new().max_rect(foot.shrink2(vec2(0.0, 6.0))));
        let submit = side_entry(&mut foot_ui, tr("Submit a Plug-in"), None, false);
        let help = "Make your own effects, presets, templates and scripts, and put them into the market. The guide opens in the browser.";
        if submit.on_hover_text(tr(help)).clicked() {
            let guide = bae_platform::links::plug_in_guide(lang().tag());
            ui.ctx().open_url(egui::OpenUrl::new_tab(guide));
        }
        if self.bar_ui(&mut ui.new_child(UiBuilder::new().max_rect(bar))) {
            let request = OpenRequest {
                title: tr("Install Plug-in").to_owned(),
                filters: vec![(tr("BAE plug-in").to_owned(), vec!["baeplugin".to_owned()])],
                multiple: true,
                folders: true,
            };
            for path in SharedFilePicker::open(cx.resources, &request) {
                self.show_installed(&service);
                service.install_file(path);
            }
        }
        let mut page = ui.new_child(UiBuilder::new().max_rect(page));
        page.set_clip_rect(page.max_rect().intersect(ui.clip_rect()));
        match self.page.clone() {
            Page::Found(on) => self.cards_ui(&mut page, &service, on),
            Page::Installed(Mine::AfterEffects(which)) => {
                self.ae.show(&mut page, &service, which, &self.search)
            }
            Page::Installed(mine) => self.installed_ui(&mut page, &service, &mine),
            Page::One(id) => self.details_ui(&mut page, &service, &id),
        }
        ui.allocate_rect(whole, Sense::hover());
        self.ae.confirm(ui.ctx(), cx.stage, &service);
        crate::ask::ui(ui.ctx(), &service);
        for Invocation { id, params } in self.wanted.drain(..) {
            cx.invoke_with(&id, params);
        }
    }

    fn on_close(&mut self, cx: &mut PanelContext<'_>) {
        // Nobody can answer any more.
        if let Some(service) = cx.resources.get::<Arc<Service>>() {
            if self.ae.acknowledged
                && let Some(s) = service.sources()
            {
                s.list.acknowledge();
            }
            while !service.state().asked.is_empty() {
                service.answer(false);
            }
        }
    }

    fn save_state(&self) -> Option<serde_json::Value> {
        Some(serde_json::json!({
            "installed": matches!(self.page, Page::Installed(_)),
            "mine": self.mine.as_ref().map(Mine::to_string),
            "order": self.order.id(),
            "closed": self.closed,
        }))
    }
}

impl MarketPanel {
    fn side_ui(&mut self, ui: &mut Ui, service: &Arc<Service>) {
        let shown = match &self.page {
            Page::One(_) => self.before.clone(),
            page => page.clone(),
        };
        let on = match &shown {
            Page::Found(on) => on.clone(),
            _ => On::All,
        };
        let mine = match &shown {
            Page::Installed(mine) => Some(mine),
            _ => None,
        };
        let entries = mine.map(|m| (m, self.entries(service)));
        let (updates, all, lines) = {
            let state = service.state();
            let catalog = state.catalog.as_ref();
            let listed = catalog.iter().flat_map(|k| &k.plugins);
            let listed: Vec<_> = listed.filter(|p| p.available()).collect();
            let groups = catalog
                .map(|catalog| shelves::groups(catalog))
                .unwrap_or_default();
            let lines = match &entries {
                None => shelves::lines(&groups, &listed, &on),
                Some((mine, entries)) => mine::lines(&groups, &entries.all, mine),
            };
            (
                state.updates.len() + self.ae.updates(&state.updates),
                listed.len(),
                lines,
            )
        };
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.add_space(10.0);
        let mut go = None;
        let mut entry = |ui: &mut Ui, text: &str, count: Option<(usize, bool)>, page: Page| {
            if side_entry(ui, text, count, shown == page).clicked() {
                go = Some(page);
            }
        };
        entry(
            ui,
            tr("All Plug-ins"),
            Some((all, false)),
            Page::Found(On::All),
        );
        let marked = (updates > 0).then_some((updates, true));
        let on = mine.is_some();
        let installed = side_entry(ui, tr("Installed"), marked, on).clicked();
        ui.add_space(12.0);
        side_heading(ui, tr(if on { "Installed" } else { "Kinds" }));
        if let Some((_, entries)) = &entries {
            entry(
                ui,
                tr("All"),
                Some((
                    entries.all.len()
                        + self
                            .ae
                            .snapshot
                            .active
                            .iter()
                            .filter(|p| p.market.is_none())
                            .count(),
                    false,
                )),
                Page::Installed(Mine::On(On::All)),
            );
            let newer = updates;
            if newer > 0 {
                entry(
                    ui,
                    tr("With Updates"),
                    Some((newer, false)),
                    Page::Installed(Mine::Updates),
                );
            }
        }
        for line in lines {
            let title = format!("{}{}", "    ".repeat(line.depth), line.title);
            let page = if on {
                Page::Installed(Mine::On(line.on))
            } else {
                Page::Found(line.on)
            };
            entry(ui, &title, Some((line.count, false)), page);
        }
        if on {
            for (which, title) in [
                "From After Effects",
                "AE Plug-ins",
                "Scripts & Panels",
                "CEP Extensions",
            ]
            .into_iter()
            .enumerate()
            {
                let count = self.ae.count(which as u8);
                if which == 0 || count != 0 {
                    let indent = if which == 0 { "" } else { "    " };
                    let title = format!("{indent}{}", tr(title));
                    entry(
                        ui,
                        &title,
                        Some((count, false)),
                        Page::Installed(Mine::AfterEffects(which as u8)),
                    );
                }
            }
        }
        if installed && !on {
            self.show_installed(service);
        } else if let Some(page) = go {
            if let Page::Installed(mine) = &page {
                self.mine = Some(mine.clone());
            }
            self.page = page;
            self.removing = None;
        }
    }

    /// The search field, and whether a file is to be chosen.
    fn bar_ui(&mut self, ui: &mut Ui) -> bool {
        let row = ui.max_rect().shrink2(vec2(PAD, 0.0));
        let mut ui = ui.new_child(
            UiBuilder::new()
                .max_rect(row)
                .layout(Layout::left_to_right(Align::Center)),
        );
        let width = (row.width() - 190.0).clamp(120.0, 380.0);
        let before = self.search.clone();
        widgets::search_field(&mut ui, &mut self.search, width);
        // Whoever types looks for something, whatever is shown: among what is installed while that
        // is, unless it is an address to install from.
        let address = || !matches!(bae_market::Address::parse(&self.search), Ok(None));
        let stays = match self.page {
            Page::Found(_) => true,
            Page::Installed(_) => !address(),
            Page::One(_) => false,
        };
        if self.search != before && !stays {
            self.page = Page::Found(On::All);
        }
        let button = ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            dialog::pill(ui, tr("Install from File..."), false, true).clicked()
        });
        button.inner
    }
}

fn side_heading(ui: &mut Ui, text: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    ui.painter().text(
        rect.left_center() + vec2(16.0, 0.0),
        egui::Align2::LEFT_CENTER,
        text,
        theme::small(),
        color::TEXT_DIM,
    );
}

/// A line of the left side. `count`: how many, and whether they want something of the user.
fn side_entry(ui: &mut Ui, text: &str, count: Option<(usize, bool)>, on: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ENTRY_H), Sense::click());
    let resp = resp.labeled(egui::WidgetType::Button, text.trim_start());
    let p = ui.painter();
    let inner = rect.shrink2(vec2(6.0, 0.0));
    let fill = match (on, resp.hovered()) {
        (true, _) => color::BUTTON_ON,
        (false, true) => color::HOVER,
        (false, false) => Color32::TRANSPARENT,
    };
    p.rect_filled(inner, 4.0, fill);
    let ink = if on { color::TEXT_STRONG } else { color::TEXT };
    // (A long word of another language ends in “…”, before the number.)
    let room = inner.width() - 10.0 - if count.is_some() { 34.0 } else { 8.0 };
    let words = crate::cards::lines(p, text, room, 1, ink);
    let at = inner.left_center() + vec2(10.0, -words.size().y / 2.0);
    p.galley(at, words, ink);
    if let Some((n, wants)) = count {
        let galley = p.layout_no_wrap(n.to_string(), theme::small(), Color32::WHITE);
        let center = inner.right_center() - vec2(14.0, 0.0);
        if wants {
            let width = (galley.size().x + 10.0).max(16.0);
            let badge = Rect::from_center_size(center, vec2(width, 16.0));
            p.rect_filled(badge, 8.0, color::ACCENT_DARK);
        }
        let ink = if wants {
            color::ON_ACCENT
        } else {
            color::TEXT_DIM
        };
        p.galley_with_override_text_color(center - galley.size() / 2.0, galley, ink);
    }
    resp
}
