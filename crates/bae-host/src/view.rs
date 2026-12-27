//! What scripts see of a window where there is none: which comp is open, what is selected in
//! it, where the playheads are, what was copied. It lasts as long as the program, as in the
//! window (`bae_ui_motion::SharedSession`, which answers scripts the same).

use std::collections::BTreeMap;
use std::sync::Mutex;

use bae_model::{PrimPath, Time};
use bae_motion::query::CompInfo;
use bae_script::{ScriptClipboard, ScriptSelection, ScriptView};

#[derive(Debug, Default)]
pub struct View(Mutex<State>);

#[derive(Debug, Default)]
struct State {
    /// (Its `time` is not kept up to date: [`State::times`].)
    selection: ScriptSelection,
    times: BTreeMap<PrimPath, Time>,
    clipboard: ScriptClipboard,
}

impl State {
    fn time(&self, comp: &PrimPath) -> Time {
        self.times.get(comp).copied().unwrap_or(Time::ZERO)
    }
}

impl ScriptView for View {
    fn selection(&self) -> ScriptSelection {
        let state = self.0.lock().unwrap();
        let time = state.selection.comp.as_ref().map(|comp| state.time(comp));
        ScriptSelection {
            time: time.unwrap_or(Time::ZERO),
            ..state.selection.clone()
        }
    }

    fn time(&self, comp: &PrimPath) -> Time {
        self.0.lock().unwrap().time(comp)
    }

    fn set_time(&self, comp: &CompInfo, time: Time) {
        let at = comp.playhead_time(time);
        self.0.lock().unwrap().times.insert(comp.path.clone(), at);
    }

    fn open_comp(&self, comp: &PrimPath) {
        let selection = &mut self.0.lock().unwrap().selection;
        if selection.comp.as_ref() != Some(comp) {
            selection.comp = Some(comp.clone());
            selection.layers.clear();
            selection.keys.clear();
            selection.props.clear();
        }
    }

    fn set_selection(&self, new: ScriptSelection) {
        let selection = &mut self.0.lock().unwrap().selection;
        selection.items = new.items;
        if selection.comp == new.comp {
            selection.layers = new.layers;
            selection.props = new.props;
            selection.groups = new.groups;
            selection.groups.retain(|group| group.layer().is_some());
            selection.keys = new.keys;
        }
    }

    fn clipboard(&self) -> ScriptClipboard {
        self.0.lock().unwrap().clipboard.clone()
    }

    fn set_clipboard(&self, clipboard: ScriptClipboard) {
        self.0.lock().unwrap().clipboard = match clipboard {
            ScriptClipboard::Content(items) if items.is_empty() => ScriptClipboard::Empty,
            ScriptClipboard::Layers(layers) if layers.is_empty() => ScriptClipboard::Empty,
            clipboard => clipboard,
        };
    }
}
