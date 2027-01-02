//! A joined project's local requirements. The host resolves files and
//! checks the marketplace on a background snapshot, never on a UI frame.
use crate::{
    hub::Answer,
    teams::{AMBER, GREEN},
};
use bae_model::Stage;
use bae_ui::{
    PanelContext, dialog,
    i18n::{Lang, lang},
    theme::color,
    tr,
};
use egui::{Context, Id, Ui, vec2};
use std::path::PathBuf;
use std::sync::{Arc, mpsc};

pub struct Missing {
    pub name: String,
}

#[derive(Default)]
pub struct Report {
    pub fonts: Vec<Missing>,
    pub plugins: Vec<Missing>,
    pub footage: Vec<String>,
    pub bytes: u64,
    pub bytes_per_second: u64,
    pub version: Option<String>,
    pub version_action: Option<&'static str>,
    pub team: Option<String>,
}

impl Report {
    fn different_version(&self) -> bool {
        self.version
            .as_deref()
            .is_some_and(|v| v != bae_platform::VERSION)
    }

    fn open_label(&self) -> &'static str {
        if self.different_version()
            || !self.fonts.is_empty()
            || !self.plugins.is_empty()
            || !self.footage.is_empty()
        {
            "Skip and Open"
        } else {
            "Open Project"
        }
    }

    fn minutes(&self) -> Option<u64> {
        (self.bytes_per_second > 0 && self.bytes > 0)
            .then(|| self.bytes.div_ceil(self.bytes_per_second).div_ceil(60))
    }
}

type Scan = dyn Fn(&Stage, Option<PathBuf>) -> Option<Report> + Send + Sync;
pub enum Installation {
    Available(String),
    Failed(String),
    Installing,
    Installed,
    Unlisted,
}

pub struct Setup {
    pub project: String,
    pub read_only: bool,
    pub scan: Arc<Scan>,
    pub install: Box<dyn Fn(&str) + Send + Sync>,
    pub status: Box<dyn Fn(&str) -> Installation + Send + Sync>,
}

fn choose_folder(resources: &bae_app::Resources) -> Option<PathBuf> {
    resources
        .get::<bae_ui::files::SharedFilePicker>()?
        .0
        .pick_folder(tr("Choose Folder"))
}

pub(crate) struct Form {
    setup: Setup,
    task: Option<mpsc::Receiver<Option<Report>>>,
    report: Option<Report>,
    failed: bool,
}

impl Form {
    pub(crate) fn new(setup: Setup) -> Self {
        Self {
            setup,
            task: None,
            report: None,
            failed: false,
        }
    }

    fn scan(&mut self, ctx: &Context, stage: &Stage, folder: Option<PathBuf>) {
        let read = stage.snapshot_reader();
        let wake = ctx.clone();
        let scan = self.setup.scan.clone();
        let (tx, rx) = mpsc::channel();
        self.task = Some(rx);
        self.failed = false;
        let _ = std::thread::Builder::new()
            .name("bae-team-setup".into())
            .spawn(move || {
                let _ = tx.send(read().ok().and_then(|stage| scan(&stage, folder)));
                wake.request_repaint();
            });
    }

    pub(crate) fn ui(&mut self, ctx: &Context, id: Id, cx: &PanelContext<'_>) -> Answer {
        if self.report.is_none() && self.task.is_none() && !self.failed {
            self.scan(ctx, cx.stage, None);
        }
        if let Some(rx) = &self.task {
            match rx.try_recv() {
                Ok(report) => {
                    self.failed = report.is_none();
                    self.report = report;
                    self.task = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.failed = true;
                    self.task = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let mut again = false;
        let mut folder = None;
        let mut answer = None;
        let shown = dialog::window(ctx, id, tr("Getting Ready"), |ui| {
            let width = if lang() == Lang::En { 510. } else { 420. };
            ui.set_width(width);
            let report = self.report.as_ref();
            dialog::line(ui, 26., |ui| {
                dot(ui, true);
                ui.label(tr("Joined"));
                dialog::at_x(ui, value_x());
                if let Some(name) = report
                    .and_then(|r| r.team.as_deref())
                    .filter(|n| *n != self.setup.project)
                {
                    ui.allocate_ui(vec2(105., 22.), |ui| {
                        ui.add(egui::Label::new(egui::RichText::new(name).strong()).truncate());
                    });
                    ui.add_space(6.);
                    ui.label("·");
                    ui.add_space(6.);
                }
                ui.allocate_ui(vec2((ui.available_width() - 80.).max(40.), 22.), |ui| {
                    ui.add(egui::Label::new(&self.setup.project).truncate());
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(tr(if self.setup.read_only {
                        "View Only"
                    } else {
                        "Can Edit"
                    }));
                });
            });
            ui.separator();
            if self.task.is_some() {
                ui.label(tr("Checking this computer…"));
            } else if self.failed {
                ui.label(tr("Could not check this computer. Try again or skip."));
            } else if let Some(report) = report {
                egui::ScrollArea::vertical()
                    .max_height(310.)
                    .show(ui, |ui| {
                        let version = bae_platform::VERSION;
                        let description = match report.version.as_deref() {
                            Some(team) if team != version => tr("Local {local}  →  Team {team}")
                                .replace("{local}", version)
                                .replace("{team}", team),
                            _ => version.to_owned(),
                        };
                        if row(
                            ui,
                            "BAE Version",
                            &description,
                            !report.different_version(),
                            report.version_action,
                            None,
                        ) {
                            answer = Some(Some(("app.check_updates", true.into())));
                        }
                        for (title, items) in
                            [("Fonts", &report.fonts), ("Plug-ins", &report.plugins)]
                        {
                            if items.is_empty() {
                                row(ui, title, tr("Ready"), true, None, None);
                            }
                            for (i, item) in items.iter().enumerate() {
                                let missing = if title == "Fonts" {
                                    "Missing Fonts"
                                } else {
                                    "Missing Plug-ins"
                                };
                                let status = if title == "Plug-ins" {
                                    (self.setup.status)(&item.name)
                                } else {
                                    Installation::Unlisted
                                };
                                let (caption, action) = match &status {
                                    Installation::Installing => {
                                        ctx.request_repaint_after(
                                            std::time::Duration::from_millis(350),
                                        );
                                        (format!("{} · {}", item.name, tr("Installing…")), None)
                                    }
                                    Installation::Installed => {
                                        (format!("{} · {}", item.name, tr("Installed")), None)
                                    }
                                    Installation::Available(id) | Installation::Failed(id) => {
                                        (item.name.clone(), Some(id))
                                    }
                                    Installation::Unlisted => (item.name.clone(), None),
                                };
                                if row(
                                    ui,
                                    if i == 0 { missing } else { "" },
                                    &caption,
                                    false,
                                    action.map(|_| "Install"),
                                    None,
                                ) && let Some(id) = action
                                {
                                    (self.setup.install)(id);
                                }
                                if matches!(status, Installation::Failed(_)) {
                                    ui.colored_label(
                                        ui.visuals().warn_fg_color,
                                        tr("Install failed. Retry or skip."),
                                    );
                                }
                            }
                        }
                        if report.footage.is_empty() {
                            row(ui, "Footage", tr("Ready"), true, None, None);
                        } else {
                            let count =
                                tr("{n} missing").replace("{n}", &report.footage.len().to_string());
                            if row(
                                ui,
                                "Footage",
                                &count,
                                false,
                                Some("Choose Folder"),
                                Some(&report.footage),
                            ) {
                                folder = choose_folder(cx.resources);
                                again = folder.is_some();
                            }
                            ui.label(tr("Choose a shared folder or relink these files before exporting originals."));
                            egui::ScrollArea::vertical().id_salt("missing-originals")
                                .max_height(90.).show(ui, |ui| {
                                    for name in &report.footage {
                                        ui.label(name);
                                    }
                                });
                        }
                        let speed = report.minutes().map_or_else(
                            || {
                                tr(if report.footage.is_empty() {
                                    "No transfer needed"
                                } else {
                                    "Too little data to estimate"
                                })
                                .to_owned()
                            },
                            |n| tr("About {n} min to transfer").replace("{n}", &n.to_string()),
                        );
                        row(ui, "Network", &speed, true, None, None);
                    });
            }
            ui.separator();
            dialog::line(ui, 28., |ui| {
                if ui
                    .add_enabled_ui(self.task.is_none(), |ui| {
                        dialog::button(ui, tr("Check Again"), 0.)
                    })
                    .inner
                    .clicked()
                {
                    again = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = report.map_or("Skip and Open", Report::open_label);
                    if dialog::pill(ui, tr(label), true, true).clicked() {
                        answer = Some(None);
                    }
                });
            });
        });
        if shown.is_none() && dialog::closed_by_title_bar(ctx, id)
            || ctx.input(|i| i.key_pressed(egui::Key::Escape))
        {
            return Some(None);
        }
        if again && self.task.is_none() {
            self.scan(ctx, cx.stage, folder);
        }
        answer
    }
}

fn dot(ui: &mut Ui, ok: bool) {
    let (r, _) = ui.allocate_exact_size(vec2(12., 18.), egui::Sense::hover());
    ui.painter()
        .circle_filled(r.center(), 3.75, if ok { GREEN } else { AMBER });
}

fn value_x() -> f32 {
    if lang() == Lang::En { 132. } else { 98. }
}

fn row(
    ui: &mut Ui,
    title: &str,
    text: &str,
    ok: bool,
    action: Option<&str>,
    names: Option<&[String]>,
) -> bool {
    dialog::line(ui, 26., |ui| {
        if !title.is_empty() {
            dot(ui, ok);
            ui.label(tr(title));
        }
        dialog::at_x(ui, value_x());
        let width = (ui.available_width() - if action.is_some() { 112. } else { 4. }).max(55.);
        let response = ui
            .allocate_ui(vec2(width, 22.), |ui| {
                ui.add(
                    egui::Label::new(egui::RichText::new(text).color(color::TEXT_STRONG))
                        .truncate(),
                )
            })
            .inner;
        if let Some(names) = names {
            response.on_hover_ui(|ui| {
                for name in names.iter().take(20) {
                    ui.label(name);
                }
                if names.len() > 20 {
                    ui.label("…");
                }
            });
        } else {
            response.on_hover_text(text);
        }
        action.is_some_and(|action| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                dialog::button(ui, tr(action), 0.).clicked()
            })
            .inner
        })
    })
}

pub(crate) const ZH: &[(&str, &str)] = &[
    ("Getting Ready", "准备工作"),
    ("Joined", "已加入"),
    ("Can Edit", "可编辑"),
    ("View Only", "仅查看"),
    ("Checking this computer…", "正在检查…"),
    (
        "Could not check this computer. Try again or skip.",
        "检查失败，可重试或跳过。",
    ),
    (
        "Local {local}  →  Team {team}",
        "本机 {local}  →  团队 {team}",
    ),
    ("BAE Version", "BAE 版本"),
    ("Update", "更新"),
    ("Release Page", "查看该版本"),
    ("Fonts", "字体"),
    ("Plug-ins", "插件"),
    ("Missing Fonts", "缺失字体"),
    ("Missing Plug-ins", "缺少插件"),
    ("Ready", "已就绪"),
    ("Install", "安装"),
    ("Installing…", "正在安装…"),
    ("Installed", "已安装"),
    ("Install failed. Retry or skip.", "安装失败，可重试或跳过。"),
    ("Footage", "素材"),
    (
        "Choose a shared folder or relink these files before exporting originals.",
        "导出原片前请选择共享文件夹，或重新链接以下文件。",
    ),
    ("{n} missing", "缺 {n} 个"),
    ("Choose Folder", "选择文件夹"),
    ("Network", "网速"),
    ("About {n} min to transfer", "约 {n} 分钟传完"),
    ("No transfer needed", "无需传输"),
    ("Too little data to estimate", "数据不足，暂时无法估算"),
    ("Check Again", "重新检查"),
    ("Open Project", "打开项目"),
    ("Skip and Open", "跳过并打开"),
];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_chosen_footage_folder_restarts_the_scan() {
        use bae_ui::files::{FilePicker, OpenRequest, SharedFilePicker};
        struct Choice(Option<PathBuf>);
        impl FilePicker for Choice {
            fn open(&self, _: &OpenRequest) -> Vec<PathBuf> {
                panic!("a project picker cannot select a footage directory")
            }
            fn pick_folder(&self, _: &str) -> Option<PathBuf> {
                self.0.clone()
            }
        }
        let mut resources = bae_app::Resources::new();
        assert_eq!(choose_folder(&resources), None);
        resources.insert(SharedFilePicker::new(Choice(None)));
        assert_eq!(choose_folder(&resources), None);
        let selected = std::env::temp_dir();
        resources.insert(SharedFilePicker::new(Choice(Some(selected.clone()))));
        assert_eq!(choose_folder(&resources), Some(selected));
    }
    #[test]
    fn opening_after_setup_remains_optional_and_never_invents_a_rate() {
        let mut report = Report::default();
        assert_eq!(report.open_label(), "Open Project");
        assert_eq!(report.minutes(), None);
        report.version = Some("0.0.1".into());
        assert_eq!(report.open_label(), "Skip and Open");
        report.version = Some(bae_platform::VERSION.into());
        report.footage.push("clip.mov".into());
        report.bytes = 181_000;
        assert_eq!(report.open_label(), "Skip and Open");
        assert_eq!(report.minutes(), None);
        report.bytes_per_second = 1000;
        assert_eq!(report.minutes(), Some(4));
        report.footage.clear();
        report.fonts.push(Missing {
            name: "Missing".into(),
        });
        assert_eq!(report.open_label(), "Skip and Open");
        report.fonts.clear();
        assert_eq!(report.open_label(), "Open Project");
    }
}
