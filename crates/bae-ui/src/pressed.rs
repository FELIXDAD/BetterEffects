//! When keys and buttons were pressed and let go, as the system says.
//!
//! What is done while a frame is made arrives with the next one. Whoever looks at the clock then
//! finds the two presses of UU as far apart as the list of the first took to appear, and the
//! two clicks of a double-click as far as the project needed for the first: in a large one
//! neither worked. The window says of every press when it was ([`came`]), and what counts
//! presses and clicks asks for that.

use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use egui::{Context, Event, Key, Pos2, RawInput, ViewportId};

/// What was pressed or let go. (Which button may change on the way: Ctrl+click.)
#[derive(Clone, Copy, PartialEq)]
enum Which {
    Key(Key),
    Button { pos: Pos2, pressed: bool },
}

fn which(event: &Event) -> Option<Which> {
    match *event {
        Event::Key {
            key,
            pressed: true,
            repeat: false,
            ..
        } => Some(Which::Key(key)),
        Event::PointerButton { pos, pressed, .. } => Some(Which::Button { pos, pressed }),
        _ => None,
    }
}

/// Presses nobody has asked for yet, of each window in the order they came.
#[derive(Clone, Default)]
struct Waiting(Vec<(ViewportId, Which, Instant)>);

/// So many wait at most: what is done to a window that is not drawn is never asked for.
const MOST: usize = 64;

fn id() -> egui::Id {
    egui::Id::new("bae.pressed")
}

/// The keys and buttons in `events`, which the next pass of `viewport` gets, were pressed or let
/// go `at` this time.
pub fn came(ctx: &Context, viewport: ViewportId, events: &[Event], at: Instant) {
    let mut new = events.iter().filter_map(which).peekable();
    if new.peek().is_none() {
        return;
    }
    ctx.data_mut(|d| {
        let waiting = &mut d.get_temp_mut_or_default::<Waiting>(id()).0;
        waiting.extend(new.map(|which| (viewport, which, at)));
        let gone = waiting.len().saturating_sub(MOST);
        waiting.drain(..gone);
    });
}

/// The keys that go down in `input`, and when each did; `None` where nobody said. A pass asks once.
pub(crate) fn keys(ctx: &Context, input: &RawInput) -> Vec<(Key, Option<Instant>)> {
    let key = |which: &Which| match which {
        Which::Key(key) => Some(*key),
        Which::Button { .. } => None,
    };
    let keys: Vec<Key> = input
        .events
        .iter()
        .filter_map(which)
        .filter_map(|w| key(&w))
        .collect();
    let times = ask(ctx, input.viewport_id, &keys, key);
    keys.into_iter().zip(times).collect()
}

/// When each button event in `input` was; `None` where nobody said. A pass asks once.
pub(crate) fn buttons(ctx: &Context, input: &RawInput) -> Vec<Option<Instant>> {
    let button = |which: &Which| match which {
        Which::Button { .. } => Some(*which),
        Which::Key(_) => None,
    };
    let all = input.events.iter().filter_map(which);
    let buttons: Vec<Which> = all.filter_map(|w| button(&w)).collect();
    ask(ctx, input.viewport_id, &buttons, button)
}

/// When each of `new` was, all that `kind` finds in the input of `viewport`. What waits is that of
/// this pass; what waited longer never reached one and is forgotten.
fn ask<T: PartialEq>(
    ctx: &Context,
    viewport: ViewportId,
    new: &[T],
    kind: impl Fn(&Which) -> Option<T>,
) -> Vec<Option<Instant>> {
    if new.is_empty() {
        return Vec::new();
    }
    let mut said = Vec::new();
    ctx.data_mut(|d| {
        let waiting = &mut d.get_temp_mut_or_default::<Waiting>(id()).0;
        waiting.retain(|(v, which, at)| match kind(which) {
            Some(what) if *v == viewport => {
                said.push((what, *at));
                false
            }
            _ => true,
        });
    });
    let mut times = Vec::with_capacity(new.len());
    for what in new.iter().rev() {
        let found = said.iter().rposition(|(w, _)| w == what);
        times.push(found.map(|at| said[at].1));
        said.truncate(found.unwrap_or(said.len()));
    }
    times.reverse();
    times
}

thread_local! {
    /// The commands the keys of this frame run, and when each was pressed.
    static RUN: RefCell<Vec<(String, Instant)>> = const { RefCell::new(Vec::new()) };
}

/// A frame of the main window begins: what the keys of the last one ran is done.
pub(crate) fn begin() {
    RUN.take();
}

/// The key that runs the command `action` in this frame was pressed `at` this time.
pub(crate) fn runs(action: &str, at: Instant) {
    RUN.with_borrow_mut(|run| run.push((action.to_owned(), at)));
}

/// Asked by the command `action` as it runs: when its key was pressed. Now where no key ran it.
pub fn run_at(action: &str) -> Instant {
    RUN.with_borrow_mut(|run| {
        let found = run.iter().position(|(id, _)| id == action)?;
        Some(run.remove(found).1)
    })
    .unwrap_or_else(Instant::now)
}

/// The system's double-click time in milliseconds.
static TWICE: AtomicU32 = AtomicU32::new(500);

/// Sets the system's double-click time, for clicks in `ctx` and for keys.
pub fn set_twice(ctx: &Context, seconds: f64) {
    ctx.options_mut(|o| o.input_options.max_double_click_delay = seconds);
    TWICE.store((seconds * 1000.0).round() as u32, Ordering::Relaxed);
}

/// Within this time a second press of a key counts as one with the first (UU, MM): the system's
/// double-click time, as in After Effects (26.2.1 on a Mac, where it is 0.5 s: 494 ms apart does,
/// 514 ms does not).
pub fn twice() -> Duration {
    Duration::from_millis(TWICE.load(Ordering::Relaxed).into())
}

#[cfg(test)]
mod tests {
    use egui::{Modifiers, PointerButton, pos2};

    use super::*;

    fn key(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    /// Each press has its own time, the same key pressed twice too, whichever is asked for first.
    #[test]
    fn a_press_has_the_time_it_was_made() {
        let ctx = Context::default();
        let (root, other) = (ViewportId::ROOT, ViewportId::from_hash_of("a panel"));
        let t = Instant::now().checked_sub(Duration::from_secs(5)).unwrap();
        let ms = |ms| t + Duration::from_millis(ms);
        let button = |button| Event::PointerButton {
            pos: pos2(3.0, 4.0),
            button,
            pressed: true,
            modifiers: Modifiers::NONE,
        };
        let input = |viewport_id, events: &[Event]| RawInput {
            viewport_id,
            events: events.to_vec(),
            ..RawInput::default()
        };
        // (The first never reaches a pass.)
        let click = button(PointerButton::Primary);
        for (viewport, event, at) in [
            (root, key(Key::U), 0),
            (root, key(Key::U), 100),
            (root, click.clone(), 150),
            (other, key(Key::U), 170),
            (root, key(Key::P), 200),
            (root, key(Key::U), 300),
        ] {
            came(&ctx, viewport, &[event], ms(at));
        }
        let pass = input(root, &[key(Key::U), click, key(Key::P), key(Key::U)]);
        let (u, p) = (Key::U, Key::P);
        assert_eq!(
            keys(&ctx, &pass),
            [(u, Some(ms(100))), (p, Some(ms(200))), (u, Some(ms(300)))]
        );
        // (Ctrl+click on a Mac has become the other button.)
        let pass = input(root, &[button(PointerButton::Secondary)]);
        assert_eq!(buttons(&ctx, &pass), [Some(ms(150))]);
        let pass = input(other, &[key(Key::U), key(Key::P)]);
        assert_eq!(keys(&ctx, &pass), [(u, Some(ms(170))), (p, None)]);
        assert_eq!(keys(&ctx, &pass), [(u, None), (p, None)]);
        assert_eq!(buttons(&ctx, &pass), []);
    }

    #[test]
    fn presses_nobody_asks_for_do_not_pile_up() {
        let ctx = Context::default();
        let t = Instant::now();
        for _ in 0..1000 {
            came(
                &ctx,
                ViewportId::ROOT,
                &[key(Key::U), Event::PointerGone],
                t,
            );
        }
        let waiting = ctx.data_mut(|d| d.get_temp::<Waiting>(id())).unwrap();
        assert_eq!(waiting.0.len(), MOST);
    }
}
