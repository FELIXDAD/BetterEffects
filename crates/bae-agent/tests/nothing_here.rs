//! An agent takes something away from what a person made: that is said in its own
//! sublayer, so the person who rejects the proposal has it back, and it is only
//! gone when they accept.

use bae_model::{AuthorId, CommandRegistry, PrimPath, Stage, SublayerId, Value};
use serde_json::{Value as Json, json};

struct Two {
    stage: Stage,
    reg: CommandRegistry,
}

impl Two {
    fn new() -> Self {
        let mut reg = CommandRegistry::with_builtins();
        bae_agent::register_commands(&mut reg);
        let mut stage = Stage::new();
        stage.create_sublayer(agents(), 0).unwrap();
        let mut two = Two { stage, reg };
        two.user("prim.create", json!({"path": "/a", "prim_type": "Layer"}));
        two.user("prim.create", json!({"path": "/b", "prim_type": "Layer"}));
        let parent = json!({"type": "prim_ref", "value": "/a"});
        two.user(
            "attr.set",
            json!({"path": "/b", "attr": "parent", "value": parent}),
        );
        two.user(
            "attr.set_expression",
            json!({"path": "/b", "attr": "x", "source": "1"}),
        );
        two
    }

    fn run(&mut self, who: &str, target: SublayerId, id: &str, params: Json) {
        self.stage.set_edit_target(&target).unwrap();
        let who = AuthorId::new(who).unwrap();
        self.reg
            .execute(&mut self.stage, &who, id, params)
            .unwrap_or_else(|e| panic!("{id}: {e}"));
    }

    fn user(&mut self, id: &str, params: Json) {
        self.run("user:a", SublayerId::root(), id, params);
    }

    fn agent(&mut self, id: &str, params: Json) {
        self.run("agent:claude", agents(), id, params);
    }

    /// Whether there is a parent, and an expression.
    fn has(&self) -> [bool; 2] {
        let b = self.stage.prim(&PrimPath::new("/b").unwrap()).unwrap();
        ["parent", "x"].map(|attr| b.attr(attr).is_some())
    }

    fn users(&self) -> [bool; 2] {
        let root = self.stage.sublayer(&SublayerId::root()).unwrap();
        let b = PrimPath::new("/b").unwrap();
        ["parent", "x"].map(|attr| root.attr(&b, attr).is_some())
    }

    fn agent_clears(&mut self) {
        let none = json!({"path": "/b", "attr": "x", "source": null});
        self.agent("attr.set_expression", none);
        self.agent("attr.clear", json!({"path": "/b", "attr": "parent"}));
        assert_eq!(self.has(), [false, false]);
        assert_eq!(self.users(), [true, true], "the person's own is as it was");
        let names = self.stage.prim(&PrimPath::new("/b").unwrap()).unwrap();
        assert!(!names.attr_names().contains(&"parent"));
        let flat = serde_json::to_string(&self.stage.flatten()).unwrap();
        assert!(!flat.contains("parent"), "{flat}");
    }
}

fn agents() -> SublayerId {
    SublayerId::new("agent/claude").unwrap()
}

#[test]
fn what_an_agent_took_away_comes_back_when_it_is_rejected() {
    let mut two = Two::new();
    two.agent_clears();
    two.user("proposal.reject", json!({"sublayer": "agent/claude"}));
    assert_eq!(two.has(), [true, true]);
    two.stage.undo(&AuthorId::new("user:a").unwrap()).unwrap();
    assert_eq!(two.has(), [false, false]);
    // The agent takes its own back.
    let agent = AuthorId::new("agent:claude").unwrap();
    two.stage.undo(&agent).unwrap();
    assert_eq!(two.has(), [true, false]);
    two.stage.undo(&agent).unwrap();
    assert_eq!(two.has(), [true, true]);
}

#[test]
fn what_an_agent_took_away_is_gone_when_it_is_accepted() {
    let mut two = Two::new();
    two.agent_clears();
    two.user("proposal.accept", json!({"sublayer": "agent/claude"}));
    assert_eq!(two.has(), [false, false]);
    assert_eq!(two.users(), [false, false]);
    two.stage.undo(&AuthorId::new("user:a").unwrap()).unwrap();
    assert_eq!(two.has(), [false, false]);
    assert_eq!(two.users(), [true, true]);
}

/// What the person sets then is theirs, and shows.
#[test]
fn a_person_sets_what_an_agent_took_away() {
    let mut two = Two::new();
    two.agent_clears();
    let five = json!({"type": "float", "value": 5.0});
    two.user(
        "attr.set",
        json!({"path": "/b", "attr": "x", "value": five}),
    );
    let b = two.stage.prim(&PrimPath::new("/b").unwrap()).unwrap();
    assert_eq!(b.value("x"), Some(&Value::Float(5.0)));
    assert!(b.attr("x").unwrap().expression.is_none());
}

/// An agent that clears its own opinion shows what is below it again.
#[test]
fn an_agent_withdraws_its_own() {
    let mut two = Two::new();
    let five = json!({"type": "float", "value": 5.0});
    two.agent(
        "attr.set",
        json!({"path": "/b", "attr": "x", "value": five}),
    );
    two.agent("attr.clear", json!({"path": "/b", "attr": "x"}));
    assert_eq!(two.has(), [true, true]);
    let root = SublayerId::root();
    let b = PrimPath::new("/b").unwrap();
    let source = two.stage.prim(&b).unwrap().attr_source("x").cloned();
    assert_eq!(source, Some(root));
}

/// Clearing what nobody says anything about is nothing.
#[test]
fn an_agent_clears_what_is_not_there() {
    let mut two = Two::new();
    two.agent("attr.clear", json!({"path": "/b", "attr": "none"}));
    assert_eq!(two.has(), [true, true]);
    assert!(two.stage.sublayer(&agents()).unwrap().is_empty());
}
