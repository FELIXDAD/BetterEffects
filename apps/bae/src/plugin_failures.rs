//! Startup choices for AE plug-ins, and diagnostics for other plug-in failures.

use bae_aex::catalog::NotLoaded;
use bae_plugin::{Notice, NoticeKind};
use bae_ui::dialog::{Alert, AlertKind};
use bae_ui::{Invocation, tr};

use crate::ui::NoticeAction;

/// The link of the notice.
pub const SHOW: &str = "plugins.show_not_loaded";

pub const ONE: &str = "1 plug-in could not be loaded";
pub const MANY: &str = "{n} plug-ins could not be loaded";
pub const DETAILS: &str = "Show Why";
pub const INTRO: &str =
    "BAE runs without these plug-ins. Layers that use their effects are shown without them.";
pub const BLOCKED: &str = "macOS blocks it because it was downloaded. Allow it in System Settings > Privacy & Security, then restart BAE.";
pub const CRASHED: &str =
    "It crashed while BAE read its effects. BAE tries it again the next time it starts.";
pub const GAVE_UP: &str = "It crashed each time BAE read its effects. BAE tries it again when the plug-in or BAE is updated, or when you click Search Again in Preferences > Plug-in & Script Folders.";
pub const SILENT: &str = "It did not answer when BAE read its effects: it may be waiting for its licence, or for a part of the system that hangs. BAE tries it again the next time it starts, after all the others.";
pub const LACKS: &str = "It did not start. It asked for parts of After Effects that BAE does not have yet: {suites}. BAE tries it again when the plug-in or BAE is updated.";
pub const RUNNER: &str = "BAE's own program that runs plug-ins (bae-aex-runner) did not start. An antivirus program may have removed or blocked it: allow it there, unpack BAE again and restart it.";
pub const RUNTIME: &str = "This computer does not have Microsoft's libraries it needs: {files}. Install \"Microsoft Visual C++ Redistributable\" (x64) from Microsoft's website, then click Search Again in Preferences > Plug-in & Script Folders, or restart BAE.";
pub const FILES: &str = "Missing files: {files}. If you copied the plug-in, copy the files that were next to it too, or install it with its installer. Then click Search Again in Preferences > Plug-in & Script Folders, or restart BAE.";
pub const OUTDATED: &str = "A library it needs is there, but too old. Install the newest \"Microsoft Visual C++ Redistributable\" (x64) and update Windows, then restart BAE.";
pub const OTHER_COMPUTER: &str = "It was made for other computers: for a 32-bit system or another processor. Install the version for this computer.";
pub const FORBIDDEN: &str = "Windows or an antivirus program does not let it run. Allow it there (on Windows 11 also look at Smart App Control), then click Search Again in Preferences > Plug-in & Script Folders, or restart BAE.";
pub const NO_ACCESS: &str = "BAE may not read it. Give your account the right to read this file or folder, then click Search Again in Preferences > Plug-in & Script Folders.";
pub const LEADS_NOWHERE: &str = "It is an alias, and what it stands for is not there now. Connect its disk or server, then click Search Again in Preferences > Plug-in & Script Folders.";
pub const CLOSED: &str = "Its own window was closed before it was done, for example to sign in or for its licence. To have it ask again, click Search Again in Preferences > Plug-in & Script Folders.";
pub const REFUSED: &str = "It did not start. It says: {says}. See if it works and is activated in After Effects, or install it again with its installer. Then click Search Again in Preferences > Plug-in & Script Folders, or restart BAE.";
pub const REFUSED_WITH: &str = "It did not start and does not say why (error {says}). See if it works and is activated in After Effects, or install it again with its installer. Then click Search Again in Preferences > Plug-in & Script Folders, or restart BAE.";
pub const NO_EFFECT: &str =
    "It has no effect in it that BAE could use. It may be for something else, or damaged.";
pub const MORE: &str = "And {n} more. Preferences > Plug-in & Script Folders has them all.";

/// The box names this many plug-ins.
const LISTED: usize = 8;

/// The plug-ins that failed since the user last looked at them.
#[derive(Default)]
pub struct PluginFailures(Vec<Notice>);

impl PluginFailures {
    /// Takes the load failures out of `notices`; whether there were any.
    pub fn collect(&mut self, notices: &mut Vec<Notice>) -> bool {
        let before = notices.len();
        notices.retain(|notice| {
            if notice.kind != NoticeKind::LoadFailed {
                return true;
            }
            // Again, for example another effect of the same file.
            self.0.retain(|n| n.plugin != notice.plugin);
            self.0.push(notice.clone());
            false
        });
        notices.len() < before
    }

    /// The line for all of them, and its link.
    pub fn notice(&self) -> (String, NoticeAction) {
        Self::line(self.0.len(), SHOW)
    }

    pub fn line(count: usize, action: &str) -> (String, NoticeAction) {
        let text = match count {
            1 => tr(ONE).to_owned(),
            n => tr(MANY).replace("{n}", &n.to_string()),
        };
        let action = NoticeAction {
            label: tr(DETAILS).to_owned(),
            invocation: Invocation::new(action),
        };
        (text, action)
    }

    /// The box behind the link; the next failure starts a new line.
    pub fn take_alert(&mut self) -> Option<Alert> {
        let failed = std::mem::take(&mut self.0);
        if failed.is_empty() {
            return None;
        }
        let mut text = tr(INTRO).to_owned();
        for notice in failed.iter().take(LISTED) {
            text += &format!("\n\n{}\n{}", notice.plugin, reason(&notice.detail));
        }
        if failed.len() > LISTED {
            let more = (failed.len() - LISTED).to_string();
            text += &format!("\n\n{}", tr(MORE).replace("{n}", &more));
        }
        Some(Alert::ok(AlertKind::Warning, text))
    }
}

pub const MANAGE: &str = "folders.failures";

pub struct Choices {
    source: std::sync::Arc<bae_aex::startup::Startup>,
    rows: Vec<bae_aex::startup::Failure>,
    error: Option<String>,
}

impl Choices {
    pub fn new(source: &std::sync::Arc<bae_aex::startup::Startup>) -> Self {
        Self {
            source: source.clone(),
            rows: source.rows(),
            error: None,
        }
    }

    /// The close button, Escape and OK all remember the current checkmarks.
    pub fn show(&mut self, ctx: &egui::Context) -> Option<bool> {
        use bae_ui::dialog;
        let id = egui::Id::new(MANAGE);
        let done = dialog::window(ctx, id, tr("Plug-in Startup"), |ui| {
            ui.set_width(528.0);
            if self.rows.is_empty() {
                ui.label(tr("No plug-ins failed to start."));
            } else {
                ui.horizontal(|ui| {
                    for (label, enabled) in [("Disable All", false), ("Enable All", true)] {
                        if dialog::button(ui, tr(label), 112.0).clicked() {
                            for row in &mut self.rows {
                                row.enabled = enabled;
                            }
                        }
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height(330.0)
                    .show(ui, |ui| {
                        for row in &mut self.rows {
                            ui.horizontal(|ui| show_row(ui, row));
                        }
                    });
            }
            if let Some(error) = &self.error {
                ui.label(error);
            }
            ui.add_space(8.0);
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), 26.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| dialog::pill(ui, tr("OK"), true, true).clicked(),
            )
            .inner
                || dialog::keys(ctx, true) != dialog::Outcome::None
        });
        if !done.unwrap_or_else(|| dialog::closed_by_title_bar(ctx, id)) {
            return None;
        }
        if self.rows.is_empty() {
            return Some(false);
        }
        match self.source.save(&self.rows) {
            Ok(changed) => Some(changed),
            Err(e) => {
                self.error = Some(
                    tr("Could not save plug-in choices. {error}")
                        .replace("{error}", &e.to_string()),
                );
                None
            }
        }
    }
}

fn show_row(ui: &mut egui::Ui, row: &mut bae_aex::startup::Failure) {
    let name = row.path.file_name().unwrap_or_default().to_string_lossy();
    let detail = reason(&row.why);
    let brief = if row.asked {
        tr("It showed its own message.")
    } else {
        detail
            .split_once(". ")
            .map_or(detail.as_str(), |(why, _)| why)
            .split('。')
            .next()
            .unwrap_or_default()
    };
    let hint = tr("Unchecked plug-ins stay off until their files change or you enable them here.");
    bae_ui::widgets::checkbox_named(ui, &mut row.enabled, "", &name, 0.0).on_hover_text(hint);
    let label = egui::Label::new(name.as_ref())
        .truncate()
        .sense(egui::Sense::click());
    if ui
        .allocate_ui(egui::vec2(185.0, 22.0), |ui| {
            ui.set_min_width(ui.available_width());
            ui.add(label)
        })
        .inner
        .on_hover_text(row.path.display().to_string())
        .clicked()
    {
        row.enabled = !row.enabled;
    }
    ui.add(egui::Label::new(brief).truncate())
        .on_hover_text(detail.as_str());
}

/// Why, in the user's language where BAE knows the cause; otherwise what the
/// plug-in or its host reported.
pub fn reason(detail: &str) -> String {
    if detail == bae_aex::startup::DISABLED {
        return tr(detail).to_owned();
    }
    let says =
        |text: &str, says: &str| tr(text).replace("{says}", says.trim_end_matches(['.', '。']));
    match NotLoaded::of(detail) {
        Some(NotLoaded::Blocked) => tr(BLOCKED).to_owned(),
        Some(NotLoaded::Crashed) => tr(CRASHED).to_owned(),
        Some(NotLoaded::GaveUp) => tr(GAVE_UP).to_owned(),
        Some(NotLoaded::Silent) => tr(SILENT).to_owned(),
        Some(NotLoaded::Lacks(suites)) => tr(LACKS).replace("{suites}", suites),
        Some(NotLoaded::Runner) => tr(RUNNER).to_owned(),
        Some(NotLoaded::Runtime(files)) => tr(RUNTIME).replace("{files}", files),
        Some(NotLoaded::Files(files)) => tr(FILES).replace("{files}", files),
        Some(NotLoaded::Outdated) => tr(OUTDATED).to_owned(),
        Some(NotLoaded::OtherComputer) => tr(OTHER_COMPUTER).to_owned(),
        Some(NotLoaded::Forbidden) => tr(FORBIDDEN).to_owned(),
        Some(NotLoaded::NoAccess) => tr(NO_ACCESS).to_owned(),
        Some(NotLoaded::LeadsNowhere) => tr(LEADS_NOWHERE).to_owned(),
        Some(NotLoaded::Closed) => tr(CLOSED).to_owned(),
        Some(NotLoaded::NoEffect) => tr(NO_EFFECT).to_owned(),
        Some(NotLoaded::Refused(what)) if what.bytes().all(|b| b.is_ascii_digit() || b == b'-') => {
            says(REFUSED_WITH, what)
        }
        Some(NotLoaded::Refused(what)) => says(REFUSED, what),
        None => detail.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failed(plugin: &str, detail: &str) -> Notice {
        Notice {
            kind: NoticeKind::LoadFailed,
            plugin: plugin.into(),
            detail: detail.into(),
        }
    }

    /// Several failures are one line with their number, and one box that
    /// names each once with its reason; other notices are left alone.
    #[test]
    fn load_failures_are_one_line_and_one_box() {
        let mut failures = PluginFailures::default();
        let crash = Notice {
            kind: NoticeKind::Crashed,
            ..failed("Glow.plugin", "exit code 5")
        };
        let mut notices = vec![crash.clone()];
        assert!(!failures.collect(&mut notices));
        assert_eq!(notices, [crash]);
        assert_eq!(failures.take_alert(), None);

        assert!(failures.collect(&mut vec![failed("Fuse.plugin", "no entry point")]));
        assert_eq!(failures.notice().0, "1 plug-in could not be loaded");
        // More a moment later, one of them again.
        let mut later = vec![
            failed("Fuse.plugin", "bad signature"),
            failed("Warp.plugin", "missing library"),
        ];
        assert!(failures.collect(&mut later));
        assert!(later.is_empty());
        let (text, action) = failures.notice();
        assert_eq!(text, "2 plug-ins could not be loaded");
        assert_eq!(action.invocation.id.as_str(), SHOW);

        let shown = failures.take_alert().unwrap().message;
        assert!(shown.contains("\n\nFuse.plugin\nbad signature"), "{shown}");
        assert!(
            shown.contains("\n\nWarp.plugin\nmissing library"),
            "{shown}"
        );
        assert_eq!(shown.matches("Fuse.plugin").count(), 1, "{shown}");
        // Seen: the next failure is counted from one again.
        assert!(failures.collect(&mut vec![failed("Late.plugin", "late")]));
        assert_eq!(failures.notice().0, "1 plug-in could not be loaded");
    }

    /// A plug-in that asked for what BAE does not have: the box names it.
    #[test]
    fn the_box_names_what_a_plugin_lacks() {
        let detail = format!(
            "C:/P/Cineware.aex: GLOBAL_SETUP failed (13); {}SP Suites Suite v2",
            bae_aex::catalog::NOT_PROVIDED
        );
        let mut failures = PluginFailures::default();
        failures.collect(&mut vec![failed("Cineware.aex", &detail)]);
        let shown = failures.take_alert().unwrap().message;
        assert!(
            shown.contains("does not have yet: SP Suites Suite v2."),
            "{shown}"
        );
        assert!(!shown.contains("GLOBAL_SETUP"), "{shown}");
    }

    /// What to do is said with the cause.
    #[test]
    fn a_cause_comes_with_what_to_do() {
        let runtime = |files: &str| {
            let needs = bae_aex::catalog::NOT_HERE;
            format!("C:/P/X.aex: it cannot be loaded; {needs}{files}")
        };
        let setup = |said: &str| format!("C:/P/X.aex: GLOBAL_SETUP failed {said}");
        for (detail, says) in [
            (
                runtime("MSVCP140.dll"),
                "libraries it needs: MSVCP140.dll. Install",
            ),
            (
                runtime("beside.dll"),
                "Missing files: beside.dll. If you copied",
            ),
            (setup("(513): No licence."), "It says: No licence. See if"),
            (setup("(513)"), "(error 513)"),
            (setup("(512)"), "window was closed"),
        ] {
            let reason = reason(&detail);
            assert!(reason.contains(says), "{detail}: {reason}");
            assert!(reason.contains("Search Again"), "{reason}");
        }
    }

    /// The box stays on the screen with a folder full of broken plug-ins.
    #[test]
    fn the_box_names_a_few_and_counts_the_rest() {
        let mut failures = PluginFailures::default();
        let mut notices = (0..20)
            .map(|i| failed(&format!("P{i}.plugin"), "broken"))
            .collect();
        failures.collect(&mut notices);
        let shown = failures.take_alert().unwrap().message;
        assert_eq!(shown.matches(".plugin").count(), LISTED);
        assert!(shown.contains("And 12 more."), "{shown}");
    }
}
