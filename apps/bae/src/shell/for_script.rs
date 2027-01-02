//! Scripts in the shell: what they choose from the menus is done before they go on
//! ([`crate::script_commands`]).

use super::*;
use crate::script_commands::{self, Host};

// The session can post Close Project or Quit through the desktop hook.
// Keep the origin with just those deferred commands, even when two pages
// evaluate scripts before the next frame.
thread_local! {
    static PAGE: std::cell::RefCell<Option<bae_ui::PanelId>> = const { std::cell::RefCell::new(None) };
}

const PAGE_KEY: &str = "_cep_panel";

pub(super) fn from_page(mut inv: Invocation) -> Invocation {
    if files::waits_for_edits(&inv.id)
        && let Some(panel) = PAGE.with_borrow(Clone::clone)
        && (inv.params.is_object() || inv.params.is_null())
    {
        inv.params[PAGE_KEY] = serde_json::json!(panel.as_str());
    }
    inv
}

pub(super) fn owner(inv: &Invocation) -> Option<bae_ui::PanelId> {
    inv.params.get(PAGE_KEY)?.as_str().map(bae_ui::PanelId::new)
}

struct ForScript<'a> {
    shell: &'a mut Shell,
    event_loop: &'a ActiveEventLoop,
    /// AE plug-ins hear of what it does to their parameters ([`Shell::run_watched`]).
    watched: bool,
}

impl Host for ForScript<'_> {
    fn app(&self) -> &bae_app::App {
        &self.shell.app
    }

    fn document(&self) -> &Document {
        &self.shell.document
    }

    fn workspace(&mut self) -> &mut Workspace {
        &mut self.shell.workspace
    }

    fn run(&mut self, inv: &mut Invocation) -> (Outcome, serde_json::Value) {
        #[cfg(any(target_os = "macos", windows))]
        let before = self.shell.cep.before_script(&self.shell.document);
        let result = match self.watched {
            true => self.shell.run_watched(inv),
            false => self.shell.document.run_with_output(inv),
        };
        #[cfg(any(target_os = "macos", windows))]
        if let Some(before) = before {
            self.shell
                .cep
                .after_script(&mut self.shell.document, before);
        }
        result
    }

    fn dispatch(&mut self, inv: Invocation) {
        self.shell.dispatch(self.event_loop, inv);
    }

    fn later(&mut self, inv: Invocation) {
        self.shell.pending.push(from_page(inv));
    }
}

impl Shell {
    /// [`Self::run_watched`]; a script with the menu commands it chooses.
    pub(super) fn run_to_its_end(
        &mut self,
        event_loop: &ActiveEventLoop,
        inv: &mut Invocation,
    ) -> (Outcome, serde_json::Value) {
        if !script_commands::runs_script(inv) {
            return self.run_watched(inv);
        }
        let opening = inv
            .params
            .get("panel")
            .and_then(|id| id.as_str())
            .filter(|_| inv.params.get("file").is_some())
            .map(|id| (id, std::time::Instant::now()));
        let activity = inv.params["file"].as_str().map(|file| {
            use bae_platform::discovered::{PANEL, Product, SCRIPT, incident};
            let (kind, step) = if opening.is_some() {
                (PANEL, "ScriptUI initialization")
            } else {
                (SCRIPT, "Script")
            };
            let mut product = Product::file(kind, std::path::Path::new(file));
            if let Some(name) = inv.params["name"].as_str().filter(|s| !s.is_empty()) {
                product.name = name.to_owned();
            }
            (
                super::MAIN_STEP.enter(step, &product.name),
                incident::running(step, product),
            )
        });
        let mut host = ForScript {
            shell: self,
            event_loop,
            watched: true,
        };
        let answer = script_commands::run(&mut host, inv.clone(), false);
        if let Some((id, began)) = opening
            && let Some(startup) = self.app.resource::<PanelStartup>()
        {
            if matches!(answer.0, Outcome::Unchanged | Outcome::Changed)
                && answer.1["error"].is_null()
            {
                startup.script_started(id, began, activity.and_then(|(_,note)|note));
            } else {
                startup.finished(id, began.elapsed(), false);
            }
        }
        answer
    }

    /// Runs a script of an extension's page (`panel`) or an AE plug-in with the menu
    /// commands it chooses, and shows its alerts: whether the project is another, and the
    /// report.
    #[cfg(any(target_os = "macos", windows))]
    pub(super) fn run_session_script(
        &mut self,
        event_loop: &ActiveEventLoop,
        params: serde_json::Value,
        page: Option<(&bae_ui::PanelId, bool)>,
    ) -> (bool, Result<bae_script::ScriptReport, String>) {
        let _page = page.map(|(panel, _)| super::MAIN_STEP.enter("CEP script", panel.kind()));
        let mut host = ForScript {
            shell: self,
            event_loop,
            watched: false,
        };
        let inv = Invocation::with_params(bae_script::RUN_SCRIPT, params);
        let panel = page.map(|(panel, _)| panel);
        struct Restore(Option<bae_ui::PanelId>);
        impl Drop for Restore {
            fn drop(&mut self) {
                PAGE.set(self.0.take());
            }
        }
        let _restore = Restore(PAGE.replace(panel.cloned()));
        let (outcome, output) = script_commands::run(&mut host, inv, panel.is_some());
        let report = serde_json::from_value::<bae_script::ScriptReport>(output);
        for alert in report.iter().flat_map(|r| &r.alerts) {
            self.workspace.alert_from(
                PendingAlert::new(Alert::ok(AlertKind::Warning, alert.as_str())),
                panel.cloned(),
            );
        }
        // A caught exception can leave a diagnostic location too. Only an
        // uncaught error from a visible page asks for an acknowledgement.
        let mut failed = false;
        if let Some((owner, true)) = page {
            let message = match &report {
                Ok(r) => r.error.as_ref().map(|error| {
                    format!("{}\n{}", r.name, bae_ui_motion::scripts::error_text(error))
                }),
                Err(error) => Some(format!(
                    "{}\n{}",
                    owner.as_str(),
                    bae_ui_motion::scripts::error_text(&error.to_string())
                )),
            };
            if let Some(message) = message {
                self.workspace.alert_from(
                    PendingAlert::new(Alert::ok(AlertKind::Error, message)),
                    Some(owner.clone()),
                );
                failed = true;
            }
        }
        // A page can just call alert() while the window is idle. No document
        // change (or input to the host) will ask for the frame that shows it.
        if failed || report.as_ref().is_ok_and(|r| !r.alerts.is_empty()) {
            self.request_redraw();
        }
        let changed = matches!(outcome, Outcome::Changed);
        (changed, report.map_err(|e| e.to_string()))
    }
}
