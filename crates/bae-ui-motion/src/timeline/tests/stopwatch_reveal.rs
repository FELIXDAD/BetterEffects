//! Stopwatches on the Properties panel open the keyframed property in the Timeline (AE).

use super::*;
use crate::session::Reveal;

// Offsets from the panel's left edge in `prop_row` (panels.rs): the stopwatch's
// 16x16 button starts at PROP_STOPWATCH and the label is drawn from PROP_NAME.
const PROP_STOPWATCH: f32 = 21.5;
const PROP_NAME: f32 = 59.0;
const SCALE: &str = "transform:scale";

fn click_stopwatch(h: &mut H, props: &mut crate::PropertiesPanel, label: &str) {
    h.painted_text = Some(Vec::new());
    h.frame(props, vec![], Modifiers::NONE);
    h.frame(props, vec![], Modifiers::NONE);
    let painted = h.painted_text.take().unwrap_or_default();
    let row_y = painted
        .iter()
        .find(|(t, _)| t.trim() == label)
        .map(|(_, r)| r.center().y)
        .unwrap_or_else(|| {
            panic!(
                "painted label {label}: {:?}",
                painted.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>()
            )
        });
    // Stopwatch icon sits at PROP_STOPWATCH (21.5 pt) from the panel's left edge.
    let label_left = painted
        .iter()
        .find(|(t, _)| t.trim() == label)
        .map(|(_, r)| r.left())
        .unwrap();
    let panel_left = label_left - PROP_NAME;
    let at = pos2(panel_left + PROP_STOPWATCH + 8.0, row_y);
    let r = h.click(props, at, Modifiers::NONE);
    h.apply(&r);
}

fn set_stopwatches(h: &mut H, props: Vec<(PrimPath, &str)>, on: bool) {
    let mut requests = PanelRequests::default();
    let id = PanelId::new("properties");
    {
        let mut cx = PanelContext::new(
            &id,
            "Properties",
            &h.stage,
            &h.author,
            &h.resources,
            &mut requests,
        );
        crate::common::set_stopwatches(&mut cx, props.iter().map(|(p, a)| (p, *a)), on, Time::ZERO);
    }
    h.apply(&requests);
}

fn timeline_rows(h: &mut H, tl: &mut TimelinePanel) -> Vec<(PrimPath, String)> {
    h.frame(tl, vec![], Modifiers::NONE);
    h.frame(tl, vec![], Modifiers::NONE);
    tl.prop_rows(&h.stage, &h.comp, &h.session().lock())
}

#[test]
fn properties_stopwatch_reveals_the_keyframed_property() {
    let mut h = H::new();
    let layer = h.layer.clone();
    h.session().lock().selected_layers = vec![layer.clone()];
    let mut props = crate::PropertiesPanel::default();

    // 1. Folded layer: Position's stopwatch opens the layer and Transform group in Timeline.
    click_stopwatch(&mut h, &mut props, "Position");
    assert!(
        query::attr_spec(&h.stage, &layer, POS)
            .unwrap()
            .is_animated()
    );
    let mut tl = TimelinePanel::default();
    h.frame(&mut tl, vec![], Modifiers::NONE);
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let shown = tl.prop_rows(&h.stage, &h.comp, &h.session().lock());
    assert!(
        shown.iter().any(|(p, a)| p == &layer && a == POS),
        "Position shown in timeline: {shown:?}"
    );
    assert!(
        !shown
            .iter()
            .any(|(_, a)| a == "transform:scale" || a == ROT),
        "unkeyframed sibling properties must stay hidden, got: {shown:?}"
    );
    assert!(
        tl.expanded.contains(layer.as_str()),
        "layer expanded in timeline: {:?}",
        tl.expanded
    );

    // 2. Layer showing Scale alone via a reveal key: Rotation's stopwatch adds Rotation.
    h.session().lock().reveal.insert(
        layer.clone(),
        Reveal::Attrs(vec!["transform:scale".to_owned()]),
    );
    h.frame(&mut tl, vec![], Modifiers::NONE);
    click_stopwatch(&mut h, &mut props, "Rotation");
    assert!(
        query::attr_spec(&h.stage, &layer, ROT)
            .unwrap()
            .is_animated()
    );
    h.frame(&mut tl, vec![], Modifiers::NONE);
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let shown = tl.prop_rows(&h.stage, &h.comp, &h.session().lock());
    assert!(
        shown.iter().any(|(_, a)| a == "transform:scale"),
        "{shown:?}"
    );
    assert!(shown.iter().any(|(_, a)| a == ROT), "{shown:?}");

    // 3. Turning a stopwatch off does not change the timeline's reveal list.
    let before = h.session().lock().reveal.clone();
    click_stopwatch(&mut h, &mut props, "Rotation");
    assert!(
        !query::attr_spec(&h.stage, &layer, ROT)
            .unwrap()
            .is_animated()
    );
    assert_eq!(h.session().lock().reveal, before);
}

#[test]
fn a_second_stopwatch_adds_only_that_property() {
    let mut h = H::new();
    let layer = h.layer.clone();
    h.session().lock().selected_layers = vec![layer.clone()];
    let mut props = crate::PropertiesPanel::default();
    click_stopwatch(&mut h, &mut props, "Position");
    click_stopwatch(&mut h, &mut props, "Rotation");
    let mut tl = TimelinePanel::default();
    h.frame(&mut tl, vec![], Modifiers::NONE);
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let shown = tl.prop_rows(&h.stage, &h.comp, &h.session().lock());
    assert!(shown.iter().any(|(_, a)| a == POS), "{shown:?}");
    assert!(shown.iter().any(|(_, a)| a == ROT), "{shown:?}");
    assert!(
        !shown.iter().any(|(_, a)| a == "transform:scale"),
        "scale not animated and not opened: {shown:?}"
    );
}

#[test]
fn position_stopwatch_then_separate_dimensions_shows_x_and_y() {
    let mut h = H::new();
    let layer = h.layer.clone();
    h.session().lock().selected_layers = vec![layer.clone()];
    let mut props = crate::PropertiesPanel::default();
    click_stopwatch(&mut h, &mut props, "Position");

    h.run(
        "transform.separate_dimensions",
        json!({"layers": [layer], "separated": true}),
    );
    let mut tl = TimelinePanel::default();
    let shown = timeline_rows(&mut h, &mut tl);
    for attr in ["transform:position_x", "transform:position_y"] {
        assert!(
            shown.iter().any(|(p, a)| p == &layer && a == attr),
            "{attr} shown after separating dimensions: {shown:?}"
        );
        assert!(
            query::attr_spec(&h.stage, &layer, attr)
                .unwrap()
                .is_animated(),
            "{attr} is animated"
        );
    }
    assert!(
        !shown.iter().any(|(_, a)| a == SCALE || a == ROT),
        "unrelated properties stay hidden: {shown:?}"
    );

    // With dimensions already separate, the Properties panel's "X Position"
    // stopwatch keys and lists X Position alone.
    let mut h = H::new();
    let layer = h.layer.clone();
    h.run(
        "transform.separate_dimensions",
        json!({"layers": [layer], "separated": true}),
    );
    h.session().lock().selected_layers = vec![layer.clone()];
    let mut props = crate::PropertiesPanel::default();
    click_stopwatch(&mut h, &mut props, "X Position");
    let mut tl = TimelinePanel::default();
    let shown = timeline_rows(&mut h, &mut tl);
    assert!(
        shown.iter().any(|(_, a)| a == "transform:position_x")
            && !shown.iter().any(|(_, a)| a == "transform:position_y"),
        "{shown:?}"
    );
}

#[test]
fn a_twirled_open_layer_keeps_its_other_properties() {
    let mut h = H::new();
    let layer = h.layer.clone();
    h.session().lock().selected_layers = vec![layer.clone()];
    let mut tl = TimelinePanel::default();
    // Twirl the layer open with the Timeline's Twirl action (as `>` does).
    h.action(
        &mut tl,
        Invocation::with_params(
            crate::actions::ids::TWIRL,
            json!({"explode": true, "preserve_solo": false}),
        ),
    );
    h.frame(&mut tl, vec![], Modifiers::NONE);
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let before = timeline_rows(&mut h, &mut tl);
    assert!(before.iter().any(|(_, a)| a == SCALE), "{before:?}");
    assert!(h.session().lock().twirled.contains(&layer));

    let mut props = crate::PropertiesPanel::default();
    click_stopwatch(&mut h, &mut props, "Position");
    let shown = timeline_rows(&mut h, &mut tl);
    assert!(h.session().lock().twirled.contains(&layer));
    assert!(
        !h.session().lock().reveal.contains_key(&layer),
        "a twirled-open layer gets no Reveal list"
    );
    for attr in [POS, SCALE, ROT] {
        assert!(
            shown.iter().any(|(p, a)| p == &layer && a == attr),
            "{attr} still shown on the twirled-open layer: {shown:?}"
        );
    }
}

#[test]
fn reveal_keyframe_keeps_what_is_listed_besides() {
    let mut h = H::new();
    let layer = h.layer.clone();
    let scale_item = (layer.clone(), SCALE.to_owned());
    for start in [
        Reveal::Keyframed,
        Reveal::Props(vec![(layer.clone(), ROT.to_owned())]),
    ] {
        {
            let session = h.session();
            let mut s = session.lock();
            s.reveal.clear();
            s.besides.clear();
            s.reveal.insert(layer.clone(), start.clone());
            s.besides
                .insert(layer.clone(), (start.clone(), vec![scale_item.clone()]));
        }
        let session = h.session();
        crate::reveal::reveal_keyframe(&h.stage, &mut session.lock(), &layer, POS);
        let mut tl = TimelinePanel::default();
        let shown = timeline_rows(&mut h, &mut tl);
        assert!(
            shown.iter().any(|(_, a)| a == POS) && shown.iter().any(|(_, a)| a == SCALE),
            "{shown:?}"
        );
        if matches!(start, Reveal::Props(_)) {
            assert!(shown.iter().any(|(_, a)| a == ROT), "{shown:?}");
        }
    }
}

#[test]
fn a_locked_layers_stopwatch_leaves_the_timeline_alone() {
    let mut h = H::new();
    let layer = h.layer.clone();
    h.run(
        "layer.set_attr",
        json!({"layers": [layer], "attr": "locked", "value": {"type": "bool", "value": true}}),
    );
    let session = h.session();
    let mut s = session.lock();
    let open_before = s.open_groups.clone();
    let close_before = s.close_groups.clone();
    crate::reveal::reveal_keyframe(&h.stage, &mut s, &layer, POS);
    assert!(!s.reveal.contains_key(&layer));
    assert_eq!(s.open_groups, open_before);
    assert_eq!(s.close_groups, close_before);
}

#[test]
fn stopwatches_on_several_layers_reveal_each_ones_own_property() {
    let mut h = H::new();
    let first = h.layer.clone();
    let second = h.layer("solid");
    set_stopwatches(
        &mut h,
        vec![(first.clone(), POS), (second.clone(), ROT)],
        true,
    );
    let mut tl = TimelinePanel::default();
    let shown = timeline_rows(&mut h, &mut tl);
    assert!(
        shown.iter().any(|(p, a)| p == &first && a == POS),
        "{shown:?}"
    );
    assert!(
        shown.iter().any(|(p, a)| p == &second && a == ROT),
        "{shown:?}"
    );
    assert!(
        !shown.iter().any(|(p, a)| p == &first && a == ROT),
        "{shown:?}"
    );
    assert!(
        !shown.iter().any(|(p, a)| p == &second && a == POS),
        "{shown:?}"
    );
    assert!(!shown.iter().any(|(_, a)| a == SCALE), "{shown:?}");
}

#[test]
fn a_stopwatch_clears_hidden_rows_and_closed_groups() {
    let mut h = H::new();
    let layer = h.layer.clone();
    h.session().lock().selected_layers = vec![layer.clone()];
    let transform_group = format!("{layer}#transform");
    {
        let session = h.session();
        let mut s = session.lock();
        s.hidden_rows.entry(layer.clone()).or_default().extend([
            crate::session::hidden_prop_key(&layer, POS),
            transform_group.clone(),
        ]);
        s.close_groups
            .extend([layer.to_string(), transform_group.clone()]);
    }
    let mut props = crate::PropertiesPanel::default();
    click_stopwatch(&mut h, &mut props, "Position");
    {
        let session = h.session();
        let s = session.lock();
        assert!(!s.hidden_rows.get(&layer).is_some_and(|h| !h.is_empty()));
        assert!(s.close_groups.is_empty());
    }
    let mut tl = TimelinePanel::default();
    let shown = timeline_rows(&mut h, &mut tl);
    assert!(shown.iter().any(|(_, a)| a == POS), "{shown:?}");
    assert!(tl.expanded.contains(layer.as_str()));
    assert!(tl.expanded.contains(&transform_group));
}

#[test]
fn an_effect_parameter_stopwatch_reveals_the_effect_row() {
    let mut h = H::new();
    super::reveal::with_effects(&mut h);
    let layer = h.layer.clone();
    h.session().lock().selected_layers = vec![layer.clone()];
    let effect = path(
        &h.run(
            "effect.apply",
            json!({"layers": [layer], "match_name": "ADBE Gaussian Blur 2"}),
        )["effects"][0],
    );
    let tree = crate::props::layer_tree(&h.stage, &layer);
    let mut found = None;
    fn find_effect_prop(
        nodes: &[crate::props::Node],
        effect: &PrimPath,
        stage: &Stage,
        out: &mut Option<(PrimPath, String)>,
    ) {
        for node in nodes {
            match node {
                crate::props::Node::Group { children, .. } => {
                    find_effect_prop(children, effect, stage, out)
                }
                crate::props::Node::Prop { path, attr, .. }
                    if path == effect && crate::common::has_stopwatch(stage, path, attr) =>
                {
                    *out = Some((path.clone(), attr.clone()));
                }
                crate::props::Node::Prop { .. } => {}
            }
        }
    }
    find_effect_prop(&tree, &effect, &h.stage, &mut found);
    let (prim, attr) = found.expect("an animatable effect parameter");
    set_stopwatches(&mut h, vec![(prim.clone(), attr.as_str())], true);
    let mut tl = TimelinePanel::default();
    let shown = timeline_rows(&mut h, &mut tl);
    assert!(shown.contains(&(prim, attr)), "{shown:?}");
}
