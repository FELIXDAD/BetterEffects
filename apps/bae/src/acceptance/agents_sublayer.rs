//! What an agent did is in a sublayer of its own, over the user's. It goes along
//! wherever the project goes: saved, saved as a copy or a package, in an
//! auto-save copy, and into an `.aep`, which has no sublayers. And the user's
//! undo and the agent's each take back a whole step, and only their own.

use bae_agent::{AgentIdentity, AgentSession, Permission, Selection, Step};
use bae_model::{Project, SublayerId, Time, UNDO_GROUP, Value};
use serde_json::{Value as Json, json};

use super::*;

const OPACITY: &str = "transform:opacity";
const ROTATION: &str = "transform:rotation";

fn float(v: f64) -> Json {
    json!({"type": "float", "value": v})
}

fn agent() -> AgentSession {
    AgentSession::new(AgentIdentity::new("claude").unwrap(), Permission::AnyLayer)
}

fn own() -> SublayerId {
    SublayerId::new("agent/claude").unwrap()
}

/// `agent` runs `commands` in the app, as one call.
fn runs(h: &mut Ui, agent: &mut AgentSession, commands: Vec<(&str, Json)>) {
    let step = |(command, params): (&str, Json)| Step {
        command: command.to_owned(),
        params,
    };
    let steps: Vec<Step> = commands.into_iter().map(step).collect();
    let doc = &mut h.state_mut().doc;
    let (done, _) = doc.with_agent_workspace(&Selection::default, |ws| {
        agent.execute(ws, None, &steps).map(|_| ())
    });
    done.unwrap();
}

/// A comp of three layers the user made, one with an expression, one with a
/// parent.
fn users_project() -> Ui {
    let mut h = gui();
    comp_with(
        &mut h,
        &[
            "motion.layer.new.solid",
            "motion.layer.new.null",
            "motion.layer.new.text",
        ],
    );
    let layers = h.state().layers();
    let params = json!({"path": layers[0], "attr": ROTATION, "source": "30"});
    h.state_mut()
        .invoke(Invocation::with_params("attr.set_expression", params));
    let params = json!({"layers": [layers[2]], "parent": layers[1]});
    h.state_mut()
        .invoke(Invocation::with_params("layer.set_parent", params));
    settle(&mut h);
    h
}

/// Of each layer: its name, whether it has a parent, its opacity, the keyframes
/// and the expression of its rotation.
type Seen = Vec<(String, bool, f64, Vec<(i64, f64)>, Option<String>)>;

fn seen(stage: &bae_model::Stage) -> Seen {
    let comp = bae_motion::query::comps(stage).remove(0);
    let layers = bae_motion::query::comp_layers(stage, &comp);
    let of = |layer: &PrimPath| {
        let prim = stage.prim(layer).unwrap();
        let name = prim.value("name").and_then(Value::as_str);
        let turns = prim.attr(ROTATION).cloned().unwrap_or_default();
        let keys = turns.keyframes.iter();
        let keys = keys.map(|(t, k)| {
            let ms = (t.as_seconds() * 1000.0).round() as i64;
            (ms, k.value.as_f64().unwrap())
        });
        let on = turns.expression.filter(|e| e.enabled);
        (
            name.unwrap_or_default().to_owned(),
            prim.value("parent").is_some(),
            // (AE's file has it always.)
            prim.value(OPACITY).and_then(Value::as_f64).unwrap_or(100.0),
            keys.collect(),
            on.map(|e| e.source),
        )
    };
    layers.iter().map(of).collect()
}

#[test]
fn an_agents_sublayer_goes_wherever_the_project_goes() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = users_project();
    let mut agent = agent();
    let comp = h.state().active_comp().unwrap();
    let [text, point, solid] = &h.state().layers()[..] else {
        panic!("three layers");
    };
    let (text, point, solid) = (text.clone(), point.clone(), solid.clone());
    let key = |seconds: f64, v: f64| {
        json!({"path": point, "attr": ROTATION, "time": Time::from_seconds(seconds),
               "keyframe": {"value": float(v)}})
    };
    runs(
        &mut h,
        &mut agent,
        vec![
            (
                "attr.set",
                json!({"path": solid, "attr": OPACITY, "value": float(37.0)}),
            ),
            ("key.set", key(0.0, 5.0)),
            ("key.set", key(1.0, 45.0)),
            // What the user had there is gone, by the agent's sublayer alone.
            (
                "layer.set_parent",
                json!({"layers": [solid], "parent": null}),
            ),
            (
                "attr.set_expression",
                json!({"path": text, "attr": ROTATION, "source": null}),
            ),
            (
                "layer.create",
                json!({"comp": comp, "kind": "solid", "name": "Of the agent",
                                    "size": [100, 100], "color": [1.0, 0.0, 0.0, 1.0]}),
            ),
        ],
    );
    settle(&mut h);
    let before = seen(h.state().stage());
    assert_eq!(before.len(), 4);
    assert!(before.iter().all(|(_, parent, ..)| !parent));
    assert!(before.iter().any(|(name, ..)| name == "Of the agent"));
    assert!(before.iter().any(|(_, _, opacity, ..)| *opacity == 37.0));
    let turned = vec![(0, 5.0), (1000, 45.0)];
    assert!(before.iter().any(|(_, _, _, keys, _)| *keys == turned));
    assert!(before.iter().all(|(.., expression)| expression.is_none()));
    let root = h.state().stage().sublayer(&SublayerId::root()).unwrap();
    let users = root.attr(&text, ROTATION).unwrap();
    assert!(users.expression.is_some(), "the user's own is as it was");
    assert!(root.attr(&solid, "parent").unwrap().value.is_some());

    let whole = |h: &Ui| bae_model::export_flattened_json(h.state().stage());
    let check = |file: &Path, h: &Ui, what: &str| {
        let project = Project::open(file).unwrap_or_else(|e| panic!("{what}: {e}"));
        let stage = &project.stage;
        assert_eq!(stage.layer_stack(), [own(), SublayerId::root()], "{what}");
        assert_eq!(bae_model::export_flattened_json(stage), whole(h), "{what}");
    };
    // An auto-save copy, of the project before it has a file and after.
    let mut auto = crate::autosave::AutoSave::new(Some(dir.path().join("copies")));
    let mut copy = |h: &Ui, what: &str| {
        let prefs = bae_prefs::Preferences::default();
        let due = auto.deadline(&prefs).expect("auto-save is on");
        let copy = auto.tick(due, &prefs, &h.state().doc, None);
        check(&copy.expect("one is due").unwrap(), h, what);
    };
    copy(&h, "auto-save of a new project");
    let file = dir.path().join("Project.bae");
    h.state_mut().doc.save_as(&file).unwrap();
    check(&file, &h, "saved");
    // (A folder to keep it in, to see what another version makes of it.)
    if let Some(folder) = std::env::var_os("BAE_KEEP_AGENTS") {
        std::fs::copy(&file, Path::new(&folder).join("agents.bae")).unwrap();
    }
    let file = dir.path().join("Copy.bae");
    h.state_mut().doc.save_a_copy(&file).unwrap();
    check(&file, &h, "a copy");
    let file = dir.path().join("Package.baez");
    h.state_mut().doc.save_as(&file).unwrap();
    check(&file, &h, "a package");
    let id = solid.clone();
    runs(
        &mut h,
        &mut agent,
        vec![(
            "attr.set",
            json!({"path": id, "attr": OPACITY, "value": float(38.0)}),
        )],
    );
    copy(&h, "auto-save of a saved project");

    // AE has no sublayers: all that is seen is in the file.
    let before = seen(h.state().stage());
    let aep = dir.path().join("Project.aep");
    h.state_mut().doc.save_as(&aep).unwrap();
    let mut again = gui();
    again.state_mut().dialogs.open.push_back(Some(aep));
    again.state_mut().invoke(Invocation::new(ids::OPEN_PROJECT));
    settle(&mut again);
    let errors = &again.state().dialogs.errors;
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(seen(again.state().stage()), before);
}

/// The agent's sublayer, turned on or off.
fn turn(h: &mut Ui, off: bool) {
    let params = json!({"sublayer": own(), "hide": off});
    h.state_mut()
        .invoke(Invocation::with_params(ids::HIDE_SUBLAYER, params));
    settle(h);
}

/// What goes out of the project is what is seen: an `.aep`, a rendered frame, a layer that is copied
/// and pasted have what the agent did, and have it not while its sublayer is turned off.
#[test]
fn what_is_seen_is_what_goes_out() {
    let dir = tempfile::tempdir().unwrap();
    let gpu = super::render_queue::gpu_gui();
    let renders = gpu.is_some();
    let mut h = gpu.unwrap_or_else(gui);
    comp_with(&mut h, &["motion.layer.new.solid"]);
    let layer = h.state().layers()[0].clone();
    let set = json!({"path": layer, "attr": OPACITY, "value": float(37.0)});
    runs(&mut h, &mut agent(), vec![("attr.set", set)]);
    settle(&mut h);

    let of_aep = |h: &mut Ui, name: &str| {
        let aep = dir.path().join(name);
        h.state_mut().doc.save_a_copy(&aep).unwrap();
        let mut again = gui();
        again.state_mut().dialogs.open.push_back(Some(aep));
        again.state_mut().invoke(Invocation::new(ids::OPEN_PROJECT));
        settle(&mut again);
        seen(again.state().stage())
    };
    let opacity = |seen: &Seen| seen[0].2;
    let mut frames = 0;
    let mut picture = |h: &mut Ui| {
        let file = dir.path().join(format!("p{frames}_####.png"));
        key(h, Modifiers::COMMAND | Modifiers::CTRL, Key::M);
        super::render_queue::configure(h, frames, bae_render::ExportFormat::Png, &file, 0, 1);
        super::render_queue::render(h);
        super::render_queue::wait_done(h, std::time::Duration::from_secs(60));
        let written = dir.path().join(format!("p{frames}_0000.png"));
        frames += 1;
        std::fs::read(written).unwrap()
    };
    let mut pictures = Vec::new();
    for (off, value) in [(false, 37.0), (true, 100.0)] {
        turn(&mut h, off);
        assert_eq!(opacity(&seen(h.state().stage())), value, "off: {off}");
        let aep = of_aep(&mut h, &format!("off-{off}.aep"));
        assert_eq!(aep, seen(h.state().stage()), "off: {off}, .aep");
        if renders {
            pictures.push(picture(&mut h));
        }
        h.state().session().lock().selected_layers = vec![layer.clone()];
        send(&mut h, Event::Copy);
        settle(&mut h);
        send(&mut h, Event::Paste(String::new()));
        settle(&mut h);
        let all = seen(h.state().stage());
        assert_eq!(all.len(), 2, "off: {off}, pasted");
        assert!(all.iter().all(|l| l.2 == value), "off: {off}: {all:?}");
        // The pasted one is the user's; it is taken back for the next round.
        let pasted = h.state().layers().into_iter().find(|l| *l != layer);
        let root = h.state().stage().sublayer(&SublayerId::root()).unwrap();
        let said = root.attr(&pasted.unwrap(), OPACITY).cloned();
        let said = said.and_then(|a| a.value?.as_f64()).unwrap_or(100.0);
        assert_eq!(said, value, "off: {off}, in the user's own");
        key(&mut h, Modifiers::COMMAND, Key::Z);
        assert_eq!(h.state().layers().len(), 1);
    }
    // While it is off it is saved all the same.
    let file = dir.path().join("Off.bae");
    h.state_mut().doc.save_a_copy(&file).unwrap();
    let saved = Project::open(&file).unwrap();
    assert_eq!(opacity(&seen(&saved.stage)), 37.0);
    if let [on, off] = &pictures[..] {
        assert!(on != off, "the pictures differ");
        // As if the user had done it all, or nobody.
        turn(&mut h, false);
        let all = json!({"sublayer": own()});
        for (id, as_is) in [("proposal.accept", on), ("proposal.reject", off)] {
            h.state_mut()
                .invoke(Invocation::with_params(id, all.clone()));
            settle(&mut h);
            assert!(picture(&mut h) == *as_is, "{id}");
            key(&mut h, Modifiers::COMMAND, Key::Z);
        }
    }
}

/// A project that has an agent's sublayer from before: the next agent of its name goes on with
/// that.
#[test]
fn an_agent_goes_on_with_its_sublayer_of_before() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = users_project();
    let layer = h.state().layers()[0].clone();
    let set = |attr: &str, v: f64| json!({"path": layer, "attr": attr, "value": float(v)});
    runs(&mut h, &mut agent(), vec![("attr.set", set(OPACITY, 37.0))]);
    let file = dir.path().join("Project.bae");
    h.state_mut().doc.save_as(&file).unwrap();
    drop(h);

    let mut h = gui();
    h.state_mut().dialogs.open.push_back(Some(file));
    h.state_mut().invoke(Invocation::new(ids::OPEN_PROJECT));
    settle(&mut h);
    let mut next = agent();
    let turned = set("transform:rotation_x", 5.0);
    runs(&mut h, &mut next, vec![("attr.set", turned)]);
    assert_eq!(next.identity().name(), "claude");
    let stage = h.state().stage();
    assert_eq!(stage.layer_stack(), [own(), SublayerId::root()]);
    let its = stage.sublayer(&own()).unwrap();
    for attr in [OPACITY, "transform:rotation_x"] {
        assert!(its.attr(&layer, attr).is_some(), "{attr}");
    }
}

/// The user and an agent each do things to three layers at once, by turns, the
/// agent's even in the middle of the user's: each undo takes back one whole step,
/// of whose it is.
#[test]
fn each_takes_back_whole_steps_of_their_own() {
    let mut h = users_project();
    let mut agent = agent();
    let layers = h.state().layers();
    let user = |h: &mut Ui, layer: &PrimPath, v: f64, group: u64| {
        let mut params = json!({"path": layer, "attr": OPACITY, "value": float(v)});
        params[UNDO_GROUP] = json!(group);
        h.state_mut()
            .invoke(Invocation::with_params("attr.set", params));
    };
    let turn = |h: &mut Ui, agent: &mut AgentSession, v: f64| {
        let set = |layer| json!({"path": layer, "attr": "transform:rotation_x", "value": float(v)});
        let all = layers.iter().map(|layer| ("attr.set", set(layer)));
        runs(h, agent, all.collect());
    };
    let is = |h: &Ui| {
        let stage = h.state().stage();
        // (Not set is as it is by default.)
        let value = |layer, attr| {
            let prim = stage.prim(layer).unwrap();
            let default = if attr == OPACITY { 100.0 } else { 0.0 };
            prim.value(attr).and_then(Value::as_f64).unwrap_or(default)
        };
        let all = |attr| -> Vec<f64> { layers.iter().map(|l| value(l, attr)).collect() };
        (all(OPACITY), all("transform:rotation_x"))
    };
    let all = |opacity: f64, turned: f64| (vec![opacity; 3], vec![turned; 3]);
    let undo = |h: &mut Ui| key(h, Modifiers::COMMAND, Key::Z);
    let agents = |h: &mut Ui, agent: &mut AgentSession, undo: bool| {
        let doc = &mut h.state_mut().doc;
        let (done, _) = doc.with_agent_workspace(&Selection::default, |ws| {
            if undo { agent.undo(ws) } else { agent.redo(ws) }.map(|e| e.is_some())
        });
        assert!(done.unwrap());
        settle(h);
    };
    let start = is(&h);
    // The user's, the agent's in the middle of it; then one more of each.
    user(&mut h, &layers[0], 50.0, 71);
    turn(&mut h, &mut agent, 10.0);
    user(&mut h, &layers[1], 50.0, 71);
    user(&mut h, &layers[2], 50.0, 71);
    turn(&mut h, &mut agent, 20.0);
    for layer in &layers {
        user(&mut h, layer, 60.0, 72);
    }
    settle(&mut h);
    assert_eq!(is(&h), all(60.0, 20.0));

    undo(&mut h);
    assert_eq!(is(&h), all(50.0, 20.0));
    agents(&mut h, &mut agent, true);
    assert_eq!(is(&h), all(50.0, 10.0));
    undo(&mut h);
    assert_eq!(is(&h), (start.0.clone(), vec![10.0; 3]));
    agents(&mut h, &mut agent, true);
    assert_eq!(is(&h), start);
    agents(&mut h, &mut agent, false);
    key(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    assert_eq!(is(&h), all(50.0, 10.0));
}

/// A call of which nothing comes (a script that only reads, a command that fails)
/// leaves the project as it was: nobody is asked whether to save it.
#[test]
fn what_an_agent_only_reads_is_no_change() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = users_project();
    let file = dir.path().join("Project.bae");
    h.state_mut().doc.save_as(&file).unwrap();
    assert!(!h.state().doc.is_dirty());
    let mut agent = agent();
    let layer = h.state().layers()[0].clone();
    let nothing = json!({"path": layer, "attr": "none"});
    runs(&mut h, &mut agent, vec![("attr.clear", nothing.clone())]);
    assert!(!h.state().doc.is_dirty(), "it only looked");
    let step = Step {
        command: "prim.delete".to_owned(),
        params: json!({"path": "/gone"}),
    };
    let doc = &mut h.state_mut().doc;
    let (failed, _) = doc.with_agent_workspace(&Selection::default, |ws| {
        agent.execute(ws, None, &[step]).map(|_| ())
    });
    assert!(failed.is_err());
    assert!(!h.state().doc.is_dirty(), "it failed");
    assert_eq!(h.state().stage().layer_stack(), [SublayerId::root()]);
    // What it does is in its own sublayer, whatever it only reads after that.
    let set = json!({"path": layer, "attr": OPACITY, "value": float(37.0)});
    runs(&mut h, &mut agent, vec![("attr.set", set)]);
    runs(&mut h, &mut agent, vec![("attr.clear", nothing)]);
    assert!(h.state().doc.is_dirty());
    assert_eq!(h.state().stage().layer_stack(), [own(), SublayerId::root()]);
}
