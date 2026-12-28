//! Undo selects again what was selected before the step, Redo what was after it
//! (AE 26.2.1, `docs/reference/ae/interaction/undo-selection.md`), whatever else
//! is done, and never because of what others take back.

use bae_agent::{AgentIdentity, AgentSession, Permission, Selection, Step};
use bae_ui_motion::actions::ids as motion;
use serde_json::json;

use super::*;

fn act(h: &mut Ui, id: &str) {
    h.state_mut().dispatch(Invocation::new(id));
    settle(h);
}

fn select(h: &mut Ui, layers: &[&PrimPath]) {
    let layers = layers.iter().map(|l| (*l).clone()).collect();
    h.state().session().lock().selected_layers = layers;
    settle(h);
}

#[test]
fn undo_and_redo_bring_the_selection_back() {
    let mut h = gui();
    comp_with(&mut h, &["motion.layer.new.null"; 4]);
    let layers = h.state().layers();
    let two = [layers[2].clone(), layers[1].clone()];
    let menu = |h: &mut Ui, id: &str| {
        assert!(h.state_mut().menu(id), "{id} is greyed");
        settle(h);
    };
    let ways: [(&str, &dyn Fn(&mut Ui)); 5] = [
        ("a new layer", &|h| menu(h, "motion.layer.new.null")),
        ("deleted", &|h| act(h, motion::DELETE)),
        ("duplicated", &|h| act(h, motion::DUPLICATE)),
        ("split", &|h| act(h, motion::SPLIT)),
        ("trimmed", &|h| act(h, motion::IN_TO_COMP_START)),
    ];
    for (what, way) in ways {
        select(&mut h, &[&two[0], &two[1]]);
        h.state_mut().doc.clear_undo();
        way(&mut h);
        if h.state().doc.undo_state().0.is_none() {
            continue;
        }
        let after = h.state().selected_layers();
        act(&mut h, ids::UNDO);
        assert_eq!(h.state().selected_layers(), two, "{what}, undone");
        act(&mut h, ids::REDO);
        assert_eq!(h.state().selected_layers(), after, "{what}, done again");
        act(&mut h, ids::UNDO);
        assert_eq!(h.state().selected_layers(), two, "{what}, undone again");
    }
}

/// Something else selected after the step: Undo and Redo bring back what the
/// steps had all the same, one after the other (AE).
#[test]
fn what_was_selected_since_does_not_stay() {
    let mut h = gui();
    comp_with(&mut h, &["motion.layer.new.null"; 3]);
    let layers = h.state().layers();
    let position = |h: &mut Ui| key(h, Modifiers::ALT | Modifiers::SHIFT, Key::P);
    let selected = |h: &Ui| h.state().selected_layers();
    let (two, one) = (layers[..2].to_vec(), layers[2..].to_vec());
    select(&mut h, &[&layers[0], &layers[1]]);
    position(&mut h);
    select(&mut h, &[&layers[2]]);
    position(&mut h);
    select(&mut h, &[]);
    act(&mut h, ids::UNDO);
    assert_eq!(selected(&h), one);
    act(&mut h, ids::UNDO);
    assert_eq!(selected(&h), two);
    act(&mut h, ids::REDO);
    assert_eq!(selected(&h), two);
    act(&mut h, ids::REDO);
    assert_eq!(selected(&h), one);
}

/// The keyframes that were selected are selected again.
#[test]
fn deleted_keyframes_come_back_selected() {
    let mut h = gui();
    comp_with(&mut h, &["motion.layer.new.null"; 2]);
    let layer = h.state().layers()[0].clone();
    select(&mut h, &[&layer]);
    key(&mut h, Modifiers::ALT | Modifiers::SHIFT, Key::P);
    let spec = bae_motion::query::attr_spec(h.state().stage(), &layer, "transform:position");
    let time = *spec.unwrap().keyframes.keys().next().unwrap();
    let keys = vec![bae_motion::KeyRef::new(layer, "transform:position", time)];
    let selected = |h: &Ui| h.state().session().lock().selected_keys.clone();
    h.state().session().lock().selected_keys = keys.clone();
    settle(&mut h);
    act(&mut h, motion::DELETE);
    assert!(selected(&h).is_empty());
    act(&mut h, ids::UNDO);
    assert_eq!(selected(&h), keys);
}

/// An agent takes back its own step: the user's selection stays.
#[test]
fn what_others_take_back_leaves_the_selection() {
    let mut h = gui();
    comp_with(&mut h, &["motion.layer.new.null"; 2]);
    let layers = h.state().layers();
    select(&mut h, &[&layers[0]]);
    act(&mut h, motion::DUPLICATE);
    let mine = h.state().selected_layers();
    let mut agent = AgentSession::new(AgentIdentity::new("claude").unwrap(), Permission::AnyLayer);
    let text = json!({"type": "string", "value": "by an agent"});
    let comment = Step {
        command: "attr.set".into(),
        params: json!({"path": layers[1], "attr": "comment", "value": text}),
    };
    let doc = &mut h.state_mut().doc;
    let (done, _) = doc.with_agent_workspace(&Selection::default, |ws| {
        agent.execute(ws, None, &[comment]).map(|_| ())
    });
    done.unwrap();
    settle(&mut h);
    let doc = &mut h.state_mut().doc;
    let (done, _) = doc.with_agent_workspace(&Selection::default, |ws| {
        agent.undo(ws).map(|event| event.is_some())
    });
    assert!(done.unwrap(), "the agent took its step back");
    settle(&mut h);
    assert_eq!(h.state().selected_layers(), mine);
}
