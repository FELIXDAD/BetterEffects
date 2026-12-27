//! The window "Import from After Effects": at the left what there is of the After Effects
//! chosen at the top, at the right what is in the one selected, OK and Cancel at the top
//! right as in Preferences. After the import it says what was done and what was not.

use std::path::Path;
use std::sync::mpsc::{Receiver, channel};

use bae_host::ae_prefs::{self, AfterEffects};
use bae_ui::a11y::Accessible as _;
use bae_ui::dialog::{self, Choice};
use bae_ui::icons::{self, Icon};
use bae_ui::theme::{self, color};
use bae_ui::widgets;
use egui::{Align2, Rect, RichText, Sense, Ui, UiBuilder, Vec2, pos2, vec2};

use super::workspaces::{AeWorkspace, Whose};
use super::{Contents, Done, Kind, contents};
use crate::i18n::tr;

/// The window's request to the shell: a folder is to be chosen.
pub const CHOOSE_FOLDER: &str = "ae_import.choose_folder";

/// The window's content: as wide as Preferences.
const SIZE: Vec2 = vec2(892.0, 560.0);
const LIST_W: f32 = 262.0;
const ROW: f32 = 44.0;
/// Below the line with the After Effects and the one that says it is open.
const TOP: f32 = 64.0;
/// The line about the last import.
const FOOT: f32 = 34.0;

/// What is asked for in the window.
#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    Import,
    ChooseFolder,
    PutBack,
    Close,
}

/// Something that can be imported, and whether it is to be.
struct Pick<T> {
    of: T,
    on: bool,
}

/// What the After Effects chosen has.
struct Found {
    contents: Contents,
    workspaces: Vec<Pick<usize>>,
    panels: bool,
}

pub struct Window {
    all: Vec<AfterEffects>,
    at: usize,
    found: Option<Found>,
    reading: Option<Receiver<Contents>>,
    shown: Kind,
    done: Option<Done>,
    /// What the last import was from, if it can be put back.
    last: Option<String>,
    repaint: egui::Context,
}

impl Window {
    /// Opens on what `kind` has, for the newest of `all`. `last`: what the last import was
    /// from.
    pub fn new(
        all: Vec<AfterEffects>,
        kind: Kind,
        last: Option<String>,
        ctx: &egui::Context,
    ) -> Self {
        let mut window = Window {
            all,
            at: 0,
            found: None,
            reading: None,
            shown: kind,
            done: None,
            last,
            repaint: ctx.clone(),
        };
        window.read();
        window
    }

    /// Reads what the one chosen has, on a thread of its own.
    fn read(&mut self) {
        self.found = None;
        self.reading = None;
        let Some(ae) = self.all.get(self.at).cloned() else {
            return;
        };
        let (tell, told) = channel();
        let ctx = self.repaint.clone();
        let thread = std::thread::Builder::new().name("bae-ae-import".into());
        let started = thread.spawn(move || {
            _ = tell.send(contents(&ae));
            ctx.request_repaint();
        });
        match started {
            Ok(_) => self.reading = Some(told),
            Err(error) => tracing::warn!("After Effects' settings are not read: {error}"),
        }
    }

    /// Waits for what is being read (tests).
    #[cfg(test)]
    pub fn wait(&mut self) {
        if let Some(contents) = self.reading.take().and_then(|r| r.recv().ok()) {
            self.take(contents);
        }
    }

    fn take(&mut self, contents: Contents) {
        let workspaces = contents.workspaces.iter().enumerate();
        let picks = workspaces.map(|(of, (_, whose))| Pick {
            of,
            on: *whose != Whose::AesOwn,
        });
        self.found = Some(Found {
            workspaces: picks.collect(),
            panels: !contents.panels.is_empty(),
            contents,
        });
    }

    /// A folder the user chose, copied from another computer; `false`: there is nothing of
    /// After Effects in it.
    pub fn add_folder(&mut self, folder: &Path) -> bool {
        let mut found = ae_prefs::in_folder(folder);
        found.retain(|f| {
            self.all
                .iter()
                .all(|a| a.folder != f.folder || a.here != f.here)
        });
        if found.is_empty() {
            return false;
        }
        self.at = self.all.len();
        self.all.append(&mut found);
        self.read();
        true
    }

    pub fn after_effects(&self) -> Option<&AfterEffects> {
        self.all.get(self.at)
    }

    pub fn contents(&self) -> Option<&Contents> {
        self.found.as_ref().map(|f| &f.contents)
    }

    pub fn chosen_workspaces(&self) -> impl Iterator<Item = &(AeWorkspace, Whose)> {
        let found = self.found.iter();
        found.flat_map(|f| {
            let chosen = f.workspaces.iter().filter(|p| p.on);
            chosen.map(|p| &f.contents.workspaces[p.of])
        })
    }

    pub fn is_chosen(&self, kind: Kind) -> bool {
        match (&self.found, kind) {
            (Some(f), Kind::Workspaces) => f.workspaces.iter().any(|p| p.on),
            (Some(f), Kind::ScriptPanels) => f.panels,
            _ => false,
        }
    }

    /// Says what the import did; `last`: what can be put back now.
    pub fn finish(&mut self, done: Done, last: Option<String>) {
        self.last = last;
        let first = done.moved.first().map(|(kind, _)| *kind);
        self.shown = first.unwrap_or(self.shown);
        self.done = Some(done);
    }

    /// Everything was put back; `last`: what can be put back now.
    pub fn was_put_back(&mut self, last: Option<String>) {
        self.done = None;
        self.last = last;
    }

    /// Draws the window. `known`: whether BAE has a panel.
    pub fn show(&mut self, ctx: &egui::Context, known: &dyn Fn(&str) -> bool) -> Option<Answer> {
        if let Some(contents) = self.reading.as_ref().and_then(|r| r.try_recv().ok()) {
            self.reading = None;
            self.take(contents);
        }
        let id = egui::Id::new("bae.ae-import");
        let title = tr("Import from After Effects");
        match dialog::window(ctx, id, title, |ui| self.draw(ui, known)) {
            Some(answer) => answer,
            None if dialog::closed_by_title_bar(ctx, id) => Some(Answer::Close),
            None => None,
        }
    }

    fn draw(&mut self, ui: &mut Ui, known: &dyn Fn(&str) -> bool) -> Option<Answer> {
        let mut answer = None;
        let room = ui.ctx().content_rect().height() - dialog::TITLE_BAR_H - 2.0 * dialog::MARGIN;
        let size = vec2(SIZE.x, SIZE.y.min(room - 24.0).max(260.0));
        let (all, _) = ui.allocate_exact_size(size, Sense::hover());
        let part = |ui: &mut Ui, min: egui::Pos2, max: egui::Pos2| {
            let rect = Rect::from_min_max(min, max);
            let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
            child.set_clip_rect(rect.expand(1.0).intersect(ui.clip_rect()));
            child
        };
        let can_import = [Kind::Workspaces, Kind::ScriptPanels]
            .iter()
            .any(|kind| self.is_chosen(*kind));
        let (ok, cancel, ready) = match self.done {
            Some(_) => (tr("Done"), self.last.as_ref().map(|_| tr("Put Back")), true),
            None => (tr("Import"), Some(tr("Cancel")), can_import),
        };
        // OK and Cancel, one under the other; after the import Put Back is in Cancel's place.
        let bold = theme::bold(ui.ctx(), theme::metrics::FONT_SIZE);
        let font = bold.unwrap_or_else(theme::body);
        let width = [ok, cancel.unwrap_or_default()].map(|text| {
            let painter = ui.painter();
            let galley = painter.layout_no_wrap(text.to_owned(), font.clone(), color::TEXT);
            galley.size().x + 30.0
        });
        let width = width.into_iter().fold(76.0_f32, f32::max);
        let mut buttons = part(ui, pos2(all.right() - width, all.top()), all.max);
        buttons.spacing_mut().item_spacing.y = 8.0;
        let mut button = |text, default, enabled| {
            dialog::pill_width(&mut buttons, text, default, enabled, width).clicked()
        };
        let clicked_ok = button(ok, true, ready);
        let clicked_other = cancel.is_some_and(|text| button(text, false, true));
        let keys = dialog::keys(ui.ctx(), ready);
        if clicked_ok || keys == dialog::Outcome::Ok {
            answer = Some(match self.done {
                Some(_) => Answer::Close,
                None => Answer::Import,
            });
        } else if clicked_other && self.done.is_some() {
            answer = Some(Answer::PutBack);
        } else if clicked_other || keys == dialog::Outcome::Cancel {
            answer = Some(Answer::Close);
        }

        let right = all.right() - width - 12.0;
        let mut top = part(ui, all.min, pos2(right, all.top() + TOP));
        if self.top(&mut top) {
            answer = Some(Answer::ChooseFolder);
        }
        let last = self.last.clone().filter(|_| self.done.is_none());
        let foot = if last.is_some() { FOOT } else { 0.0 };
        let bottom = all.bottom() - foot;
        let list = Rect::from_min_max(
            pos2(all.left(), all.top() + TOP),
            pos2(all.left() + LIST_W, bottom),
        );
        let border = egui::Stroke::new(1.0, color::FIELD_BORDER);
        let inside = egui::StrokeKind::Inside;
        ui.painter().rect(list, 4.0, color::FIELD, border, inside);
        let mut rows = part(ui, list.min + Vec2::splat(1.0), list.max - Vec2::splat(1.0));
        let scroll = egui::ScrollArea::vertical().id_salt("ae import list");
        scroll.auto_shrink([false, false]).show(&mut rows, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(2.0);
            self.list(ui);
        });
        let mut page = part(
            ui,
            pos2(list.right() + 14.0, list.top()),
            pos2(right, bottom),
        );
        let scroll = egui::ScrollArea::vertical().id_salt(("ae import", self.shown as u8));
        scroll.auto_shrink([false, false]).show(&mut page, |ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            self.page(ui, known);
        });
        if let Some(from) = last {
            let mut line = part(ui, pos2(all.left(), bottom + foot - 24.0), all.max);
            line.horizontal(|ui| {
                if dialog::button(ui, tr("Put Back"), 0.0).clicked() {
                    answer = Some(Answer::PutBack);
                }
                let last = tr("Goes back to how BAE was before the import from {name}.");
                let last = last.replace("{name}", &from);
                ui.label(RichText::new(last).color(color::TEXT_DIM));
            });
        }
        answer
    }

    /// Which After Effects; whether a folder is to be chosen.
    fn top(&mut self, ui: &mut Ui) -> bool {
        let mut choose = false;
        if self.done.is_some() {
            let name = self.after_effects().map_or("", |ae| &ae.name);
            let said = tr("Imported from {name}").replace("{name}", name);
            ui.label(RichText::new(said).color(color::TEXT_STRONG));
            if self.last.is_some() {
                let more = tr("It can be put back later too: open this window again.");
                ui.label(RichText::new(more).color(color::TEXT_DIM));
            }
            return false;
        }
        let mut at = self.at;
        dialog::line(ui, 24.0, |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(tr("Settings of:"));
            if !self.all.is_empty() {
                let names: Vec<_> = self.all.iter().map(|ae| Choice::Item(&ae.name)).collect();
                dialog::dropdown(ui, "ae", &mut at, &names, 300.0);
            }
            choose = dialog::button(ui, tr("Choose Folder..."), 0.0)
                .on_hover_text(tr(
                    "The folder of an After Effects' settings, copied from another computer",
                ))
                .clicked();
        });
        if at != self.at {
            self.at = at;
            self.read();
        }
        if self.found.as_ref().is_some_and(|f| f.contents.open) {
            let open = tr(
                "After Effects is open. What was changed in it just now is written when it quits; this is what it wrote last.",
            );
            ui.label(RichText::new(open).color(color::TEXT_DIM));
        }
        choose
    }

    /// What there is of each kind.
    fn list(&mut self, ui: &mut Ui) {
        if let Some(done) = &self.done {
            for (kind, said) in done.moved.clone() {
                self.row(ui, kind, &said, Mark::Done);
            }
            return;
        }
        let Some(found) = &self.found else {
            if self.reading.is_some() {
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    ui.spinner();
                    ui.label(tr("Reading..."));
                });
            }
            return;
        };
        let contents = &found.contents;
        let on = found.workspaces.iter().filter(|p| p.on).count();
        let workspaces = match contents.workspaces.len() {
            0 => tr("None were changed or made").to_owned(),
            n => {
                let chosen = || found.workspaces.iter().filter(|p| p.on);
                let all = &contents.workspaces;
                let used = chosen().find(|p| all[p.of].1 == Whose::InUse);
                let front = used.or_else(|| chosen().next()).map(|p| &all[p.of].0.name);
                let said = match front {
                    Some(_) => tr("{on} of {n}, then “{name}” in front"),
                    None => tr("{on} of {n}"),
                };
                said.replace("{on}", &on.to_string())
                    .replace("{n}", &n.to_string())
                    .replace("{name}", front.map_or("", |f| f))
            }
        };
        let panels: Vec<_> = contents
            .panels
            .iter()
            .map(|p| script_name(&p.script))
            .collect();
        let panels = match panels.len() {
            0 => tr("None were open").to_owned(),
            n => tr("{n} open: {panels}")
                .replace("{n}", &n.to_string())
                .replace("{panels}", &panels.join(", ")),
        };
        let here = self.after_effects().is_some_and(|ae| ae.here);
        let counts = [
            ("{n}, from After Effects' folders", contents.plug_ins),
            ("{n}, in File ▸ Scripts and Window", contents.scripts),
        ];
        let counts = counts.map(|(said, n)| tr(said).replace("{n}", &n.to_string()));
        let marks = [
            Mark::check(found.workspaces.is_empty(), on > 0),
            Mark::check(contents.panels.is_empty(), found.panels),
        ];
        section(ui, tr("To Import"));
        self.row(ui, Kind::Workspaces, &workspaces, marks[0]);
        self.row(ui, Kind::ScriptPanels, &panels, marks[1]);
        if here {
            section(ui, tr("In Use Already"));
            self.row(ui, Kind::PlugIns, &counts[0], Mark::Done);
            self.row(ui, Kind::Scripts, &counts[1], Mark::Done);
        }
    }

    /// A row of the list: a click selects it, one on its box checks it.
    fn row(&mut self, ui: &mut Ui, kind: Kind, said: &str, mark: Mark) {
        let size = vec2(ui.available_width(), ROW);
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        let selected = self.shown == kind;
        let title = kind.title();
        let selectable = egui::WidgetType::SelectableLabel;
        let resp = resp.labeled_toggle(selectable, title, selected);
        if selected || resp.hovered() {
            let fill = if selected { color::HOVER } else { color::PANEL };
            ui.painter().rect_filled(rect, 0.0, fill);
        }
        let text = rect.left_top() + vec2(30.0, 14.0);
        let ink = if selected {
            color::TEXT_STRONG
        } else {
            color::TEXT
        };
        ui.painter()
            .text(text, Align2::LEFT_CENTER, title, theme::body(), ink);
        let mut job = egui::text::LayoutJob::simple_singleline(
            said.to_owned(),
            egui::FontId::proportional(11.0),
            color::TEXT_DIM,
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 38.0);
        let galley = ui.painter().layout_job(job);
        let at = pos2(text.x, rect.top() + 24.0);
        let place = Rect::from_min_size(at, galley.size());
        ui.painter().galley(at, galley, color::TEXT_DIM);
        let read = ui.interact(place, resp.id.with("said"), Sense::hover());
        read.labeled(egui::WidgetType::Label, said);
        let square = Rect::from_center_size(pos2(rect.left() + 15.0, text.y), Vec2::splat(16.0));
        match mark {
            Mark::Done => icons::paint(ui.painter(), square, Icon::Checkmark, color::CACHE_GREEN),
            Mark::None => {}
            Mark::Check(mut on) => {
                let mut check =
                    ui.new_child(UiBuilder::new().max_rect(square.translate(vec2(2.0, 0.0))));
                let name = tr("Import: {name}").replace("{name}", title);
                let clicked = widgets::checkbox(&mut check, &mut on, "");
                let clicked = clicked.labeled_toggle(egui::WidgetType::Checkbox, &name, on);
                if clicked.changed() || clicked.clicked() {
                    self.check(kind, on);
                }
            }
        }
        if resp.clicked() {
            self.shown = kind;
        }
    }

    /// Chooses all of a kind, or nothing. Again all: those that were chosen from the start.
    fn check(&mut self, kind: Kind, on: bool) {
        self.shown = kind;
        let Some(found) = &mut self.found else {
            return;
        };
        match kind {
            Kind::Workspaces => {
                let all = &found.contents.workspaces;
                let users = |p: &Pick<usize>| all[p.of].1 != Whose::AesOwn;
                let any = found.workspaces.iter().any(users);
                for pick in &mut found.workspaces {
                    pick.on = on && (!any || users(pick));
                }
            }
            Kind::ScriptPanels => found.panels = on,
            Kind::PlugIns | Kind::Scripts => {}
        }
    }

    /// What is in the kind selected.
    fn page(&mut self, ui: &mut Ui, known: &dyn Fn(&str) -> bool) {
        if let Some(done) = &self.done {
            if done.left.is_empty() {
                ui.label(tr("Everything was imported."));
                return;
            }
            dialog::group(ui, tr("Not Imported"), |ui| {
                dialog::line(ui, 20.0, |ui| {
                    let half = ui.available_width() * 0.5;
                    cell(ui, tr("What"), half, color::TEXT_DIM);
                    cell(ui, tr("Why"), half, color::TEXT_DIM);
                });
                for (what, why) in &done.left {
                    let height = 20.0;
                    dialog::line(ui, height, |ui| {
                        let half = ui.available_width() * 0.5;
                        cell(ui, what, half, color::TEXT_STRONG);
                        cell(ui, why, half, color::TEXT);
                    });
                }
            });
            return;
        }
        if self.all.is_empty() {
            note(
                ui,
                tr(
                    "There are no settings of an After Effects on this computer. To take over those of another computer, copy this folder here and choose it:",
                ),
            );
            note(
                ui,
                if cfg!(windows) {
                    r"C:\Users\…\AppData\Roaming\Adobe\After Effects"
                } else {
                    "~/Library/Preferences/Adobe/After Effects"
                },
            );
            return;
        }
        let Some(found) = &mut self.found else {
            return;
        };
        for (file, why) in &found.contents.unread {
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            let text = tr("{file} could not be read: {why}");
            note(ui, &text.replace("{file}", &name).replace("{why}", why));
        }
        match self.shown {
            Kind::Workspaces => workspaces_page(ui, found, known),
            Kind::ScriptPanels => panels_page(ui, &found.contents, known),
            Kind::PlugIns | Kind::Scripts => {
                note(
                    ui,
                    tr(match self.shown {
                        Kind::PlugIns => {
                            "BAE uses the plug-ins that are in After Effects' folders where they are."
                        }
                        _ => {
                            "The scripts in After Effects' folders are in File ▸ Scripts, their panels in the Window menu."
                        }
                    }),
                );
                note(
                    ui,
                    tr(
                        "Preferences ▸ Plug-in & Script Folders shows the folders; others can be added there.",
                    ),
                );
            }
        }
    }
}

/// What stands before a row.
#[derive(Clone, Copy)]
enum Mark {
    Check(bool),
    Done,
    None,
}

impl Mark {
    fn check(none: bool, on: bool) -> Self {
        if none { Mark::None } else { Mark::Check(on) }
    }
}

impl Kind {
    fn title(self) -> &'static str {
        tr(match self {
            Kind::Workspaces => "Workspaces",
            Kind::ScriptPanels => "Where Script Panels Are",
            Kind::PlugIns => "Plug-ins",
            Kind::Scripts => "Scripts",
        })
    }
}

fn section(ui: &mut Ui, text: &str) {
    let size = vec2(ui.available_width(), 24.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let font = egui::FontId::proportional(11.0);
    let at = rect.left_bottom() + vec2(8.0, -5.0);
    let align = Align2::LEFT_BOTTOM;
    ui.painter().text(at, align, text, font, color::TEXT_DIM);
}

fn note(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).color(color::TEXT)).wrap());
}

/// Text in a column `width` wide, cut where that ends.
fn cell(ui: &mut Ui, text: &str, width: f32, ink: egui::Color32) {
    let size = vec2(width, ui.available_height());
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), theme::body(), ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width - 10.0);
    let galley = ui.painter().layout_job(job);
    let cut = galley.elided;
    let at = pos2(rect.left(), rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(at, galley, ink);
    let resp = resp.labeled(egui::WidgetType::Label, text);
    if cut {
        resp.on_hover_text(text);
    }
}

/// `Motion Tools 2` of `Motion Tools 2.jsxbin`.
fn script_name(file: &str) -> &str {
    let mut ends = [".jsxbin", ".jsx", ".js"].iter();
    ends.find_map(|end| file.strip_suffix(end)).unwrap_or(file)
}

fn workspaces_page(ui: &mut Ui, found: &mut Found, known: &dyn Fn(&str) -> bool) {
    let all = &found.contents.workspaces;
    if all.is_empty() {
        note(
            ui,
            tr("After Effects keeps the workspaces that were made or changed; there are none."),
        );
        return;
    }
    dialog::group(ui, tr("Workspaces"), |ui| {
        for pick in &mut found.workspaces {
            let (workspace, whose) = &all[pick.of];
            dialog::line(ui, 22.0, |ui| {
                let half = ui.available_width() * 0.5;
                ui.allocate_ui(vec2(half, 22.0), |ui| {
                    ui.set_min_width(half);
                    widgets::checkbox(ui, &mut pick.on, &workspace.name);
                });
                let whose = tr(match whose {
                    Whose::InUse => "In use when After Effects quit",
                    Whose::Users => "Made by you",
                    Whose::AesOwn => "After Effects' own, changed",
                });
                cell(ui, whose, half, color::TEXT_DIM);
            });
        }
    });
    ui.add_space(6.0);
    note(
        ui,
        tr("They come into Window ▸ Workspace beside BAE's own, which stay as they are."),
    );
    let mut missing: Vec<String> = Vec::new();
    for pick in found.workspaces.iter().filter(|p| p.on) {
        for panel in all[pick.of].0.left_out(known) {
            if !missing.contains(&panel) {
                missing.push(panel);
            }
        }
    }
    if !missing.is_empty() {
        let text = tr("BAE does not have these panels, their places go to the others: {panels}.");
        let names: Vec<_> = missing.iter().map(|p| script_name(p)).collect();
        note(ui, &text.replace("{panels}", &names.join(", ")));
    }
}

fn panels_page(ui: &mut Ui, contents: &Contents, known: &dyn Fn(&str) -> bool) {
    if contents.panels.is_empty() {
        note(
            ui,
            tr("No script panel was open in the workspace After Effects used last."),
        );
        return;
    }
    dialog::group(ui, tr("Open When After Effects Quit"), |ui| {
        for panel in &contents.panels {
            dialog::line(ui, 20.0, |ui| {
                let half = ui.available_width() * 0.5;
                cell(ui, script_name(&panel.script), half, color::TEXT);
                if !known(&panel.panel) {
                    cell(
                        ui,
                        tr("BAE does not find this script."),
                        half,
                        color::TEXT_DIM,
                    );
                }
            });
        }
    });
    ui.add_space(6.0);
    note(
        ui,
        tr("They open beside the same panels as in After Effects."),
    );
}
