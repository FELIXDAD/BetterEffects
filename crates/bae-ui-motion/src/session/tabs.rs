//! View-only state, scoped to this project and keyed by composition, never by tab index.
use super::*;
use serde::{Deserialize, Serialize};

/// Each saved tab, the current panel and the cached rows share the same
/// disclosure state until the user actually opens or closes a group.
#[derive(Debug, Default, Clone, Serialize, Deserialize, Eq, PartialEq)]
pub(crate) struct Disclosure<T>(pub Arc<T>);

impl<T> std::ops::Deref for Disclosure<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T: Clone> std::ops::DerefMut for Disclosure<T> {
    fn deref_mut(&mut self) -> &mut T {
        Arc::make_mut(&mut self.0)
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Tab {
    pub timeline: Option<(f32, Time, f32)>,
    pub viewer: Option<(Option<f32>, [f32; 2], bool)>,
    pub expanded: Disclosure<HashSet<String>>,
    pub closed: Disclosure<HashMap<String, Reveal>>,
    pub folded: Disclosure<HashMap<PrimPath, Reveal>>,
    pub graph: bool,
    pub(super) layers: Vec<PrimPath>,
    pub(super) props: Vec<(PrimPath, String)>,
    pub(super) keys: Vec<KeyRef>,
    pub(super) curves: Vec<(PrimPath, String)>,
}

impl Session {
    /// Move selections only on a tab change. The active selection stays in the
    /// session so editing and painting never need to copy it each frame.
    pub(super) fn change_tab(&mut self, next: Option<&PrimPath>) {
        if let Some(old) = &self.active_comp {
            let tab = self.tabs.entry(old.clone()).or_default();
            tab.graph = self.graph_editor;
            tab.layers = std::mem::take(&mut self.selected_layers);
            tab.props = std::mem::take(&mut self.selected_props);
            tab.keys = std::mem::take(&mut self.selected_keys);
            tab.curves = std::mem::take(&mut self.graph_set);
        }
        self.selected_groups.clear();
        self.selected_effects.clear();
        self.validated = None;
        self.read_tab(next);
    }

    fn read_tab(&mut self, next: Option<&PrimPath>) {
        let empty = &mut Tab::default();
        let tab = next.and_then(|key| self.tabs.get_mut(key)).unwrap_or(empty);
        self.graph_editor = tab.graph;
        self.selected_layers = std::mem::take(&mut tab.layers);
        self.selected_props = std::mem::take(&mut tab.props);
        self.selected_keys = std::mem::take(&mut tab.keys);
        self.graph_set = std::mem::take(&mut tab.curves);
    }

    /// Optional extension of the existing view record. Older projects have none.
    pub fn tab_state(&self) -> serde_json::Value {
        let mut tabs = self.tabs.clone();
        if let Some(path) = &self.active_comp {
            let tab = tabs.entry(path.clone()).or_default();
            tab.graph = self.graph_editor;
            tab.layers.clone_from(&self.selected_layers);
            tab.keys.clone_from(&self.selected_keys);
            tab.props.clone_from(&self.selected_props);
            tab.curves.clone_from(&self.graph_set);
        }
        serde_json::to_value((tabs, &self.reveal)).unwrap_or_default()
    }

    pub fn restore_tabs(&mut self, stage: &Stage, record: &serde_json::Value) {
        let Ok((mut tabs, mut reveal)) = serde_json::from_value::<(
            HashMap<PrimPath, Tab>,
            HashMap<PrimPath, Reveal>,
        )>(record.clone()) else {
            return;
        };
        // A saved selection must not address an object in a different composition.
        tabs.retain(|comp, tab| {
            if query::comp_info(stage, comp).is_none() {
                return false;
            }
            let belongs = |p: &PrimPath| {
                query::owning_comp(stage, p).as_ref() == Some(comp)
                    && query::locked_layer_of(stage, p).is_none()
            };
            tab.layers
                .retain(|p| belongs(p) && query::owning_layer(stage, p).as_ref() == Some(p));
            tab.props.retain(|(p, _)| belongs(p));
            tab.keys.retain(|k| belongs(&k.path));
            tab.curves.retain(|(p, _)| belongs(p));
            true
        });
        reveal.retain(|path, _| stage.has_prim(path));
        self.tabs = tabs;
        self.reveal = reveal;
        self.read_tab(self.active_comp.clone().as_ref());
        self.validated = None;
    }
}

#[test]
fn feedback019_switching_and_closing_tabs_restore_their_own_curves() {
    let a = PrimPath::new("/comps/A").unwrap();
    let b = PrimPath::new("/comps/B").unwrap();
    let layer = PrimPath::new("/comps/A/layer").unwrap();
    let mut s = Session::default();
    s.open_comp(&a);
    s.graph_editor = true;
    s.selected_layers.push(layer.clone());
    s.selected_props.push((layer.clone(), "opacity".into()));
    s.selected_keys
        .push(KeyRef::new(layer.clone(), "opacity", Time(6)));
    s.graph_set.clone_from(&s.selected_props);
    s.open_from(&a, &b);
    assert!(!s.graph_editor && s.selected_props.is_empty() && s.graph_set.is_empty());
    s.open_comp(&a);
    assert_eq!(s.selected_layers.as_slice(), std::slice::from_ref(&layer));
    assert_eq!(s.selected_props, [(layer, "opacity".into())]);
    assert_eq!(s.selected_keys[0].time, Time(6));
    assert_eq!(s.graph_set, s.selected_props);
    s.open_comp(&b);
    s.close_comp(&b);
    assert!(s.graph_editor && !s.selected_keys.is_empty());
}
