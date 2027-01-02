//! The controls plug-ins draw themselves, between Effect Controls, which shows
//! them, and the thread that asks the plug-ins ([`super::dialog::run`]).

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

pub use bae_aex_host::ui::{
    Align, DrawCmd, HANDLES, Info, Interface, Modifiers, Over, PathEl, Rgba, ScreenArea, UiAnswer,
    UiEvent, UiEventKind, Window,
};
use bae_model::PrimPath;
use parking_lot::Mutex;

use super::AexEffect;

impl AexEffect {
    /// The size the plug-in wants for the control it draws itself for parameter
    /// `id`, in points; `None`: that one is a usual one.
    pub fn own_control(&self, id: u32) -> Option<[f32; 2]> {
        self.control_size(id, None)
    }

    /// A size requested after setup applies only to this effect instance.
    pub fn control_size(&self, id: u32, changed: Option<[i16; 2]>) -> Option<[f32; 2]> {
        let param = self.params.iter().find(|p| p.disk_id.0 == id)?;
        let (width, height) = param
            .custom_ui_size
            .filter(|_| self.caps.custom_ui || self.plugin.match_name.starts_with("ofx/"))?;
        let size = changed.unwrap_or([width as i16, height as i16]);
        (size[1] > 0).then(|| size.map(f32::from))
    }

    /// The plug-in may draw handles over the picture ([`HANDLES`]).
    pub fn may_draw_handles(&self) -> bool {
        self.caps.custom_ui
    }
}

/// A control: its effect, its parameter's disk id (or [`HANDLES`]) and the
/// panel it is in.
type Control = (PrimPath, u32, u64);

use bae_aex_host::windows::Editor;

static EDITORS: Mutex<Vec<(Control, Editor)>> = Mutex::new(Vec::new());

/// Only the initiating control can reactivate its pending editor.
pub(super) struct Editing(Control);

impl Editing {
    pub(super) fn begin(effect: &PrimPath, param: u32, panel: u64, editor: Editor) -> Self {
        let control = (effect.clone(), param, panel);
        EDITORS.lock().push((control.clone(), editor));
        Self(control)
    }
}

impl Drop for Editing {
    fn drop(&mut self) {
        EDITORS.lock().retain(|(control, _)| *control != self.0);
    }
}

/// The editor that opened in response to a press on this control.
pub fn editor(effect: &PrimPath, param: u32, panel: u64) -> Option<Editor> {
    EDITORS.lock().iter().find_map(|((path, id, at), editor)| {
        (path == effect && *id == param && *at == panel && editor.is_open()).then(|| editor.clone())
    })
}

/// What a plug-in answered last. An error: it did not draw it.
pub type Answer = Result<Arc<UiAnswer>, String>;

/// The last answer about each control, and its number.
static ANSWERS: Mutex<Option<HashMap<Control, (u64, Answer)>>> = Mutex::new(None);

/// A plug-in answered an event on the control `param` of `effect` in `panel`.
pub fn answered(effect: PrimPath, param: u32, panel: u64, answer: Result<UiAnswer, String>) {
    static NUMBER: AtomicU64 = AtomicU64::new(1);
    let mut answers = ANSWERS.lock();
    let answers = answers.get_or_insert_default();
    // Of effects that are not shown any more.
    if answers.len() > 100 {
        answers.clear();
    }
    let number = NUMBER.fetch_add(1, Ordering::Relaxed);
    answers.insert((effect, param, panel), (number, answer.map(Arc::new)));
}

/// The last answer, unless its number is `seen`, which it then is.
pub fn new_answer(effect: &PrimPath, param: u32, panel: u64, seen: &mut u64) -> Option<Answer> {
    let answers = ANSWERS.lock();
    let (number, answer) = answers.as_ref()?.get(&(effect.clone(), param, panel))?;
    (std::mem::replace(seen, *number) != *number).then(|| answer.clone())
}

/// How often a plug-in wanted everything drawn again (`PF_OutFlag_REFRESH_UI`).
static REFRESHED: AtomicU64 = AtomicU64::new(0);

/// A plug-in wants what is drawn in the panels drawn again.
pub fn refresh() -> u64 {
    REFRESHED.fetch_add(1, Ordering::Relaxed).wrapping_add(1)
}

/// Changes with each [`refresh`].
pub fn refreshed() -> u64 {
    if bae_aex_host::windows::take_refresh() {
        return refresh();
    }
    REFRESHED.load(Ordering::Relaxed)
}

/// A single pixel for the plug-in handling an event. A busy sampler declines
/// another request. A late reply cannot reach the next request.
struct Sampling {
    number: u64,
    panel: u64,
    area: ScreenArea,
    sent: bool,
    answer: Sender<Option<Rgba>>,
}

static SAMPLE: Mutex<Option<Sampling>> = Mutex::new(None);

/// Only the thread servicing the runner waits, never the panel.
pub(super) fn sample(panel: u64, area: ScreenArea) -> Option<Rgba> {
    static NUMBER: AtomicU64 = AtomicU64::new(1);
    let number = NUMBER.fetch_add(1, Ordering::Relaxed);
    let (answer, pixel) = channel();
    {
        let mut slot = SAMPLE.lock();
        if slot.is_some() {
            return None;
        }
        *slot = Some(Sampling {
            number,
            panel,
            area,
            sent: false,
            answer,
        });
    }
    // A viewport readback needs two UI passes and may span a slow GPU
    // submission. Use the same absence limit as the interactive picker.
    let result = pixel.recv_timeout(AWAY).ok().flatten();
    SAMPLE.lock().take_if(|s| s.number == number);
    result
}

/// A request for this panel, its global point and whether to issue a fresh readback.
pub fn sampling(panel: u64) -> Option<(u64, ScreenArea, bool)> {
    let mut slot = SAMPLE.lock();
    let pending = slot.as_mut().filter(|s| s.panel == panel)?;
    Some((
        pending.number,
        pending.area,
        !std::mem::replace(&mut pending.sent, true),
    ))
}

/// The panel has a pixel or could not read one.
pub fn sampled(number: u64, value: Option<Rgba>) {
    if let Some(pending) = SAMPLE.lock().take_if(|s| s.number == number) {
        let _ = pending.answer.send(value);
    }
}

/// A colour a plug-in waits for.
struct Picking {
    title: String,
    from: Rgba,
    answer: Sender<Option<Rgba>>,
    /// When the panel last showed it.
    shown: Instant,
    number: u64,
}

static PICKING: Mutex<Option<Picking>> = Mutex::new(None);

/// How long the panel may be away before the plug-in's question is over: it is
/// closed, or shows nothing.
const AWAY: Duration = Duration::from_secs(3);

/// Waits until the user picked a colour for a plug-in; `None`: they did not.
pub(super) fn pick(title: &str, from: Rgba) -> Option<Rgba> {
    static NUMBER: AtomicU64 = AtomicU64::new(0);
    let (answer, picked) = channel();
    *PICKING.lock() = Some(Picking {
        title: title.to_owned(),
        from,
        answer,
        shown: Instant::now(),
        number: NUMBER.fetch_add(1, Ordering::Relaxed),
    });
    loop {
        match picked.recv_timeout(Duration::from_millis(200)) {
            Ok(color) => return color,
            Err(RecvTimeoutError::Disconnected) => return None,
            Err(RecvTimeoutError::Timeout) => {
                let mut picking = PICKING.lock();
                if picking.as_ref().is_some_and(|p| p.shown.elapsed() > AWAY) {
                    *picking = None;
                    return None;
                }
            }
        }
    }
}

/// The colour a plug-in waits for: which question it is, its title and the
/// colour to start from. For the panel, in every frame.
pub fn picking() -> Option<(u64, String, Rgba)> {
    let mut picking = PICKING.lock();
    let picking = picking.as_mut()?;
    picking.shown = Instant::now();
    Some((picking.number, picking.title.clone(), picking.from))
}

/// The user picked it, or cancelled.
pub fn picked(color: Option<Rgba>) {
    if let Some(picking) = PICKING.lock().take() {
        let _ = picking.answer.send(color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static READBACK: Mutex<()> = Mutex::new(());

    #[test]
    fn a_slow_viewport_can_still_return_the_requested_pixel() {
        let _guard = READBACK.lock();
        let area = ScreenArea {
            point: [23, 8],
            side: 1,
        };
        let request = std::thread::spawn(move || sample(7, area));
        let start = Instant::now();
        let number = loop {
            if let Some((number, requested, first)) = sampling(7) {
                assert!(first);
                assert_eq!(requested, area);
                break number;
            }
            assert!(start.elapsed() < AWAY);
            std::thread::yield_now();
        };
        // The reply arrives after a slow readback and the next UI pass.
        std::thread::sleep(Duration::from_millis(240));
        let orange = Some([1.0, 0.5, 0.0, 1.0]);
        sampled(number, orange);
        assert_eq!(request.join().unwrap(), orange);
        assert!(sampling(7).is_none());
    }

    #[test]
    fn only_the_asking_panel_can_supply_a_window_pixel() {
        let _guard = READBACK.lock();
        let (answer, reader) = channel();
        *SAMPLE.lock() = Some(Sampling {
            number: 44,
            panel: 8,
            area: ScreenArea {
                point: [-18, 19],
                side: 1,
            },
            sent: false,
            answer,
        });
        assert!(sampling(9).is_none());
        assert_eq!(
            sampling(8),
            Some((
                44,
                ScreenArea {
                    point: [-18, 19],
                    side: 1
                },
                true
            ))
        );
        assert_eq!(
            sampling(8),
            Some((
                44,
                ScreenArea {
                    point: [-18, 19],
                    side: 1
                },
                false
            ))
        );
        sampled(43, None);
        let green = Some([0., 1., 0., 1.]);
        sampled(44, green);
        assert_eq!(reader.try_recv().unwrap(), green);
        assert!(sampling(8).is_none());
    }

    #[test]
    fn a_panel_gets_its_last_answer_once() {
        let effect = PrimPath::new("/Comp/Layer/fx_answers").unwrap();
        let mut seen = 0;
        assert!(new_answer(&effect, 3, 1, &mut seen).is_none());
        let drag = |drag| {
            Ok(UiAnswer {
                drag,
                ..UiAnswer::default()
            })
        };
        answered(effect.clone(), 3, 1, drag(false));
        answered(effect.clone(), 3, 1, drag(true));
        // Another panel shows the same effect at another size.
        answered(effect.clone(), 3, 2, drag(false));
        assert!(new_answer(&effect, 3, 1, &mut seen).unwrap().unwrap().drag);
        assert!(new_answer(&effect, 3, 1, &mut seen).is_none());
        answered(effect.clone(), 3, 1, Err("gone".into()));
        assert!(new_answer(&effect, 3, 1, &mut seen).unwrap().is_err());
    }

    #[test]
    fn a_plug_in_gets_the_colour_the_user_picks() {
        let asked = std::thread::spawn(|| pick("Stop", [0.1, 0.2, 0.3, 1.0]));
        let (_, title, from) = loop {
            if let Some(asked) = picking() {
                break asked;
            }
            std::thread::yield_now();
        };
        assert_eq!((title.as_str(), from), ("Stop", [0.1, 0.2, 0.3, 1.0]));
        picked(Some([1.0; 4]));
        assert_eq!(asked.join().unwrap(), Some([1.0; 4]));
        assert!(picking().is_none());
    }
}
