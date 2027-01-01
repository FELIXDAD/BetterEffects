//! One history picker for Project Settings, File > Collaborate and the first invitation.
//! The document owns policy, persistence and the list of outstanding receipts.
use bae_ui::dialog::{self, Alert, AlertButton, AlertKind, Outcome};
use bae_ui::{PanelContext, tr};
use egui::{Id, Ui};

use super::{Dialog, SharedDialogs, fields, shared};

pub const OPEN: &str = "collab.retention";
pub const APPLY: &str = "collab.apply_retention";
pub const TITLE: &str = "Keep Edit History...";
const LABEL: &str = "Keep Edit History";
const FIRST: &str = "Editing Together";
const OPTIONS: [&str; 4] = ["All", "7 Days", "1 Day", "1 Hour"];
const SELECTED: &str = "The other editor chose: {choice}";
const CHANGED: &str = "History setting changed: {choice}";
const NOTE: &str = "Keep each edit for this long, then keep only versions.";
const ALL_NOTE: &str = "Keep every edit and every named version.";
const TIP: &str = "BAE saves versions less often as they age, up to six months. Named versions are always kept. If detailed history exceeds twice the current project size (minimum 20 MB), BAE turns the oldest synced edits into versions early.";
const LARGE: &str = "This project is already very large. BAE will keep its full history for now.";
const ALL_TIP: &str = "This choice applies to everyone in the project. Choosing a time limit keeps older versions and reduces file size.";
const WAITING: &str = "Waiting for {name} to sync";
const STOP: &str = "Stop Waiting";
const RELEASE: &str = "Stop waiting for {name} when you click OK";
const CONFIRM: &str = "Stop waiting for {name} to sync? Older edits may be removed. Their offline edits will be saved in a separate project and will not be merged automatically.";
const LEGACY: &str =
    "They are using an older version of BAE and will need to upgrade before rejoining.";
const READ_ONLY: &str = "You can only view this project’s history settings.";

pub(super) const ZH: &[(&str, &str)] = &[
    (TITLE, "保留编辑历史…"),
    (LABEL, "保留编辑历史"),
    (FIRST, "开始协作"),
    (SELECTED, "对方已选：{choice}"),
    (CHANGED, "设置已变：{choice}"),
    ("Keep for 7 days", "保留 7 天"),
    ("Keep for 1 day", "保留 1 天"),
    ("Keep for 1 hour", "保留 1 小时"),
    ("Keep All", "全部保留"),
    ("7 Days", "7 天"),
    ("1 Day", "1 天"),
    ("1 Hour", "1 小时"),
    (NOTE, "这段时间内保留每一步，更早的只保留版本节点。"),
    (ALL_NOTE, "保留每一步编辑和所有命名版本。"),
    (LARGE, "这个项目本身很大，历史先不删。"),
    (
        TIP,
        "自动版本越早越稀疏，最多保留半年，命名版本永久保留。编辑明细超过当前项目大小的两倍（最低 20 MB）时，较早且已同步的明细会提前收成节点。",
    ),
    (
        ALL_TIP,
        "这项设置对项目里的所有人都生效。选择保留时长可以减小文件，较早的版本节点仍会保留。",
    ),
    (WAITING, "正在等 {name} 同步"),
    (STOP, "不再等待"),
    (RELEASE, "点“确定”后将不再等待 {name}"),
    (
        CONFIRM,
        "不再等待 {name} 同步？较早的编辑明细可能被清理。对方离线时的修改以后会另存成一份，不会自动合进来。",
    ),
    (LEGACY, "对方用的是旧版 BAE，要升级后才能回来。"),
    (READ_ONLY, "此项目的历史设置只能查看。"),
];

/// The order in the dropdown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Period {
    #[default]
    All,
    Week,
    Day,
    Hour,
}
const PERIODS: [Period; 4] = [Period::All, Period::Week, Period::Day, Period::Hour];

impl Period {
    fn message(self, template: &str) -> String {
        let choice = match self {
            Self::All => "Keep All",
            Self::Week => "Keep for 7 days",
            Self::Day => "Keep for 1 day",
            Self::Hour => "Keep for 1 hour",
        };
        tr(template).replace("{choice}", tr(choice))
    }

    pub fn changed_message(self) -> String {
        self.message(CHANGED)
    }
}

/// Names need not be unique. Recheck the version warning as well as the stable ID.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waiting {
    pub id: String,
    pub name: String,
    pub legacy: bool,
}

impl Waiting {
    fn prompt(&self) -> String {
        let mut text = tr(CONFIRM).replace("{name}", &self.name);
        if self.legacy {
            text.push_str("\n\n");
            text.push_str(tr(LEGACY));
        }
        text
    }
}

#[derive(Clone, Debug, Default)]
pub struct Status {
    pub generation: u64,
    pub current: Option<Period>,
    pub writable: bool,
    pub ask: bool,
    pub too_big: bool,
    pub blockers: Vec<Waiting>,
}

impl Status {
    fn tooltip(&self, period: Period) -> String {
        let tip = tr(if period == Period::All { ALL_TIP } else { TIP });
        if self.too_big {
            format!("{tip}\n\n{}", tr(LARGE))
        } else {
            tip.to_owned()
        }
    }
}

/// Consumed by the shell after the frame. An invocation alone cannot release a client.
#[derive(Debug)]
pub struct Change {
    pub generation: u64,
    pub previous: Option<Period>,
    pub value: Period,
    pub first: bool,
    pub release: Vec<Waiting>,
}

#[derive(Debug, Default)]
pub(super) struct History {
    pub status: Status,
    asked: Option<u64>,
    change: Option<Change>,
}

impl SharedDialogs {
    /// Update on a document or presence change and on opening either editor.
    pub fn publish_retention(&self, status: Status, open: bool) {
        let mut d = self.lock();
        let active = match d.open.as_mut() {
            Some(Dialog::Retention(editor)) => Some(editor.as_mut()),
            Some(Dialog::ProjectSettings(settings)) => settings.history.as_mut(),
            _ => None,
        }
        .filter(|editor| editor.generation == status.generation);
        let editing = active.is_some();
        // A presence-only refresh must preserve an unfinished local edit.
        if let Some(editor) = active
            && !editor.first
            && editor.previous != status.current
        {
            *editor = Editor::new(&status, false);
        }
        let ask = status.writable && status.ask && d.history.asked != Some(status.generation);
        if ask {
            d.history.asked = Some(status.generation);
        }
        let first = ask && !open && !editing;
        let editor = (first || open).then(|| Editor::new(&status, first));
        d.history.status = status;
        if let Some(editor) = editor {
            let dialog = Dialog::Retention(Box::new(editor));
            if d.open.is_none() {
                d.open = Some(dialog);
            } else if first {
                d.waiting.push_back(dialog);
            }
        }
    }

    pub fn take_retention_change(&self) -> Option<Change> {
        self.lock().history.change.take()
    }
}

#[derive(Clone, Debug)]
pub struct Editor {
    generation: u64,
    previous: Option<Period>,
    chosen: Period,
    first: bool,
    confirm: Option<Waiting>,
    release: Vec<Waiting>,
}

impl Editor {
    pub(super) fn new(status: &Status, first: bool) -> Self {
        Self {
            generation: status.generation,
            previous: status.current,
            chosen: if first {
                Period::Day
            } else {
                status.current.unwrap_or_default()
            },
            first,
            confirm: None,
            release: Vec::new(),
        }
    }

    pub(super) fn ui(&mut self, ctx: &egui::Context, cx: &mut PanelContext<'_>) -> bool {
        let id = Id::new("bae-ui-motion.retention");
        let dialogs = shared(cx.resources);
        let status = dialogs.lock().history.status.clone();
        if self.generation != status.generation {
            return false;
        }
        if self.first {
            if let Some(period) = status.current {
                cx.notice(period.message(SELECTED));
                return false;
            }
            if !status.ask || !status.writable {
                return false;
            }
        }
        let confirming = self.confirmation(ctx, id);
        let title = if self.first { FIRST } else { LABEL };
        let shown = dialog::window(ctx, id, tr(title), |ui| {
            fields::rows(ui);
            ui.set_width(438.0);
            self.fields(ui, &status);
            if self.first {
                dialog::button_row(ui, true, tr("OK"), tr("Keep All"))
            } else {
                fields::buttons(ui, status.writable)
            }
        });
        if confirming {
            return true;
        }
        match shown {
            Some(Outcome::Ok) => {
                self.submit(cx);
            }
            Some(Outcome::Cancel) | None
                if shown.is_some() || dialog::closed_by_title_bar(ctx, id) =>
            {
                // Refusing a limit is an explicit choice too. Never discard edits on Esc.
                if self.first {
                    self.chosen = Period::All;
                    self.submit(cx);
                }
            }
            _ => return true,
        }
        false
    }

    pub(super) fn submit(&mut self, cx: &mut PanelContext<'_>) -> bool {
        if self.chosen == Period::All {
            self.release.clear();
        }
        if !self.first
            && self.chosen == self.previous.unwrap_or_default()
            && self.release.is_empty()
        {
            return false;
        }
        let dialogs = shared(cx.resources);
        dialogs.lock().history.change = Some(Change {
            generation: self.generation,
            previous: self.previous,
            value: self.chosen,
            first: self.first,
            release: std::mem::take(&mut self.release),
        });
        cx.invoke(APPLY);
        true
    }

    pub(super) fn confirmation(&mut self, ctx: &egui::Context, id: Id) -> bool {
        let Some(client) = &self.confirm else {
            return false;
        };
        let question = Alert::new(
            AlertKind::Warning,
            client.prompt(),
            vec![
                AlertButton::new(tr(STOP)),
                AlertButton::new(tr("Cancel")).cancel().default(),
            ],
        );
        if let Some(button) = dialog::alert(ctx, id.with("stop_waiting"), &question) {
            let client = self.confirm.take().expect("confirming a client");
            if button == 0 {
                self.release.push(client);
            }
        }
        true
    }

    pub(super) fn fields(&mut self, ui: &mut Ui, status: &Status) {
        let writable = self.generation == status.generation && status.writable;
        let row = ui
            .horizontal(|ui| {
                let label = tr(LABEL);
                ui.label(label);
                let labels = OPTIONS.map(tr);
                ui.add_enabled_ui(writable, |ui| {
                    let shown = labels[self.chosen as usize];
                    if let Some(i) = bae_ui::widgets::list_dropdown(
                        ui,
                        ui.id().with("history-period"),
                        shown,
                        Some(self.chosen as usize),
                        &labels.map(Some),
                        144.0,
                        label,
                    ) {
                        self.chosen = PERIODS[i];
                    }
                });
            })
            .response;
        let tip = |ui: &mut Ui| {
            ui.label(status.tooltip(self.chosen));
        };
        row.on_hover_ui(tip);
        let note = if !writable {
            READ_ONLY
        } else if self.chosen == Period::All {
            ALL_NOTE
        } else {
            NOTE
        };
        let text = egui::RichText::new(tr(note)).color(bae_ui::theme::color::TEXT_DIM);
        ui.add(egui::Label::new(text).wrap()).on_hover_ui(tip);
        if self.chosen == Period::All || status.blockers.is_empty() {
            return;
        }
        egui::ScrollArea::vertical()
            .max_height(100.0)
            .show(ui, |ui| {
                for client in &status.blockers {
                    let Waiting { id, name, .. } = client;
                    let pending = self.release.contains(client);
                    let label = if pending { "Undo" } else { STOP };
                    ui.push_id(id, |ui| {
                        ui.horizontal(|ui| {
                            let name = if name.is_empty() { id } else { name };
                            let waiting =
                                tr(if pending { RELEASE } else { WAITING }).replace("{name}", name);
                            let width = ui.available_width()
                                - dialog::widest(ui, &[tr(STOP), tr("Undo")])
                                - 52.0;
                            ui.allocate_ui(egui::vec2(width, dialog::CONTROL_H), |ui| {
                                ui.set_width(width);
                                ui.add(egui::Label::new(waiting).truncate())
                                    .on_hover_text(format!("{name}\n{id}"));
                            });
                            if dialog::pill(ui, tr(label), false, writable).clicked() {
                                if pending {
                                    self.release.retain(|pair| pair != client);
                                } else {
                                    self.confirm = Some(client.clone());
                                }
                            }
                        });
                    });
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_projects_explain_the_pause_without_changing_the_period() {
        let mut status = Status {
            current: Some(Period::Hour),
            ..Default::default()
        };
        assert_eq!(status.tooltip(Period::Hour), tr(TIP));
        status.too_big = true;
        let editor = Editor::new(&status, false);
        assert_eq!(editor.chosen, Period::Hour);
        for period in PERIODS {
            assert!(status.tooltip(period).ends_with(tr(LARGE)));
        }
        assert!(status.tooltip(editor.chosen).contains("20 MB"));
    }

    #[test]
    fn only_older_editors_trigger_the_upgrade_warning() {
        let mut client = Waiting {
            id: "desk".into(),
            name: "Sam".into(),
            legacy: false,
        };
        let prompt = client.prompt();
        assert!(prompt.contains("Sam"));
        assert!(prompt.contains("will not be merged automatically"));
        assert!(!prompt.contains(tr(LEGACY)));
        client.legacy = true;
        assert_eq!(client.prompt(), format!("{prompt}\n\n{}", tr(LEGACY)));
    }

    #[test]
    fn menu_refresh_preserves_drafts_until_an_actual_choice_arrives() {
        let dialogs = SharedDialogs::default();
        let mut status = Status {
            writable: true,
            ask: true,
            ..Default::default()
        };
        dialogs.publish_retention(status.clone(), true);
        {
            let mut d = dialogs.lock();
            let Some(Dialog::Retention(editor)) = &mut d.open else {
                panic!("missing menu")
            };
            assert!(!editor.first);
            editor.chosen = Period::Week;
        }
        let chosen = || match &dialogs.lock().open {
            Some(Dialog::Retention(editor)) => editor.chosen,
            _ => panic!("menu closed"),
        };
        status.ask = false;
        dialogs.publish_retention(status.clone(), false);
        assert_eq!(chosen(), Period::Week);
        status.current = Some(Period::All);
        dialogs.publish_retention(status, false);
        assert_eq!(chosen(), Period::All);
    }

    #[test]
    fn only_a_first_writable_invitation_prompts_once_per_project() {
        let dialogs = SharedDialogs::default();
        let mut status = Status::default();
        dialogs.publish_retention(status.clone(), false);
        assert!(!dialogs.is_open());
        status.ask = true;
        dialogs.publish_retention(status.clone(), false);
        assert!(!dialogs.is_open(), "not writable");
        status.writable = true;
        dialogs.publish_retention(status.clone(), false);
        let Some(Dialog::Retention(editor)) = dialogs.lock().open.take() else {
            panic!("missing prompt")
        };
        assert_eq!(editor.chosen, Period::Day);
        dialogs.publish_retention(status.clone(), false);
        assert!(!dialogs.is_open(), "same invitation twice");
        status.generation += 1;
        dialogs.publish_retention(status, false);
        assert!(dialogs.is_open());
    }
}
