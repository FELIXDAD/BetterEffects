//! Layers that were copied in After Effects 26.2.1, pasted here.
//!
//! `from_ae/layers.bae-interchange.json` is what the panel in AE writes of ten layers of the
//! comp that `tools/ae/clipboard/in_ae.jsx` builds: Solid (keyframes, child of a null that was
//! not copied), Animated (keyframes, an expression, a blur, a mask), Text, Shape, Still, Film,
//! Precomp (two comps deep), Adjustment, Camera, Light, in this order.

use std::sync::Arc;

use bae_app::Registry;
use bae_model::{AuthorId, CommandRegistry, EffectDef, PrimPath, Stage, Time, Value};
use bae_motion::{from_ae, query};
use serde_json::{Value as Json, json};

const FILE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/from_ae/layers.bae-interchange.json"
);
const NAMES: [&str; 10] = [
    "Solid",
    "Animated",
    "Text",
    "Shape",
    "Still",
    "Film",
    "Precomp",
    "Adjustment",
    "Camera",
    "Light",
];

struct Fx {
    stage: Stage,
    reg: CommandRegistry,
}

impl Fx {
    fn new() -> (Self, PrimPath) {
        let mut reg = CommandRegistry::with_builtins();
        bae_motion::register_commands(&mut reg);
        let defs: Arc<Registry<EffectDef>> = Arc::default();
        bae_motion::effect::register_effect_commands(&mut reg, defs);
        let mut fx = Fx {
            stage: Stage::new(),
            reg,
        };
        let comp = fx.comp("Here");
        (fx, comp)
    }

    fn run(&mut self, id: &str, params: Json) -> Json {
        let who = AuthorId::new("user:test").unwrap();
        let ran = self.reg.execute(&mut self.stage, &who, id, params);
        ran.unwrap_or_else(|e| panic!("{id}: {e}")).output
    }

    fn comp(&mut self, name: &str) -> PrimPath {
        let size = json!({"width": 320, "height": 180, "fps": 25, "name": name});
        path(&self.run("comp.create", size)["path"])
    }

    fn names(&self, layers: &[PrimPath]) -> Vec<String> {
        let name = |l| query::display_name_of(&self.stage, l);
        layers.iter().map(name).collect()
    }
}

fn path(v: &Json) -> PrimPath {
    PrimPath::new(v.as_str().unwrap()).unwrap()
}

fn paths(v: &Json) -> Vec<PrimPath> {
    v.as_array().unwrap().iter().map(path).collect()
}

#[test]
fn pasted_where_a_copy_of_bae_would_be() {
    let (mut fx, comp) = Fx::new();
    let mut own = Vec::new();
    for _ in 0..2 {
        let null = fx.run("layer.create", json!({"comp": comp, "kind": "null"}));
        own.insert(0, path(&null["path"]));
    }
    let before = fx.stage.flatten();
    let out = fx.run(
        "layer.paste_from_ae",
        json!({"file": FILE, "comp": comp, "above": own[1]}),
    );
    let pasted = paths(&out["paths"]);
    assert_eq!(fx.names(&pasted), NAMES);
    let all = query::comp_layers(&fx.stage, &comp);
    assert_eq!(all[0], own[0]);
    assert_eq!(all[1..11], pasted);
    assert_eq!(all[11], own[1]);

    let stage = &fx.stage;
    let value = |layer: usize, attr: &str| stage.prim(&pasted[layer]).unwrap().value(attr).cloned();
    // Its null was not copied: it has no parent and is where it was, in AE too.
    assert_eq!(value(0, "parent"), None);
    let position = query::attr_spec(stage, &pasted[0], "transform:position").unwrap();
    let keys: Vec<(Time, Value)> = (position.keyframes.iter())
        .map(|(t, k)| (*t, k.value.clone()))
        .collect();
    let second = Time::from_seconds(1.0);
    assert_eq!(
        keys,
        [
            (Time::ZERO, Value::Vec3([-90.0, -10.0, 0.0])),
            (second, Value::Vec3([50.0, 20.0, 0.0])),
        ]
    );
    let opacity = query::attr_spec(stage, &pasted[1], "transform:opacity").unwrap();
    assert!(opacity.expression.is_some());
    let inside = stage.children(&pasted[1]);
    let inside: Vec<&str> = inside.iter().map(PrimPath::name).collect();
    assert!(
        inside.contains(&"effects") && inside.contains(&"masks"),
        "{inside:?}"
    );

    // What they show is in the project, where BAE has such things.
    let source = |layer| {
        value(layer, "source")
            .and_then(|v| v.as_prim_ref().cloned())
            .unwrap()
    };
    assert!(
        source(0).as_str().starts_with("/assets/solids/"),
        "{}",
        source(0)
    );
    assert_eq!(source(5).parent().unwrap().as_str(), "/assets");
    let inner = source(6);
    assert_eq!(inner.parent().unwrap().as_str(), "/comps");
    let deep = query::comp_layers(stage, &inner);
    let deep = stage.prim(&deep[0]).unwrap().value("source").cloned();
    assert!(stage.has_prim(deep.unwrap().as_prim_ref().unwrap()));
    // Nothing else came: not the comp they were copied in, not the null.
    let items = paths(&out["items"]);
    assert_eq!(items.len(), 8, "{items:?}");
    assert!(items.iter().all(|item| stage.has_prim(item)));
    assert_eq!(query::comps(stage).len(), 3);
    // The registry of this test knows no effects.
    assert!(
        out["unlike"].to_string().contains("ADBE Gaussian Blur 2"),
        "{}",
        out["unlike"]
    );

    fx.stage.undo(&AuthorId::new("user:test").unwrap()).unwrap();
    assert_eq!(fx.stage.flatten(), before);
}

/// Pasted twice, the footage and the solids are those of the first time.
#[test]
fn footage_that_is_there_is_used() {
    let (mut fx, comp) = Fx::new();
    let paste = json!({"file": FILE, "comp": comp});
    let first = fx.run("layer.paste_from_ae", paste.clone());
    let again = fx.run("layer.paste_from_ae", paste);
    let sources = |out: &Json| -> Vec<Option<Value>> {
        let layers = paths(&out["paths"]);
        let source = |l| fx.stage.prim(l).unwrap().value("source").cloned();
        layers.iter().map(source).collect()
    };
    let (one, two) = (sources(&first), sources(&again));
    for (i, name) in NAMES.iter().enumerate() {
        assert_eq!(one[i] == two[i], *name != "Precomp", "{name}");
    }
    assert_eq!(fx.stage.children(&comp.child("layers").unwrap()).len(), 20);
}

/// The other way: a project of the copied layers and what they show, nothing else.
#[test]
fn copied_layers_alone() {
    let (mut fx, comp) = Fx::new();
    let out = fx.run("layer.paste_from_ae", json!({"file": FILE, "comp": comp}));
    let other = fx.comp("Another");
    fx.run("layer.create", json!({"comp": other, "kind": "null"}));
    let pasted = paths(&out["paths"]);
    let chosen = [pasted[6].clone(), pasted[0].clone()];
    let copied = bae_motion::copy_layers(&fx.stage, &chosen, Time::ZERO);
    let before = fx.stage.flatten();
    let alone = from_ae::Alone::of(&fx.stage, &comp, copied);
    assert_eq!(fx.stage.flatten(), before);
    fx.stage = alone.project().unwrap();
    let stage = &fx.stage;
    let sorted = |paths: &[PrimPath]| {
        let mut names = fx.names(paths);
        names.sort();
        names
    };
    let comps = query::comps(stage);
    assert_eq!(sorted(&comps), [from_ae::ALONE, "Deep", "Inner"]);
    let alone = comps
        .iter()
        .find(|c| query::display_name_of(stage, c) == from_ae::ALONE);
    let layers = query::comp_layers(stage, alone.unwrap());
    assert_eq!(fx.names(&layers), ["Precomp", "Solid"]);
    let solids = stage.children(&PrimPath::new(query::SOLIDS_FOLDER).unwrap());
    assert_eq!(sorted(&solids), ["Leaf", "Solid"]);
}
