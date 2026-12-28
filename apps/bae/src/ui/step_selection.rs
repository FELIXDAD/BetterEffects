//! What was selected comes back with the user's own Undo and Redo
//! (`bae_ui_motion::Session::step_undone`).

use bae_ui::Invocation;
use bae_ui::action::ids;
use bae_ui_motion::SharedSession;

use crate::document::Document;

/// Before a command of the user's runs: their last undo step.
pub struct Before(Option<u64>);

impl Before {
    pub fn of(doc: &Document) -> Self {
        Before(doc.last_step())
    }

    /// `inv` ran.
    pub fn after(self, doc: &Document, inv: &Invocation, session: Option<&SharedSession>) {
        let (now, stage) = (doc.last_step(), doc.stage());
        let Some(session) = session.filter(|_| now != self.0) else {
            return;
        };
        let mut session = session.lock();
        match (inv.id.as_str(), self.0, now) {
            (ids::UNDO, Some(undone), _) => session.step_undone(undone, stage),
            (ids::REDO, _, Some(redone)) => session.step_redone(redone, stage),
            (ids::UNDO, ..) | (ids::REDO, ..) => {}
            (_, _, Some(made)) => session.step_made(made),
            _ => {}
        }
    }
}
