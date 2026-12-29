//! [`Stage::without_history`]: the project as it is seen, for somebody else.

use std::collections::BTreeSet;

use bae_model::{
    AttrSpec, AuthorId, CommandRegistry, Edit, Op, PrimPath, Stage, Sublayer, SublayerId, Value,
};
use serde_json::{Value as Json, json};

fn p(s: &str) -> PrimPath {
    PrimPath::new(s).unwrap()
}

fn who(s: &str) -> AuthorId {
    AuthorId::new(s).unwrap()
}

fn agents() -> SublayerId {
    SublayerId::new("agent/claude").unwrap()
}

struct Desk {
    reg: CommandRegistry,
    stage: Stage,
    me: AuthorId,
}

impl Desk {
    /// A person's project with an agent's sublayer above it.
    fn new() -> Self {
        let mut stage = Stage::new();
        stage.insert_sublayer(Sublayer::new(agents()), 0).unwrap();
        stage.set_edit_target(&SublayerId::root()).unwrap();
        Desk {
            reg: CommandRegistry::with_builtins(),
            stage,
            me: who("user:mei"),
        }
    }

    fn run(&mut self, id: &str, params: Json) {
        let done = self.reg.execute(&mut self.stage, &self.me, id, params);
        done.unwrap_or_else(|e| panic!("{id}: {e}"));
    }

    fn create(&mut self, path: &str, t: &str) {
        self.run("prim.create", json!({"path": path, "prim_type": t}));
    }

    fn say(&mut self, path: &str, text: &str) {
        let value = json!({"type": "string", "value": text});
        self.run(
            "attr.set",
            json!({"path": path, "attr": "comment", "value": value}),
        );
    }

    /// From here on `me` writes into `layer`.
    fn be(&mut self, me: &str, layer: &SublayerId) {
        self.me = who(me);
        self.stage.set_edit_target(layer).unwrap();
    }

    fn write(&mut self, layer: &SublayerId, op: Op) {
        let edit = Edit {
            sublayer: layer.clone(),
            op,
        };
        self.stage.apply_edits(&self.me, "raw", vec![edit]).unwrap();
    }
}

fn copy(stage: &Stage) -> Stage {
    stage
        .without_history(&who("system:copy"), &mut |_| ())
        .unwrap()
}

/// Every edit and value in the documents of `stage`.
fn all_text(stage: &Stage) -> String {
    let texts = stage.sublayers().map(|layer| {
        let doc = layer.doc();
        let all = doc.export_json_updates(&Default::default(), &doc.oplog_vv());
        format!(
            "{} {}",
            layer.id(),
            serde_json::to_string(&all.unwrap()).unwrap()
        )
    });
    texts.collect()
}

#[test]
fn it_has_what_is_seen_and_nothing_else() {
    let mut d = Desk::new();
    for (path, t) in [("/comps", "Folder"), ("/comps/film", "Comp")] {
        d.create(path, t);
    }
    for name in ["a", "b", "c", "d"] {
        d.create(&format!("/comps/film/{name}"), "Layer");
    }
    d.say("/comps/film/a", "changed by me");
    d.say("/comps/film/a", "covered by the agent");
    d.say("/comps/film/b", "taken away by the agent");
    d.say("/comps/film/d", "from me");
    d.be("agent:claude", &agents());
    d.say("/comps/film/a", "seen of a");
    d.say("/comps/film/c", "about one that goes");
    d.say("/comps/film/b", "to be taken away");
    d.create("/comps/film/e", "Layer");
    d.say("/comps/film/e", "seen of e");
    d.write(
        &agents(),
        Op::SetAttr {
            path: p("/comps/film/b"),
            attr: "comment".into(),
            spec: Some(AttrSpec::nothing()),
        },
    );
    d.be("user:mei", &SublayerId::root());
    d.write(
        &SublayerId::root(),
        Op::DeletePrim {
            path: p("/comps/film/c"),
        },
    );
    let before = all_text(&d.stage);
    let gone = [
        "changed by me",
        "covered by the agent",
        "taken away by the agent",
        "about one that goes",
        "claude",
        "mei",
    ];
    for text in gone {
        assert!(before.contains(text), "the check finds {text}");
    }

    let clean = copy(&d.stage);
    assert_eq!(clean.flatten(), d.stage.flatten());
    assert_eq!(clean.layer_stack(), [SublayerId::root()]);
    let root = clean.sublayer(&SublayerId::root()).unwrap();
    assert_eq!(root.authors(), BTreeSet::from(["system:copy".to_owned()]));
    let after = all_text(&clean);
    for text in gone {
        assert!(!after.contains(text), "{text} is still there");
    }
    assert!(after.contains("seen of a") && after.contains("seen of e"));

    // With the agent's sublayer turned off it is what is seen then.
    d.stage.hide_sublayer(&agents(), true);
    let without = copy(&d.stage);
    assert_eq!(without.flatten(), d.stage.flatten());
    let said = |stage: &Stage, path: &str| {
        let prim = stage.prim(&p(path))?;
        prim.value("comment").cloned()
    };
    assert_eq!(
        said(&without, "/comps/film/a"),
        Some(Value::String("covered by the agent".into()))
    );
    assert!(!all_text(&without).contains("seen of"));
}

/// What comes through a reference is changed by the copy as by the project: values, one that is
/// to have nothing, layers in between, also while the other project is not there.
#[test]
fn a_reference_stays_one() {
    let lib = || {
        let mut d = Desk::new();
        for name in ["/robot", "/robot/arm", "/robot/leg"] {
            d.create(name, "Layer");
            d.say(name, "of the library");
        }
        d.stage
    };
    let mut d = Desk::new();
    for (path, t) in [
        ("/assets", "Folder"),
        ("/assets/char", "Comp"),
        ("/assets/char/arm", "Layer"),
        ("/assets/char/leg", "Layer"),
        ("/hero", "Layer"),
        ("/guest", "Layer"),
    ] {
        d.create(path, t);
    }
    d.say("/assets/char/arm", "of the arm");
    d.say("/assets/char/leg", "of the leg");
    let refer = |path: &str, to: Json| json!({"path": path, "references": [to]});
    d.run(
        "prim.set_references",
        refer("/hero", json!({"prim": "/assets/char"})),
    );
    d.stage.attach_project("lib.bae", lib());
    d.run(
        "prim.set_references",
        refer("/guest", json!({"project": "lib.bae", "prim": "/robot"})),
    );
    d.say("/hero/arm", "of the hero's arm");
    d.say("/guest/arm", "of the guest's arm");
    d.create("/hero/hat", "Layer");
    d.be("agent:claude", &agents());
    d.say("/hero/leg", "covered");
    d.write(
        &agents(),
        Op::SetAttr {
            path: p("/hero/leg"),
            attr: "comment".into(),
            spec: Some(AttrSpec::nothing()),
        },
    );
    d.write(
        &agents(),
        Op::SetMeta {
            key: "child_order /hero".into(),
            value: Some(r#"["hat","leg","arm"]"#.into()),
        },
    );
    let names = |stage: &Stage, path: &str| -> Vec<String> {
        let children = stage.children(&p(path));
        children.iter().map(|c| c.name().to_owned()).collect()
    };
    assert_eq!(names(&d.stage, "/hero"), ["hat", "leg", "arm"]);

    let mut clean = copy(&d.stage);
    assert_eq!(clean.flatten(), d.stage.flatten());
    assert_eq!(names(&clean, "/hero"), ["hat", "leg", "arm"]);
    // Still a reference: it shows what is changed there.
    let edit = json!({"path": "/assets/char", "attr": "comment",
        "value": {"type": "string", "value": "new"}});
    d.reg
        .execute(&mut clean, &who("user:mei"), "attr.set", edit)
        .unwrap();
    let hero = clean.prim(&p("/hero")).unwrap();
    assert_eq!(hero.value("comment"), Some(&Value::String("new".into())));

    // Without the library now; it is there again later.
    let layers = d.stage.sublayers().map(|layer| {
        let bytes = layer.export_snapshot().unwrap();
        Sublayer::from_snapshot(layer.id().clone(), &bytes).unwrap()
    });
    let mut alone = Stage::from_sublayers(layers.collect()).unwrap();
    let mut clean = copy(&alone);
    assert_eq!(clean.flatten(), alone.flatten());
    for stage in [&mut alone, &mut clean] {
        stage.attach_project("lib.bae", lib());
    }
    assert_eq!(clean.flatten(), alone.flatten());
    let arm = clean.prim(&p("/guest/arm")).unwrap();
    let said = Value::String("of the guest's arm".into());
    assert_eq!(arm.value("comment"), Some(&said));
}
