//! A rename rewrites the expressions that name the thing, whoever wrote them. That is no work of
//! whoever renames it: the expression stays whose it was. Each takes back their own, in any order,
//! people and agents, and what there is then names what is there.

use bae_agent::Workspace;
use bae_model::{AuthorId, EditNote, PrimPath, Project, SublayerId, UNDO_GROUP, UndoGroup};
use serde_json::{Value as Json, json};

const OPACITY: &str = "transform:opacity";
const ROTATION: &str = "transform:rotation";
const HALF: &str = "thisComp.layer(\"Old\").transform.opacity/2";
const THIRD: &str = "thisComp.layer(\"Old\").transform.opacity/3";

const ANN: &str = "user:ann";
const BEN: &str = "user:ben";
const CLAUDE: &str = "agent:claude";

fn agents() -> SublayerId {
    SublayerId::new("agent/claude").unwrap()
}

fn root() -> SublayerId {
    SublayerId::root()
}

fn new_name(source: &str) -> String {
    source.replace("\"Old\"", "\"New\"")
}

/// A comp, “Film”, with a layer “Old” and another, “Reader”.
struct Film {
    ws: Workspace,
    comp: PrimPath,
    old: PrimPath,
    reader: PrimPath,
}

impl Film {
    fn new() -> Self {
        let mut film = Film {
            ws: Workspace::new(Project::new()),
            comp: PrimPath::root(),
            old: PrimPath::root(),
            reader: PrimPath::root(),
        };
        let comp = json!({"width": 64, "height": 36, "fps": 30, "name": "Film"});
        film.comp = film.makes("user:before", "comp.create", comp);
        film.old = film.layer("user:before", "Old");
        film.reader = film.layer("user:before", "Reader");
        film.ws.project.stage.clear_undo();
        film
    }

    fn run(&mut self, who: &str, id: &str, params: Json) -> (Json, Vec<EditNote>) {
        let stage = &mut self.ws.project.stage;
        let author = AuthorId::new(who).unwrap();
        let into = if author.is_agent() { agents() } else { root() };
        if stage.sublayer(&into).is_none() {
            stage.create_sublayer(into.clone(), 0).unwrap();
        }
        stage.set_edit_target(&into).unwrap();
        let done = self.ws.registry.execute(stage, &author, id, params);
        stage.set_edit_target(&root()).unwrap();
        let done = done.unwrap_or_else(|e| panic!("{who} {id}: {e}"));
        (done.output, done.event.notes)
    }

    fn makes(&mut self, who: &str, id: &str, params: Json) -> PrimPath {
        let (made, _) = self.run(who, id, params);
        serde_json::from_value(made["path"].clone()).unwrap()
    }

    fn layer(&mut self, who: &str, name: &str) -> PrimPath {
        let layer = json!({"comp": self.comp, "kind": "null", "name": name});
        self.makes(who, "layer.create", layer)
    }

    fn says(&mut self, who: &str, attr: &str, source: &str) {
        let says = json!({"path": self.reader, "attr": attr, "source": source});
        self.run(who, "attr.set_expression", says);
    }

    fn renames(&mut self, who: &str, name: &str) {
        self.run(
            who,
            "layer.set_name",
            json!({"layer": self.old, "name": name}),
        );
    }

    fn undo(&mut self, who: &str) -> Vec<EditNote> {
        let stage = &mut self.ws.project.stage;
        let done = stage.undo(&AuthorId::new(who).unwrap());
        done.unwrap_or_else(|| panic!("{who} has a step")).notes
    }

    fn redo(&mut self, who: &str) -> Vec<EditNote> {
        let stage = &mut self.ws.project.stage;
        let done = stage.redo(&AuthorId::new(who).unwrap());
        done.unwrap_or_else(|| panic!("{who} has a step")).notes
    }

    /// The expression people see, which has no error.
    fn sees(&self, attr: &str) -> Option<String> {
        let stage = &self.ws.project.stage;
        let view = stage.prim(&self.reader).expect("it is there");
        let source = view.attr(attr)?.expression.as_ref()?.source.clone();
        let fails = bae_anim::expression_fails(stage, &self.reader, attr);
        assert!(!fails, "{source} has an error");
        Some(source)
    }

    /// What one sublayer says.
    fn said_in(&self, id: &SublayerId, attr: &str) -> Option<String> {
        let spec = self.ws.project.stage.sublayer(id)?.attr(&self.reader, attr);
        Some(spec?.expression.as_ref()?.source.clone())
    }

    fn name(&self, layer: &PrimPath) -> String {
        bae_motion::query::display_name_of(&self.ws.project.stage, layer)
    }
}

/// One person wrote an expression, another one, or an agent, then gave what it names another name.
/// Each takes back their own.
#[test]
fn an_expression_stays_whose_it_was_when_something_in_it_is_renamed() {
    for renames in [ANN, CLAUDE] {
        let mut film = Film::new();
        film.says(BEN, OPACITY, HALF);
        film.renames(renames, "New");
        assert_eq!(film.sees(OPACITY), Some(new_name(HALF)), "{renames}");

        let left = film.undo(BEN);
        assert_eq!(film.sees(OPACITY), None, "{renames}: Ben's is gone");
        assert!(left.is_empty(), "{renames}: {left:?}");
        film.redo(BEN);
        assert_eq!(film.sees(OPACITY), Some(new_name(HALF)), "{renames}");

        film.undo(renames);
        assert_eq!(film.name(&film.old), "Old", "{renames}");
        assert_eq!(film.sees(OPACITY).as_deref(), Some(HALF), "{renames}");
        film.redo(renames);
        assert_eq!(film.sees(OPACITY), Some(new_name(HALF)), "{renames}");

        // The rename taken back first, then the expression, and both done again.
        film.undo(renames);
        film.undo(BEN);
        assert_eq!(film.sees(OPACITY), None, "{renames}");
        film.redo(renames);
        film.redo(BEN);
        assert_eq!(film.sees(OPACITY), Some(new_name(HALF)), "{renames}");
    }
}

/// What somebody wrote into the expression after the rename stays when that is taken back, with the
/// name of before.
#[test]
fn what_was_written_since_a_rename_stays_when_that_is_undone() {
    let mut film = Film::new();
    film.says(ANN, OPACITY, HALF);
    film.renames(ANN, "New");
    film.says(BEN, OPACITY, &new_name(THIRD));
    film.undo(ANN);
    assert_eq!(film.sees(OPACITY).as_deref(), Some(THIRD));
    film.undo(BEN);
    assert_eq!(film.sees(OPACITY).as_deref(), Some(HALF));
    film.redo(ANN);
    assert_eq!(film.sees(OPACITY), Some(new_name(HALF)));
    film.redo(BEN);
    assert_eq!(film.sees(OPACITY), Some(new_name(THIRD)));
}

/// A person renames what an agent's expression names: it is still said in the agent's sublayer, by
/// the agent, who can take it back.
#[test]
fn an_agents_expression_follows_a_name_where_it_is() {
    let mut film = Film::new();
    film.says(CLAUDE, OPACITY, HALF);
    film.renames(ANN, "New");
    assert_eq!(film.said_in(&agents(), OPACITY), Some(new_name(HALF)));
    assert_eq!(film.said_in(&root(), OPACITY), None, "not the person's");

    film.undo(ANN);
    assert_eq!(film.said_in(&agents(), OPACITY).as_deref(), Some(HALF));
    film.redo(ANN);
    let left = film.undo(CLAUDE);
    assert!(left.is_empty(), "{left:?}");
    assert_eq!(film.sees(OPACITY), None);
    film.redo(CLAUDE);
    assert_eq!(film.sees(OPACITY), Some(new_name(HALF)));
}

/// An agent changed the value under a person's expression, of which its sublayer has a copy. The
/// person renames what that names: both have the new name, and the agent's value can still be
/// accepted, since nobody has changed what it is over.
#[test]
fn a_copy_in_an_agents_sublayer_follows_a_name_too() {
    let mut film = Film::new();
    film.says(BEN, OPACITY, HALF);
    let value = json!({"type": "float", "value": 40.0});
    let set = json!({"path": film.reader, "attr": OPACITY, "value": value});
    film.run(CLAUDE, "attr.set", set);
    film.renames(ANN, "New");
    for id in [agents(), root()] {
        assert_eq!(film.said_in(&id, OPACITY), Some(new_name(HALF)), "{id}");
    }
    let (accepted, _) = film.run(ANN, "proposal.accept", json!({"sublayer": agents()}));
    assert!(accepted["kept"].is_null(), "nobody changed it since");
    assert_eq!(film.said_in(&root(), OPACITY), Some(new_name(HALF)));
    film.undo(ANN);

    film.undo(ANN);
    for id in [agents(), root()] {
        let said = film.said_in(&id, OPACITY);
        assert_eq!(said.as_deref(), Some(HALF), "{id}, the rename undone");
    }
    film.undo(CLAUDE);
    assert_eq!(film.said_in(&agents(), OPACITY), None);
    assert_eq!(film.sees(OPACITY).as_deref(), Some(HALF));
}

/// A layer an agent made goes by the name of its comp, and a person renames that: the layer is still
/// the agent's to take back, and there is nothing of the person's in it.
#[test]
fn a_layer_that_goes_by_a_name_is_still_whose_it_is() {
    for makes in [CLAUDE, BEN] {
        let mut film = Film::new();
        let other = json!({"width": 64, "height": 36, "fps": 30, "name": "Other"});
        let other = film.makes(ANN, "comp.create", other);
        let shows = json!({"comp": film.comp, "kind": "pre_comp", "source": other});
        let shows = film.makes(makes, "layer.create", shows);
        assert_eq!(film.name(&shows), "Other", "{makes}");
        let name = json!({"type": "string", "value": "Else"});
        let renamed = json!({"path": other, "attr": "name", "value": name});
        film.run(ANN, "attr.set", renamed);
        assert_eq!(film.name(&shows), "Else", "{makes}");
        film.undo(ANN);
        assert_eq!(film.name(&shows), "Other", "{makes}");
        film.redo(ANN);
        let left = film.undo(makes);
        assert!(left.is_empty(), "{makes}: {left:?}");
        assert!(!film.ws.project.stage.has_prim(&shows), "{makes}");
    }
}

/// A person wrote an expression with the name an agent gave a layer. The agent takes that name back,
/// or the person rejects all it did: the expression is there, with the name of before.
#[test]
fn an_agents_name_goes_and_what_names_it_stays() {
    for rejected in [false, true] {
        let mut film = Film::new();
        film.renames(CLAUDE, "New");
        film.says(ANN, OPACITY, &new_name(HALF));
        match rejected {
            true => _ = film.run(ANN, "proposal.reject", json!({"sublayer": agents()})),
            false => _ = film.undo(CLAUDE),
        }
        assert_eq!(film.name(&film.old), "Old", "rejected: {rejected}");
        let sees = film.sees(OPACITY);
        assert_eq!(sees.as_deref(), Some(HALF), "rejected: {rejected}");
        match rejected {
            true => _ = film.undo(ANN),
            false => _ = film.redo(CLAUDE),
        }
        assert_eq!(film.name(&film.old), "New", "rejected: {rejected}");
        let sees = film.sees(OPACITY);
        assert_eq!(sees, Some(new_name(HALF)), "rejected: {rejected}");
    }
}

/// A layer got another name long ago, and a new one has the old name since. An expression names the
/// new one, which is deleted then. Whoever wrote it takes a later edit of it back: it says what it
/// said, not the name of the layer of long ago, which it never meant.
#[test]
fn an_old_name_that_something_else_had_since_is_not_meant() {
    for (renames, writes) in [(ANN, CLAUDE), (CLAUDE, ANN), (ANN, BEN)] {
        let mut film = Film::new();
        film.renames(renames, "New");
        let second = film.layer(BEN, "Old");
        film.says(writes, OPACITY, HALF);
        assert_eq!(film.sees(OPACITY).as_deref(), Some(HALF), "{writes}");
        film.says(writes, OPACITY, "50");
        film.run(BEN, "layer.delete", json!({"layers": [second]}));
        film.undo(writes);
        let id = if writes == CLAUDE { agents() } else { root() };
        let said = film.said_in(&id, OPACITY);
        let what = format!("{renames} renamed it, {writes} wrote");
        assert_eq!(said.as_deref(), Some(HALF), "{what}");
    }
}

/// The layer with the expression was deleted when what it names got another name: it comes back with
/// that.
#[test]
fn a_deleted_layer_comes_back_with_the_names_of_now() {
    let mut film = Film::new();
    film.says(ANN, OPACITY, HALF);
    film.run(BEN, "layer.delete", json!({"layers": [film.reader]}));
    film.renames(ANN, "New");
    film.undo(BEN);
    assert_eq!(film.sees(OPACITY), Some(new_name(HALF)));
}

/// A name that is typed letter by letter is one step: it goes back at once, the expression too,
/// whether somebody else has steps here or not.
#[test]
fn a_name_that_is_typed_is_one_step() {
    for somebody in [false, true] {
        let mut film = Film::new();
        film.says(ANN, OPACITY, HALF);
        if somebody {
            film.says(BEN, ROTATION, THIRD);
        }
        let group = UndoGroup::new();
        for name in ["N", "Ne", "New"] {
            let typed = json!({"layer": film.old, "name": name, UNDO_GROUP: group});
            film.run(ANN, "layer.set_name", typed);
        }
        assert_eq!(film.sees(OPACITY), Some(new_name(HALF)));
        film.undo(ANN);
        assert_eq!(film.name(&film.old), "Old", "somebody: {somebody}");
        let sees = film.sees(OPACITY);
        assert_eq!(sees.as_deref(), Some(HALF), "somebody: {somebody}");
        let others = film.sees(ROTATION);
        assert_eq!(others.as_deref(), somebody.then_some(THIRD));
        film.redo(ANN);
        assert_eq!(film.sees(OPACITY), Some(new_name(HALF)));
        if somebody {
            film.undo(BEN);
            assert_eq!(film.sees(ROTATION), None);
        }
    }
}

/// Two computers: one renames a layer while the agent of the other writes an expression that names
/// it, in its own sublayer. Both see the expression, with the new name, and the agent can take it
/// back.
#[test]
fn a_rename_that_crosses_an_agents_expression() {
    let (mut a, mut b) = (Film::new(), Film::new());
    b.ws = Workspace::new(Project::new());
    b.ws.project
        .stage
        .create_sublayer(agents(), 0)
        .expect("a new one");
    a.ws.project
        .stage
        .create_sublayer(agents(), 0)
        .expect("a new one");
    (b.comp, b.old, b.reader) = (a.comp.clone(), a.old.clone(), a.reader.clone());
    exchange(&mut a, &mut b);
    for film in [&mut a, &mut b] {
        film.ws.project.stage.set_names_apart(true);
    }
    a.renames(ANN, "New");
    b.says(CLAUDE, OPACITY, HALF);
    exchange(&mut a, &mut b);
    for (film, who) in [(&a, "a"), (&b, "b")] {
        assert_eq!(film.sees(OPACITY), Some(new_name(HALF)), "{who}");
        assert!(!film.ws.project.stage.has_twins(), "{who}: nothing is left");
    }
    b.undo(CLAUDE);
    exchange(&mut a, &mut b);
    assert_eq!((a.sees(OPACITY), b.sees(OPACITY)), (None, None));
}

fn exchange(a: &mut Film, b: &mut Film) {
    fn take(to: &mut Film, from: &Film) {
        for id in [root(), agents()] {
            let to = &mut to.ws.project.stage;
            let has = to.sublayer(&id).unwrap().version();
            let layer = from.ws.project.stage.sublayer(&id).unwrap();
            let update = layer.export_updates(&has).unwrap();
            to.import_updates(&id, &update).unwrap();
        }
    }
    for _ in 0..3 {
        take(a, b);
        take(b, a);
    }
}
