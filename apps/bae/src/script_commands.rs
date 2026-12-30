//! Scripts of a session (an extension's page, an AE plug-in, their tasks) that choose menu
//! commands: `app.executeCommand` does them at once, as After Effects does. The command sees
//! the selection, the time and the comp the script has just set, and the script reads the new
//! layers and the new selection in its next line. (Those with a window of their own wait for
//! the application in `bae_script::ScriptWindows`.)

use bae_app::App;
use bae_script::Waits;
use bae_ui::Invocation;
use serde_json::Value;

use crate::document::{Document, Outcome};
use crate::files;
use crate::ui::Workspace;

/// Actions that ask for actions: no more in a row.
const DEEP: usize = 8;

/// The app a script runs in: the shell, or the tests' without a window.
pub(crate) trait Host {
    fn app(&self) -> &App;
    fn document(&self) -> &Document;
    fn workspace(&mut self) -> &mut Workspace;
    /// Runs the command `script.run`: the outcome and the report.
    fn run(&mut self, inv: &mut Invocation) -> (Outcome, Value);
    fn dispatch(&mut self, inv: Invocation);
    /// Dispatches `inv` once the script is at its end.
    fn later(&mut self, inv: Invocation);
}

/// Whether `inv` runs a script in a session.
pub(crate) fn is_of_session(inv: &Invocation) -> bool {
    inv.id == bae_script::RUN_SCRIPT && inv.params["session"].is_string()
}

/// Runs the session's script `inv` to its end. `in_page`: an extension's page asked for it,
/// which is in front for After Effects (a click in it is not heard by the dock).
pub(crate) fn run(host: &mut impl Host, mut inv: Invocation, in_page: bool) -> (Outcome, Value) {
    inv.params["waits"] = true.into();
    let mut changed = false;
    loop {
        let (outcome, report) = host.run(&mut inv);
        changed |= matches!(outcome, Outcome::Changed);
        let waits = report.get("waits").cloned();
        let Some(waits) = waits.and_then(|w| serde_json::from_value::<Waits>(w).ok()) else {
            let outcome = match outcome {
                Outcome::Unchanged if changed => Outcome::Changed,
                outcome => outcome,
            };
            return (outcome, report);
        };
        choose(host, &waits, in_page);
        if let Some(params) = inv.params.as_object_mut() {
            params.remove("source");
            params.insert("goes_on".into(), true.into());
        }
    }
}

/// Does the menu command the script chose, with all it asks for.
fn choose(host: &mut impl Host, waits: &Waits, in_page: bool) {
    let menus = host
        .app()
        .resource::<bae_ui_motion::script_services::Menus>();
    let chosen = menus.and_then(|menus| {
        let (stage, resources) = (host.document().stage(), host.app().resources());
        menus.chosen(stage, resources, waits.menu, waits.step)
    });
    let Some(inv) = chosen else {
        return;
    };
    // Another project in the open one's place, and what reads all edits before it.
    if files::waits_for_edits(&inv.id) {
        return host.later(inv);
    }
    let front = in_page
        .then(|| host.workspace().step_back(&inv.id))
        .flatten();
    host.dispatch(inv);
    for _ in 0..DEEP {
        let asked = host.workspace().take_invocations();
        if asked.is_empty() {
            break;
        }
        for inv in asked {
            host.dispatch(inv);
        }
    }
    if let Some(front) = front {
        host.workspace().step_forward(front);
    }
    // What the command made is selected.
    if let Some(session) = host.app().resource::<bae_ui_motion::SharedSession>() {
        session.lock().sync(host.document().stage());
    }
}
