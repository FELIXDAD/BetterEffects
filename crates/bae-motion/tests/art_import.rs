//! `item.import_art`: an Illustrator file as a composition of its layers, as After Effects makes
//! it of tests/data/illustrator/art_layers.ai (26.2.1).
use bae_model::art_layer::ArtLayer;
use bae_model::{AuthorId, CommandRegistry, PrimPath, Stage, Value};
use serde_json::{Value as Json, json};

struct Fx {
    stage: Stage,
    registry: CommandRegistry,
    author: AuthorId,
}

impl Fx {
    fn new() -> Self {
        let mut registry = CommandRegistry::with_builtins();
        bae_motion::register_commands(&mut registry);
        Self {
            stage: Stage::new(),
            registry,
            author: AuthorId::new("test:art").unwrap(),
        }
    }

    fn run(&mut self, id: &str, params: Json) -> PrimPath {
        let done = self
            .registry
            .execute(&mut self.stage, &self.author, id, params)
            .unwrap_or_else(|e| panic!("{id}: {e}"));
        let path = done.output["path"].as_str().or(done.output.as_str());
        PrimPath::new(path.unwrap()).unwrap()
    }

    fn value(&self, at: &PrimPath, key: &str) -> Option<Value> {
        self.stage.prim(at)?.value(key).cloned()
    }

    fn text(&self, at: &PrimPath, key: &str) -> String {
        let value = self.value(at, key);
        value
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default()
    }
}

fn file() -> std::path::PathBuf {
    let data = "../bae-interop-ai/tests/data/illustrator/art_layers.ai";
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(data)
}

/// Three of the file's layers, from the lowest up.
fn document() -> Json {
    json!({"size": [400.0, 300.0], "layers": [
        {"name": "Same", "visible": true, "area": [19.75, 249.75, 70.25, 280.25]},
        {"name": "Hidden", "visible": false, "area": [142.687, 101.209, 257.313, 210.25]},
        {"name": "Empty", "visible": true, "area": null},
    ]})
}

#[test]
fn a_composition_has_the_layers_where_they_are() {
    for kind in ["composition", "retain_size"] {
        let own = kind == "retain_size";
        let mut fx = Fx::new();
        let params = json!({"file": file(), "document": document(), "kind": kind, "fps": 25.0});
        let comp = fx.run("item.import_art", params);
        assert_eq!(fx.text(&comp, "name"), "art_layers");
        assert_eq!(fx.value(&comp, "width"), Some(Value::Int(400)));
        let layers = fx.stage.children(&comp.child("layers").unwrap());
        // The uppermost first.
        let names: Vec<_> = layers.iter().map(|l| fx.text(l, "name")).collect();
        assert_eq!(names, ["Empty", "Hidden", "Same"]);
        let shown: Vec<_> = layers.iter().map(|l| fx.value(l, "enabled")).collect();
        let on = |on: bool| Some(Value::Bool(on));
        assert_eq!(shown, [on(true), on(false), on(true)]);

        let numbers = |at: &PrimPath, key: &str| match fx.value(at, key) {
            Some(Value::Vec3([x, y, _]) | Value::Vec2([x, y])) => [x, y],
            other => panic!("{key}: {other:?}"),
        };
        let item = |layer: &PrimPath| match fx.value(layer, "source") {
            Some(Value::PrimRef(item)) => item,
            other => panic!("{other:?}"),
        };
        let size = |item: &PrimPath| {
            ["width", "height"].map(|side| match fx.value(item, side) {
                Some(Value::Int(v)) => v,
                other => panic!("{other:?}"),
            })
        };
        let same = item(&layers[2]);
        assert_eq!(fx.text(&same, "name"), "Same/art_layers.ai");
        assert_eq!(fx.text(&same, "kind"), "vector");
        let of_file = ArtLayer::from_asset(&fx.stage.prim(&same).unwrap()).unwrap();
        assert_eq!((of_file.index, of_file.of), (0, Some(3)));
        assert_eq!(of_file.area.is_some(), own);
        let near = |is: [f64; 2], want: [f64; 2]| {
            let off = is.iter().zip(want).map(|(a, b)| (a - b).abs());
            assert!(off.fold(0.0, f64::max) < 1e-3, "{is:?} is not {want:?}");
        };
        let place = |l: &PrimPath| {
            let anchor = numbers(l, "transform:anchor_point");
            (anchor, numbers(l, "transform:position"))
        };
        let (anchor, position) = place(&layers[2]);
        if own {
            assert_eq!(size(&same), [51, 31]);
            near(anchor, [25.25, 15.25]);
            near(position, [45.0, 35.0]);
            assert_eq!(size(&item(&layers[1])), [115, 110]);
            near(place(&layers[1]).1, [200.0, 144.2705]);
            assert_eq!(size(&item(&layers[0])), [1, 1]);
            near(place(&layers[0]).1, [0.0, 300.0]);
        } else {
            assert_eq!(size(&same), [400, 300]);
            near(anchor, [200.0, 150.0]);
            near(position, [200.0, 150.0]);
        }
        // One undo step.
        fx.stage.undo(&fx.author).unwrap();
        assert!(!fx.stage.has_prim(&comp));
    }
}

#[test]
fn footage_is_the_file_or_one_layer_of_it() {
    let mut fx = Fx::new();
    let mut import = |more: Json| {
        let mut params = json!({"file": file(), "document": document(), "kind": "footage",
            "fps": 25.0});
        params
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        let item = fx.run("item.import_art", params);
        let layer = ArtLayer::from_asset(&fx.stage.prim(&item).unwrap());
        (
            fx.text(&item, "name"),
            layer.map(|l| (l.name, l.area.is_some())),
        )
    };
    assert_eq!(import(json!({})), ("art_layers.ai".into(), None));
    let one = import(json!({"layer": 1}));
    let name = "Hidden/art_layers.ai".to_owned();
    assert_eq!(one, (name.clone(), Some(("Hidden".into(), false))));
    let one = import(json!({"layer": 1, "own_size": true}));
    assert_eq!(one, (name, Some(("Hidden".into(), true))));
}
