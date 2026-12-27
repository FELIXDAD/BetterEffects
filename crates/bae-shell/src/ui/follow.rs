//! Window ▸ Collaborators ▸ Follow: the view stays where someone else's is, whatever they work
//! on: a composition, a sequence.

use bae_model::{PrimPath, Stage, Time};
use bae_ui::Workbench;
use bae_ui::presence::Collaborators;

/// Where following put the view last, and for whose playhead. The user's own move takes it
/// elsewhere. (Not the same always: a time between two frames becomes that of a frame.)
#[derive(Debug, Default)]
pub struct Following(Option<(View, (PrimPath, Time))>);

/// What is open in front, and its playhead.
type View = (PrimPath, Option<Time>);

impl Following {
    /// Keeps the view on the followed collaborator's playhead (every frame; `escape`: Esc was
    /// pressed with nothing else taking it). Following stops, as in Figma, when the user goes
    /// elsewhere on their own: moves the time or opens something else, or presses Esc.
    pub fn step(
        &mut self,
        workbench: &mut Workbench,
        stage: &Stage,
        collaborators: &Collaborators,
        escape: bool,
    ) {
        let Some(id) = collaborators.following() else {
            self.0 = None;
            return;
        };
        let here = |workbench: &Workbench| -> Option<View> {
            let shown = workbench.craft()?.selection();
            Some((shown.open?, shown.time))
        };
        let now = here(workbench);
        let moved = self
            .0
            .as_ref()
            .is_some_and(|(put, _)| Some(put) != now.as_ref());
        if escape || moved {
            self.0 = None;
            collaborators.follow(None);
            return;
        }
        let people = collaborators.get();
        let theirs = people.iter().find(|c| c.id == id);
        let Some(theirs) = theirs.and_then(|c| c.playhead.clone()) else {
            return;
        };
        if self.0.as_ref().is_some_and(|(_, seen)| *seen == theirs) {
            return;
        }
        let (open, time) = &theirs;
        let there = now.is_some_and(|(o, t)| o == *open && t == Some(*time));
        if there || workbench.show(stage, open, Some(*time)) {
            self.0 = here(workbench).map(|view| (view, theirs));
        }
    }
}
