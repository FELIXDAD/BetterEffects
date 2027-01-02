//! Installed ▸ From After Effects. Only a click in this panel can change the
//! exclusion list. No path, package or command is supplied by a plug-in.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use bae_platform::discovered::{CEP, Discoveries, NATIVE, PANEL, Product, Products, SCRIPT};
use bae_ui::dialog::{self, Outcome};
use bae_ui::icons::{self, Icon};
use bae_ui::theme::{self, color};
use bae_ui::{Accessible as _, tr, widgets};
use egui::{Align, Layout, Rect, Sense, Ui, UiBuilder, pos2, vec2};

use crate::Service;
use crate::installed::{ACTION_ROW, INLINE_ACTIONS};

pub enum Request {
    Check,
    Search,
    Remove(BTreeSet<String>),
    Restore(BTreeSet<String>),
    Update(BTreeSet<String>),
}

pub struct Sources {
    pub list: Discoveries,
    pub turn: Mutex<()>,
    pub change: Box<dyn Fn(Request) -> bool + Send + Sync>,
    pub reason: fn(&str) -> String,
}

#[derive(Default)]
pub(crate) struct View {
    pub snapshot: Arc<Products>,
    pub open: bool,
    vendor: String,
    expanded: BTreeSet<String>,
    selected: BTreeSet<String>,
    restoring: BTreeSet<String>,
    removing: BTreeSet<String>,
    uses: Option<usize>,
    removed: bool,
    pub acknowledged: bool,
}

const HEIGHT: f32 = 54.;
const GAP: f32 = 6.;
const LINE: f32 = 23.;
const LEFT: f32 = 59.;

fn in_group(p: &Product, which: u8) -> bool {
    match which {
        1 => p.kind == NATIVE,
        2 => matches!(p.kind, SCRIPT | PANEL),
        3 => p.kind == CEP,
        _ => true,
    }
}

fn label(p: &Product) -> &'static str {
    match p.kind {
        PANEL => "Script Panel",
        SCRIPT => "AE Script",
        CEP => "CEP Extension",
        _ => "AE Plug-in",
    }
}

fn toggle(ids: &mut BTreeSet<String>, id: &str) {
    if !ids.remove(id) {
        ids.insert(id.into());
    }
}

pub(crate) fn source_label(p: &Product) -> &'static str {
    tr(if p.from_market {
        "Using market version"
    } else {
        "Using AE version"
    })
}

pub(crate) fn update_ae(ui: &mut Ui, service: &Arc<Service>, p: &Product) {
    if p.update.is_empty() {
        return;
    }
    if service.state().pending_ae.contains_key(&p.id) {
        ui.add(
            egui::Label::new(tr(if service.busy() {
                "Updates after playback and export stop"
            } else {
                "Updating…"
            }))
            .truncate(),
        );
        return;
    }
    if dialog::pill(
        ui,
        tr(if p.market.is_some() {
            "Update from AE"
        } else {
            "Update"
        }),
        false,
        true,
    )
    .clicked()
    {
        service.scan(Request::Update(BTreeSet::from([p.id.clone()])));
    }
}

fn row_height(p: &Product, compact: bool) -> f32 {
    if !compact {
        return HEIGHT;
    }
    let extra = p.market.is_some() && (!p.update.is_empty() || !p.problem.is_empty());
    HEIGHT + ACTION_ROW * if extra { 2. } else { 1. }
}

impl View {
    pub fn count(&self, which: u8) -> usize {
        self.snapshot
            .active
            .iter()
            .filter(|p| in_group(p, which))
            .count()
    }

    pub fn updates(&self, market: &[bae_market::Update]) -> usize {
        self.snapshot
            .active
            .iter()
            .filter(|p| {
                !p.update.is_empty()
                    && !market
                        .iter()
                        .any(|u| p.market.as_deref() == Some(u.installed.id()))
            })
            .count()
    }

    pub fn update_all(&self, service: &Arc<Service>) {
        let updates = service.state().updates.clone();
        let ids: BTreeSet<_> = self
            .snapshot
            .active
            .iter()
            .filter(|p| {
                !p.update.is_empty()
                    && !updates
                        .iter()
                        .any(|u| !u.is_major() && p.market.as_deref() == Some(u.installed.id()))
            })
            .map(|p| p.id.clone())
            .collect();
        if !ids.is_empty() {
            service.scan(Request::Update(ids));
        }
    }

    pub fn filtered(&self, which: u8, search: &str, updates: bool) -> Vec<Arc<Product>> {
        let words = search.to_lowercase();
        self.snapshot
            .active
            .iter()
            .filter(|p| {
                in_group(p, which)
                    && (!updates || !p.update.is_empty())
                    && (words.is_empty() || p.matches(&words))
            })
            .cloned()
            .collect()
    }

    pub fn show(&mut self, ui: &mut Ui, service: &Arc<Service>, which: u8, search: &str) {
        if self.snapshot.corrupt {
            ui.label(tr(
                "The removed list was unreadable. All products are available again.",
            ));
        }
        if let Some(why) = &self.snapshot.error {
            ui.label(tr("The removed list could not be saved."))
                .on_hover_text(why);
        }
        let mut rows = self.filtered(which, search, false);
        let compact = ui.available_width() - 10. < INLINE_ACTIONS;
        let heading = |ui: &mut Ui| {
            ui.strong(tr("From After Effects"));
            ui.label(tr("{n} products").replace("{n}", &rows.len().to_string()));
        };
        if compact {
            ui.horizontal(heading);
        }
        ui.horizontal(|ui| {
            if !compact {
                heading(ui);
            }
            ui.with_layout(
                Layout::right_to_left(Align::Center).with_main_wrap(compact),
                |ui| {
                    if dialog::pill(ui, tr("Search Again"), false, true).clicked() {
                        service.scan(Request::Search);
                    }
                    let has_updates = self.updates(&[]) != 0 || !service.state().updates.is_empty();
                    if has_updates && dialog::pill(ui, tr("Update All"), true, true).clicked() {
                        self.update_all(service);
                        service.update_all();
                    }
                },
            );
        });
        let vendors: BTreeSet<_> = rows
            .iter()
            .map(|p| p.vendor.as_str())
            .filter(|v| !v.is_empty())
            .collect();
        let names: Vec<_> = std::iter::once(tr("All vendors")).chain(vendors).collect();
        let mut selected = names
            .iter()
            .position(|v| *v == self.vendor)
            .unwrap_or_default();
        let mut all = None;
        ui.horizontal(|ui| {
            ui.add_space(11.);
            let mut checked = rows
                .iter()
                .filter(|p| selected == 0 || p.vendor == self.vendor)
                .peekable();
            let mut value =
                checked.peek().is_some() && checked.all(|p| self.selected.contains(&p.id));
            if widgets::checkbox(ui, &mut value, tr("Select All")).changed() {
                all = Some(value);
            }
            widgets::dropdown(
                ui,
                "ae vendor",
                &mut selected,
                &names,
                ui.available_width().min(144.),
            );
            self.vendor = if selected == 0 {
                String::new()
            } else {
                names[selected].to_owned()
            };
            // Reserve a full button height even while the selection is empty.
            ui.set_min_height(32.);
        });
        rows.retain(|p| self.vendor.is_empty() || p.vendor == self.vendor);
        if let Some(on) = all {
            self.selected.clear();
            if on {
                self.selected.extend(rows.iter().map(|p| p.id.clone()));
            }
        }
        if !self.selected.is_empty() {
            let ids: BTreeSet<_> = rows
                .iter()
                .filter(|p| self.selected.contains(&p.id))
                .map(|p| p.id.clone())
                .collect();
            if !ids.is_empty() {
                if compact {
                    ui.add_space(32.);
                }
                let mut at = ui.min_rect();
                at.max.x = ui.max_rect().right();
                at.min.y = at.max.y - 32.;
                at.min.x = at.min.x.max(at.max.x - 280.);
                let right = &mut ui.new_child(
                    UiBuilder::new()
                        .max_rect(at)
                        .layout(Layout::right_to_left(Align::Center)),
                );
                if dialog::pill(right, tr("Remove Selected"), true, true).clicked() {
                    self.removing = ids.clone();
                }
                right.label(tr("{n} selected").replace("{n}", &ids.len().to_string()));
            }
        }
        ui.add_space(6.);
        let words = search.to_lowercase();
        let removed: Vec<_> = self
            .snapshot
            .removed
            .iter()
            .filter(|p| {
                in_group(p, which)
                    && (self.vendor.is_empty() || self.vendor == p.vendor)
                    && p.matches(&words)
            })
            .cloned()
            .collect();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .id_salt(("ae", which))
            .show_viewport(ui, |ui, view| {
                let compact = ui.available_width() - 10. < INLINE_ACTIONS;
                let buttons = if ui.available_width() < 276. {
                    72.
                } else {
                    36.
                };
                let h = self.height(&rows, compact)
                    + if removed.is_empty() {
                        0.
                    } else {
                        36. + if self.removed {
                            buttons + self.height(&removed, compact)
                        } else {
                            0.
                        }
                    };
                let (all, _) = ui.allocate_exact_size(
                    vec2((ui.available_width() - 10.).max(0.), h),
                    Sense::hover(),
                );
                self.rows(ui, service, all, view, &rows, false);
                if !removed.is_empty() {
                    let top = self.height(&rows, compact);
                    let rect = Rect::from_min_size(
                        all.min + vec2(LEFT - 24., top),
                        vec2(all.width() - LEFT, 36.),
                    );
                    let title = format!("{}   {}", tr("Removed"), removed.len());
                    let mark =
                        Rect::from_center_size(rect.left_center() + vec2(6., 0.), vec2(11., 11.));
                    icons::paint(
                        ui.painter(),
                        mark,
                        if self.removed {
                            Icon::ChevronDown
                        } else {
                            Icon::ChevronRight
                        },
                        color::TEXT,
                    );
                    widgets::clipped_text(
                        ui.painter(),
                        rect.left_center() + vec2(24., 0.),
                        &title,
                        theme::body(),
                        color::TEXT,
                        rect.width() - 24.,
                    );
                    if ui
                        .interact(rect, ui.id().with("removed"), Sense::click())
                        .labeled_toggle(
                            egui::WidgetType::CollapsingHeader,
                            tr("Removed"),
                            self.removed,
                        )
                        .clicked()
                    {
                        self.removed = !self.removed;
                    }
                    if self.removed {
                        // Both actions apply to the list under this header, including
                        // rows outside the viewport but never those hidden by a filter.
                        let bar = Rect::from_min_size(
                            all.min + vec2(0., top + 36.),
                            vec2(all.width(), buttons),
                        );
                        let actions = &mut ui.new_child(
                            UiBuilder::new()
                                .max_rect(bar)
                                .layout(Layout::left_to_right(Align::Center).with_main_wrap(true)),
                        );
                        let any = removed.iter().any(|p| self.restoring.contains(&p.id));
                        let selected =
                            dialog::pill(actions, tr("Restore Selected"), true, any).clicked();
                        let all_rows =
                            dialog::pill(actions, tr("Restore All"), false, true).clicked();
                        if selected || all_rows {
                            let ids = removed
                                .iter()
                                .filter(|p| all_rows || self.restoring.contains(&p.id))
                                .map(|p| p.id.clone())
                                .collect();
                            self.restoring.clear();
                            service.scan(Request::Restore(ids));
                        }
                        let shift = vec2(0., top + 36. + buttons);
                        self.rows(
                            ui,
                            service,
                            all.translate(shift),
                            view.translate(-shift),
                            &removed,
                            true,
                        );
                    }
                }
            });
        self.acknowledged |= rows.iter().any(|r| r.updated);
    }

    fn item_height(&self, p: &Product, compact: bool) -> f32 {
        row_height(p, compact)
            + GAP
            + if self.expanded.contains(&p.id) {
                LINE * p.effects.len().div_ceil(3) as f32 + 8.
            } else {
                0.
            }
    }

    pub fn height(&self, rows: &[Arc<Product>], compact: bool) -> f32 {
        rows.iter().map(|p| self.item_height(p, compact)).sum()
    }

    pub fn rows(
        &mut self,
        ui: &mut Ui,
        service: &Arc<Service>,
        all: Rect,
        view: Rect,
        rows: &[Arc<Product>],
        removed: bool,
    ) {
        let mut top = 0.;
        for p in rows {
            if top > view.bottom() {
                break;
            }
            let h = self.item_height(p, all.width() < INLINE_ACTIONS);
            if top + h >= view.top() {
                let rect = Rect::from_min_size(all.min + vec2(0., top), vec2(all.width(), h - GAP));
                let child = &mut ui.new_child(UiBuilder::new().max_rect(rect).id_salt(&p.id));
                self.row(child, service, p, rect, removed);
            }
            top += h;
        }
    }

    fn row(&mut self, ui: &mut Ui, service: &Arc<Service>, p: &Product, rect: Rect, removed: bool) {
        let selection = if removed {
            &mut self.restoring
        } else {
            &mut self.selected
        };
        let mut selected = selection.contains(&p.id);
        let bg = if selected {
            color::ROW_SELECTED
        } else if ui.rect_contains_pointer(rect) {
            color::HOVER
        } else {
            color::ROW
        };
        ui.painter().rect_filled(rect, 5., bg);
        let mut first = rect;
        first.set_height(HEIGHT);
        let y = first.center().y;
        let x = first.left() + LEFT;
        {
            let left = first.shrink2(vec2(13., 0.));
            let ui = &mut ui.new_child(
                UiBuilder::new()
                    .max_rect(left)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            let label;
            let name = if removed {
                label = tr("Select {name}").replace("{name}", &p.name);
                &label
            } else {
                &p.name
            };
            if widgets::checkbox_named(ui, &mut selected, "", name, 0.).changed() {
                toggle(selection, &p.id);
            }
        }
        let expanded = self.expanded.contains(&p.id);
        if !p.effects.is_empty() {
            let mark = Rect::from_center_size(pos2(x - 18., y), vec2(11., 11.));
            icons::paint(
                ui.painter(),
                mark,
                if expanded {
                    Icon::ChevronDown
                } else {
                    Icon::ChevronRight
                },
                color::TEXT,
            );
            let area = Rect::from_min_max(
                pos2(x - 26., first.top()),
                pos2(x + first.width() * 0.22, first.bottom()),
            );
            if ui
                .interact(area, ui.id().with("expand"), Sense::click())
                .labeled_toggle(egui::WidgetType::CollapsingHeader, &p.name, expanded)
                .clicked()
            {
                toggle(&mut self.expanded, &p.id);
            }
        }
        let compact = first.width() < INLINE_ACTIONS;
        let right = &mut crate::installed::action_row(ui, first, first.left(), 12., &p.id);
        let action = tr(if removed { "Restore" } else { "Uninstall" });
        let retiring = !removed && service.state().pending_ae.get(&p.id) == Some(&true);
        if retiring {
            right.add(
                egui::Label::new(tr(if service.busy() {
                    "Removes after playback and export stop"
                } else {
                    "Removing…"
                }))
                .truncate(),
            );
        } else if dialog::pill(right, action, false, true)
            .labeled(egui::WidgetType::Button, &format!("{action} {}", p.name))
            .clicked()
        {
            if removed {
                self.restoring.remove(&p.id);
                service.scan(Request::Restore([p.id.clone()].into()));
            } else {
                self.removing = BTreeSet::from([p.id.clone()]);
            }
        }
        if !removed && !retiring {
            update_ae(right, service, p);
            if let Some(id) = &p.market
                && service.state().update(id).is_some()
                && dialog::pill(right, tr("Update from Market"), false, true).clicked()
            {
                service.install(id);
            }
        }
        if !removed
            && !retiring
            && !p.problem.is_empty()
            && right.link(tr("Search Again")).clicked()
        {
            service.scan(Request::Search);
        }
        let end = if compact {
            first.right() - 12.
        } else {
            right.min_rect().left() - 8.
        };
        // All rows share the same column starts. Only the space for the
        // final value depends on which actions the product offers.
        let room = (first.right() - 12. - x).max(0.);
        let columns = [x, x + room * 0.28, x + room * 0.52, end];
        let painter = ui.painter().clone();
        let draw = |col: usize, dy: f32, text: &str, ink, font| {
            let width = end.min(columns[col + 1]) - columns[col] - 6.;
            if width < 12. || text.is_empty() {
                return;
            }
            widgets::clipped_text(&painter, pos2(columns[col], y + dy), text, font, ink, width);
        };
        let details = [p.vendor.as_str(), &p.version]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        draw(
            0,
            if details.is_empty() { 0. } else { -9. },
            &p.name,
            color::TEXT_STRONG,
            theme::bold(ui.ctx(), 12.5).unwrap_or_else(theme::body),
        );
        draw(0, 9., &details, color::TEXT_DIM, theme::body());
        let Some(file) = p.files.first() else { return };
        let parent = file.parent().unwrap_or(file);
        let source = parent
            .parent()
            .and_then(|d| d.parent())
            .and_then(|d| parent.strip_prefix(d).ok())
            .unwrap_or(parent);
        let kind = if p.market.is_some() {
            source_label(p)
        } else {
            tr(label(p))
        };
        draw(1, -9., kind, color::TEXT, theme::body());
        draw(
            1,
            9.,
            &source.display().to_string(),
            color::TEXT_DIM,
            theme::body(),
        );
        let note = if !p.problem.is_empty() {
            service
                .sources()
                .map_or_else(|| p.problem.clone(), |s| (s.reason)(&p.problem))
        } else if !p.update.is_empty() {
            format!("{} → {}", p.version, p.update)
        } else if p.updated {
            tr("Updated to {version}").replace("{version}", &p.version)
        } else if !p.effects.is_empty() {
            tr("{n} effects").replace("{n}", &p.effects.len().to_string())
        } else {
            String::new()
        };
        draw(
            2,
            0.,
            &note,
            if p.problem.is_empty() {
                color::TEXT
            } else {
                color::TRAFFIC_CLOSE
            },
            theme::body(),
        );
        ui.interact(first, ui.id().with("source"), Sense::hover())
            .on_hover_text(format!(
                "{}\n{details}\n{kind}\n{}\n{note}",
                p.name,
                file.display()
            ));
        if !expanded {
            return;
        }
        let width = (first.right() - x) / 3.;
        for (i, (_, name)) in p.effects.iter().enumerate() {
            let at = pos2(
                x + (i % 3) as f32 * width,
                first.top() + row_height(p, compact) + 13. + (i / 3) as f32 * LINE,
            );
            if painter.clip_rect().expand(LINE).contains(at) {
                widgets::clipped_text(&painter, at, name, theme::body(), color::TEXT, width - 8.);
            }
        }
    }

    pub fn confirm(
        &mut self,
        ctx: &egui::Context,
        stage: &bae_model::Stage,
        service: &Arc<Service>,
    ) {
        if self.removing.is_empty() {
            return;
        }
        let count = self.removing.len();
        let n = *self.uses.get_or_insert_with(|| {
            let names: BTreeSet<_> = self
                .snapshot
                .active
                .iter()
                .filter(|p| self.removing.contains(&p.id))
                .flat_map(|p| p.effects.iter().map(|(key, _)| key.as_str()))
                .collect();
            if names.is_empty() {
                return 0;
            }
            stage
                .traverse()
                .into_iter()
                .filter(|path| {
                    let Some(effect) = stage
                        .prim(path)
                        .filter(|p| p.is_a(&bae_model::PrimType::EFFECT))
                    else {
                        return false;
                    };
                    effect
                        .value("match_name")
                        .and_then(|v| v.as_str())
                        .map(bae_model::effect::registered_name)
                        .is_some_and(|s| names.contains(s))
                })
                .count()
        });
        let id = egui::Id::new("remove scanned products");
        let title = tr("Remove {n} selected products?").replace("{n}", &count.to_string());
        let choice = dialog::window(ctx, id, &title, |ui| {
            ui.set_width(440.);
            ui.label(tr("This only removes them from BAE. Your After Effects plug-ins, scripts and extensions stay untouched."));
            if n > 0 {
                ui.label(
                    tr("This project uses them in {n} places.").replace("{n}", &n.to_string()),
                );
            }
            ui.add_space(14.);
            dialog::buttons_labeled(ui, true, tr("Remove from BAE"), tr("Cancel"))
        });
        match choice {
            Some(Outcome::Ok) => {
                service.scan(Request::Remove(std::mem::take(&mut self.removing)));
                self.selected.clear();
            }
            Some(Outcome::Cancel) => self.removing.clear(),
            _ if dialog::closed_by_title_bar(ctx, id) => self.removing.clear(),
            _ => return,
        }
        self.uses = None;
    }
}
