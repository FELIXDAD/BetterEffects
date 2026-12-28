//! What was selected around each undo step: Undo selects again what was selected
//! before the step, Redo what was after it (AE 26.2.1,
//! `docs/reference/ae/interaction/undo-selection.md`).
//!
//! It stays in this window: nothing of it is in the project, on disk or sent to
//! others, and only the user's own Undo and Redo bring it back, never what an
//! agent or somebody else takes back.

use std::collections::BTreeMap;
use std::sync::Arc;

use bae_model::{PrimPath, Stage};
use bae_motion::{keys::KeyRef, query};

use super::Session;

/// A selection in one comp.
#[derive(Clone, Debug, Default, PartialEq)]
struct Selected {
    comp: Option<PrimPath>,
    layers: Vec<PrimPath>,
    keys: Vec<KeyRef>,
    props: Vec<(PrimPath, String)>,
    groups: Vec<String>,
    effects: Vec<PrimPath>,
}

/// The selections before and after the user's steps, by the steps' numbers
/// ([`Stage::undo_steps`]: a step keeps its number when it is undone and redone).
/// Steps between which nothing else was selected share what was selected.
#[derive(Debug, Default)]
pub(crate) struct AroundSteps {
    /// As it was when nothing was under way: what an action changes of the
    /// selection before its commands run is not the user's selection.
    rest: Arc<Selected>,
    steps: BTreeMap<u64, (Arc<Selected>, Option<Arc<Selected>>)>,
}

/// As many as there can be undo steps (Preferences ▸ General ▸ Levels of Undo: 99 at most).
const MOST: usize = 100;

impl Session {
    fn selected(&self) -> Selected {
        Selected {
            comp: self.active_comp.clone(),
            layers: self.selected_layers.clone(),
            keys: self.selected_keys.clone(),
            props: self.selected_props.clone(),
            groups: self.selected_groups.clone(),
            effects: self.selected_effects.clone(),
        }
    }

    fn is_selected(&self, s: &Selected) -> bool {
        self.active_comp == s.comp
            && self.selected_layers == s.layers
            && self.selected_keys == s.keys
            && self.selected_props == s.props
            && self.selected_groups == s.groups
            && self.selected_effects == s.effects
    }

    /// Before a frame that begins with no command waiting: whatever is selected
    /// now, the user sees selected.
    pub fn at_rest(&mut self) {
        if !self.pending.is_empty() {
            return;
        }
        if !self.is_selected(&self.around_steps.rest) {
            self.around_steps.rest = Arc::new(self.selected());
        }
        let rest = &self.around_steps.rest;
        if let Some(mut last) = self.around_steps.steps.last_entry() {
            last.get_mut().1.get_or_insert_with(|| rest.clone());
        }
    }

    /// The user made the undo step `step`, or more of it.
    pub fn step_made(&mut self, step: u64) {
        let AroundSteps { rest, steps } = &mut self.around_steps;
        steps.entry(step).or_insert_with(|| (rest.clone(), None));
        while steps.len() > MOST {
            steps.pop_first();
        }
    }

    /// The user undid `step`.
    pub fn step_undone(&mut self, step: u64, stage: &Stage) {
        if let Some((before, _)) = self.around_steps.steps.get(&step).cloned() {
            self.select_again(&before, stage);
        }
    }

    /// The user redid `step`.
    pub fn step_redone(&mut self, step: u64, stage: &Stage) {
        if let Some((_, Some(after))) = self.around_steps.steps.get(&step).cloned() {
            self.select_again(&after, stage);
        }
    }

    /// Another project, or Edit ▸ Purge ▸ Undo: no step is left.
    pub fn forget_steps(&mut self) {
        self.around_steps = AroundSteps::default();
    }

    /// Selects `was` of what is still there, whatever is selected now (AE). The
    /// selection in another comp than the step's stays.
    fn select_again(&mut self, was: &Selected, stage: &Stage) {
        if was.comp != self.active_comp {
            return;
        }
        let free = |p: &PrimPath| stage.has_prim(p) && query::locked_layer_of(stage, p).is_none();
        let there = |k: &KeyRef| {
            let spec = query::attr_spec(stage, &k.path, &k.attr);
            free(&k.path) && spec.is_some_and(|s| s.keyframes.contains_key(&k.time))
        };
        // What the commands that are gone now were to select does not come.
        self.pending.clear();
        let Selected {
            layers,
            keys,
            props,
            groups,
            effects,
            ..
        } = was;
        self.selected_layers = layers.iter().filter(|l| free(l)).cloned().collect();
        self.selected_keys = keys.iter().filter(|k| there(k)).cloned().collect();
        self.selected_props = props.iter().filter(|(p, _)| free(p)).cloned().collect();
        self.selected_groups.clone_from(groups);
        self.selected_effects = effects.iter().filter(|e| free(e)).cloned().collect();
    }
}
