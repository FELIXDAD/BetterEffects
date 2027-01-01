use super::*;
use crate::{
    ProjectAccess::{None as NoAccess, Read, Write},
    RunScript,
};
use bae_model::{AuthorId, CommandRegistry, Stage};
use serde_json::json;

struct Document {
    registry: CommandRegistry,
    stage: Stage,
}

impl Document {
    fn new() -> Self {
        let mut registry = crate::standard_commands(Arc::default());
        registry
            .register(RunScript::standalone(Arc::default()))
            .unwrap();
        Self {
            registry,
            stage: Stage::new(),
        }
    }

    fn call(&mut self, access: ProjectAccess, request: Json) -> Result<Json, String> {
        dispatch(
            self,
            access,
            false,
            "Stagger",
            request,
            || json!({"layers": []}),
        )
    }
}

impl Host for Document {
    fn command(&self, id: &str) -> Option<Arc<dyn DynCommand>> {
        self.registry.get(id).cloned()
    }
    fn stage(&self) -> &Stage {
        &self.stage
    }
    fn prim(&self, params: Json) -> Result<Json, String> {
        Ok(params)
    }
    fn apply(&mut self, label: &str, batch: Batch) -> Result<Json, String> {
        let author = AuthorId::new("user:test").unwrap();
        self.stage
            .transact(&author, label, |tx| batch.run(tx))
            .map(|(value, _)| value)
            .map_err(|e| e.to_string())
    }
}

#[test]
fn prim_get_shares_filenames_without_local_directories() {
    let file = |name: &str| json!(bae_model::AttrSpec::with_value(name));
    let text = bae_model::TextDocument::new("one/two", r"C:\private\fonts\a.otf", 24.0);
    let prim = json!({
        "path":"/assets/clip",
        "attributes":{
            "file:original":file("/private/shots/take.mov"),
            "file:relative":file("../private/shots/take.mov"),
            "file:other":file("local:private/name.wav"),
            "file:size":{"value":{"type":"int","value":42}},
            "proxy":file(r"\\private\share\proxy.mp4"),
            "text:source":{"keyframes":{"0":{"value":bae_model::Value::TextDocument(Box::new(text))}}},
            "param:1":file("C:/private/film.cube"),
            "param:2":{"value":{"type":"prim_ref","value":"/comps/one/layers/one"}}
        },
        "defaults":{"font_file":{"default":{"type":"string","value":"private/fonts/b.ttf"}}}
    });
    let result = Document::new()
        .call(
            Read,
            json!({
                "op":"query","name":"prim.get","params":prim
            }),
        )
        .unwrap();
    assert!(!result.to_string().contains("private"));
    let attrs = &result["attributes"];
    for (attr, name) in [
        ("file:original", "take.mov"),
        ("file:relative", "take.mov"),
        ("file:other", "name.wav"),
        ("proxy", "proxy.mp4"),
        ("param:1", "film.cube"),
    ] {
        assert_eq!(attrs[attr], file(name));
    }
    let doc = &attrs["text:source"]["keyframes"]["0"]["value"]["value"];
    assert_eq!(doc["font"], "a.otf");
    assert_eq!(doc["text"], "one/two");
    assert_eq!(result["defaults"]["font_file"]["default"]["value"], "b.ttf");
    assert_eq!(result["path"], prim["path"]);
    assert_eq!(attrs["file:size"], prim["attributes"]["file:size"]);
    assert_eq!(attrs["param:2"], prim["attributes"]["param:2"]);
}

fn rejected(id: &str, params: Json) {
    let doc = Document::new();
    let command = doc.command(id).unwrap();
    // Check admission only. A regression must never actually touch a file or run a script.
    assert!(
        check(&doc.stage, id, &*command, &params).is_err(),
        "{id}: {params}"
    );
}

#[test]
fn no_script_even_with_write() {
    rejected("script.run", json!({"source": "1"}));
}

#[test]
fn no_file_commands_even_with_write() {
    for name in [
        "asset.set_file",
        "item.import",
        "item.set_proxy",
        "item.replace_file",
        "item.reload_files",
        "effect.apply_preset",
        "item.import_replace_usage",
        "ae.import",
    ] {
        rejected(name, json!({"file": "not-a-file"}));
    }
}

#[test]
fn no_file_references_even_in_a_list() {
    let file =
        json!({"path":"/assets/a","attr":"file:original","value":{"type":"string","value":"a"}});
    rejected("attr.set", file.clone());
    rejected("attr.set_many", json!({"edits":[file]}));
    rejected(
        "attr.set_many",
        json!({"edits":[["/assets/a","file:original",0,{}]]}),
    );
    rejected(
        "layer.set_attr",
        json!({"attr":"file:proxy","value":{"type":"int","value":2}}),
    );
}

#[test]
fn paths_in_effects_fonts_and_proxies() {
    for path in [
        r"\\example.invalid\a",
        "smb://example.invalid/a",
        "a.cube",
        "/a.ttf",
        "C:/a.otf",
    ] {
        for attr in ["param:1", "font", "proxy", "transform:opacity"] {
            let edit = json!({"attr":attr,"value":{"type":"string","value":path}});
            rejected("attr.set_at", edit.clone());
            rejected("attr.set_many", json!({"edits":[edit]}));
            rejected("key.set", json!({"attr": attr, "keyframe":edit}));
        }
        rejected("text.set_style", json!({"font":path}));
        rejected("item.set_proxy", json!({"file":path}));
    }
}

#[test]
fn read_only_queries_are_not_commands() {
    let mut doc = Document::new();
    let query = json!({"op":"query","name":"selection.get"});
    assert!(doc.call(NoAccess, query.clone()).is_err());
    assert_eq!(doc.call(Read, query).unwrap()["layers"], json!([]));
    let frame = json!({"op":"query","name":"render.frame"});
    assert!(
        doc.call(Write, frame.clone())
            .unwrap_err()
            .contains("permission")
    );
    assert!(dispatch(&mut doc, Write, true, "Stagger", frame, || Json::Null).is_err());
    assert!(
        doc.call(Write, json!({"op":"query","name":"script.run"}))
            .is_err()
    );
    let run = json!({"op":"run","steps":[{"id":"comp.create","params":{}}]});
    assert!(doc.call(Read, run).is_err());
    rejected("comp.create", json!({"by_itself":true}));
}

#[test]
fn a_batch_is_one_named_undo_and_nothing_on_failure() {
    let mut doc = Document::new();
    let first = json!({"id":"comp.create","params":{"name":"A"}});
    for second in [
        json!({"id":"item.import","params":{}}),
        json!({"id":"comp.create","params":{"width":0}}),
    ] {
        assert!(
            doc.call(Write, json!({"op":"run","steps":[first, second]}))
                .is_err()
        );
        assert!(bae_motion::query::comps(&doc.stage).is_empty());
    }
    let second = json!({"id":"comp.create","params":{"name":"B"}});
    let results = doc
        .call(Write, json!({"op":"run","steps":[first, second]}))
        .unwrap();
    assert_eq!(results.as_array().unwrap().len(), 2);
    let list = doc
        .call(Read, json!({"op":"query","name":"comp.list"}))
        .unwrap();
    assert_eq!(list.as_array().unwrap().len(), 2);
    let author = AuthorId::new("user:test").unwrap();
    assert_eq!(doc.stage.undo_label(&author), Some("Stagger"));
    doc.stage.undo(&author).unwrap();
    assert!(bae_motion::query::comps(&doc.stage).is_empty());
}

#[test]
fn panel_nested_values_are_checked_at_every_depth() {
    let bad = json!({"path":"/a","attr":"param:0001","value":{"type":"string","value":"lut.cube"}});
    rejected(
        "key.edit",
        json!({"edits":[{"key":bad,"value":bad["value"]}]}),
    );
    rejected("content.duplicate", json!({"edits":[bad]}));
    rejected("key.reverse", json!({"keys":[["/a","file:original",0]]}));
    rejected(
        "attr.clear",
        json!({"path":"/project","attr":"extension:data:a.b:c"}),
    );
    rejected(
        "key.paste_many",
        json!({"items":[{"keys":[],"expression":{"source":"1"}}]}),
    );
    rejected(
        "key.paste",
        json!({"attr":"param:0001","keys":[{"keyframe":bad}]}),
    );
    rejected("layer.styles", json!({"operation":"paste","attrs":{}}));
    rejected("layer.slip", json!({"keys":[{"attr":"proxy"}]}));
    rejected("key.edit", json!({"edits":[["/a",0,bad]]}));
    let mut doc = Document::new();
    let prim = doc
        .call(
            Read,
            json!({"op":"query","name":"prim.get","params":{
                "attributes":{"extension:data:a.b:key":"secret","extension:effect:x":"secret"}
            }}),
        )
        .unwrap();
    assert_eq!(prim["attributes"], json!({}));
    assert!(drag_batch(&doc, Read, json!([{"id":"layer.create","params":{}}])).is_err());
}

#[test]
fn panel_property_camera_and_comp_queries_use_comp_flicks() {
    let mut doc = Document::new();
    let comp = doc
        .call(
            Write,
            json!({"op":"run","steps":[{"id":"comp.create","params":{"width":320,"height":240}}]}),
        )
        .unwrap()[0]["path"]
        .clone();
    let layer = doc.call(Write, json!({"op":"run","steps":[{"id":"layer.create","params":{"comp":comp,"kind":"null"}}]})).unwrap()[0]["path"].clone();
    let key = json!({"path":layer,"attr":"transform:opacity","time":0,
        "keyframe":{"value":{"type":"float","value":35.0},"ease_in":[{"speed":1.0,"influence":50.0}]}});
    doc.call(
        Write,
        json!({"op":"run","steps":[{"id":"key.set","params":key}]}),
    )
    .unwrap();
    let mut query = |name: &str, params: Json| {
        doc.call(Read, json!({"op":"query","name":name,"params":params}))
    };
    let c = query("comp.get", json!({"comp":comp})).unwrap();
    assert_eq!(c["work_area"]["end"], c["duration"]);
    assert_eq!(c["width"], 320);
    let cam = query("camera.get", json!({"comp":comp,"time":0})).unwrap();
    assert_eq!(cam["view"][12], -160.0);
    assert_eq!(cam["projection"][7], 120.0);
    assert_eq!(cam["position"][0], 160.0);
    let prop = query("property.get", key).unwrap();
    assert_eq!(prop["value"]["value"], 35.0);
    assert_eq!(prop["raw"]["keyframes"]["0"]["ease_in"][0]["speed"], 1.0);
    for attr in ["extension:data:other:key", "extension:effect:foo"] {
        assert!(query("property.get", json!({"path":layer,"attr":attr,"time":0})).is_err());
    }
    assert!(query("camera.get", json!({"comp":comp,"time":0.5})).is_err());
}

#[test]
fn panel_thousand_layer_query() {
    let mut doc = Document::new();
    let comp = doc
        .call(
            Write,
            json!({"op":"run","steps":[{"id":"comp.create","params":{}}]}),
        )
        .unwrap()[0]["path"]
        .clone();
    let layers: Vec<_> = (0..1000)
        .map(|i| json!({"comp":comp,"kind":"null","name":format!("L{i}")}))
        .collect();
    doc.call(
        Write,
        json!({"op":"run","steps":[{"id":"layer.create_many","params":{"layers":layers}}]}),
    )
    .unwrap();
    let request = json!({"op":"query","name":"comp.layers","params":{"comp":comp}});
    let now = std::time::Instant::now();
    let result = doc.call(Read, request).unwrap();
    let bytes = serde_json::to_vec(&result).unwrap();
    let elapsed = now.elapsed();
    assert_eq!(result.as_array().unwrap().len(), 1000);
    eprintln!(
        "panel comp.layers (1000 paths, {} bytes) {elapsed:?}",
        bytes.len()
    );
    let items = result
        .as_array()
        .unwrap()
        .iter()
        .take(200)
        .map(|p| json!({"path":p,"attr":"transform:opacity","time":0}))
        .collect::<Vec<_>>();
    let now = std::time::Instant::now();
    for item in &items {
        let answer = doc
            .call(
                Read,
                json!({"op":"query","name":"property.get","params":item}),
            )
            .unwrap();
        std::hint::black_box(serde_json::to_vec(&answer).unwrap());
    }
    eprintln!(
        "200 individual property.get with serialization {:?}",
        now.elapsed()
    );
    let request = json!({"op":"query","name":"properties.get","params":{"items":items}});
    let now = std::time::Instant::now();
    let result = doc.call(Read, request).unwrap();
    let bytes = serde_json::to_vec(&result).unwrap();
    let many = now.elapsed();
    assert_eq!(result.as_array().unwrap().len(), 200);
    eprintln!(
        "one properties.get (200 values, {} bytes) {many:?}",
        bytes.len()
    );
    if !cfg!(debug_assertions) {
        assert!(many <= std::time::Duration::from_millis(5));
        assert!(elapsed <= std::time::Duration::from_millis(5));
    }
}

#[test]
fn panel_expression_and_font_permissions() {
    let mut doc = Document::new();
    let comp = doc
        .call(
            Write,
            json!({"op":"run","steps":[{"id":"comp.create","params":{}}]}),
        )
        .unwrap()[0]["path"]
        .clone();
    let layer = doc.call(Write, json!({"op":"run","steps":[{"id":"layer.create","params":{"comp":comp,"kind":"null"}}]})).unwrap()[0]["path"].clone();
    for (id, params) in [
        (
            "attr.set_expression",
            json!({"path":layer,"attr":"transform:rotation","source":"time * 90"}),
        ),
        (
            "text.create",
            json!({"font":"Noto Sans CJK SC","text":"字"}),
        ),
        ("text.set_style", json!({"style":{"font":"Example-Bold"}})),
    ] {
        check(&doc.stage, id, &*doc.command(id).unwrap(), &params).unwrap();
    }
    rejected(
        "attr.set_expressions",
        json!({"items":[["/a","extension:data:a.b:c","1"]]}),
    );
    rejected(
        "attr.bake_expression",
        json!({"items":[{"attr":"param:1","keys":[{"value":{"type":"string","value":"a.cube"}}]}]}),
    );
    for font in [
        json!("a.woff2"),
        json!("file:foo"),
        json!("../foo"),
        json!([1, 2]),
    ] {
        rejected("text.create", json!({"style":{"font":font}}));
        rejected("text.set_style", json!({"style":{"font":font}}));
    }
    rejected("text.create", json!({"font_data":[1,2,3]}));
    rejected("text.set_style", json!({"style":["a.ttf"]}));
}

#[test]
fn panel_schema_property_types_and_expression_only_source_text() {
    use bae_model::{PrimType as P, schema::attr_def};
    for (kind, attr) in [
        (P::SHAPE_OPERATOR, "trim:start"),
        (P::SHAPE_OPERATOR, "trim:end"),
        (P::SHAPE_OPERATOR, "trim:offset"),
        (P::SHAPE_OPERATOR, "repeater:copies"),
        (P::STAR, "star_type"),
        (P::STAR, "points"),
        (P::STAR, "inner_radius"),
        (P::STAR, "outer_radius"),
        (P::RECT, "roundness"),
        (P::STROKE, "dash_1"),
        (P::GRADIENT_FILL, "start_point"),
        (P::GRADIENT_FILL, "colors"),
        (P::TEXT_ANIMATOR, "animator:opacity"),
        (P::TEXT_SELECTOR, "start"),
        (P::LAYER, "camera:zoom"),
        (P::LAYER, "light:radius"),
        (P::LAYER, "audio:levels"),
        (P::LAYER, "material:metal"),
    ] {
        let def = attr_def(&kind, attr).unwrap();
        assert!(admitted(def, None, false), "{attr}");
        assert!(!admitted(
            def,
            Some(&json!({"type":"string","value":"path"})),
            false
        ));
    }
    let ty = attr_def(&P::STAR, "star_type").unwrap();
    assert!(admitted(
        ty,
        Some(&json!({"type":"enum","value":"polygon"})),
        false
    ));
    assert!(!admitted(
        ty,
        Some(&json!({"type":"enum","value":"file"})),
        false
    ));
    let source = attr_def(&P::LAYER, "text:source").unwrap();
    assert!(admitted(source, None, true));
    assert!(!admitted(source, None, false));
    assert!(!admitted(
        source,
        Some(&json!({"type":"text_document"})),
        true
    ));
}

// Frozen output of the match arms at 7bb23b4c833, independent of the lookup table.
#[test]
fn panel_command_decisions_and_messages_match_the_snapshot() {
    let sorted = |names: &[&str]| names.windows(2).all(|pair| pair[0] < pair[1]);
    assert!(sorted(COMMANDS));
    assert!(!sorted(&["b", "a"]));
    assert!(!sorted(&["a", "a"]));
    let mut keys = std::collections::BTreeSet::new();
    for row in include_str!("permissions.tsv").lines() {
        let (id, output) = row.split_once('\t').unwrap();
        assert!(keys.insert(id), "{id}");
        let expected = if output == "Ok" { Ok(()) } else { Err(output) };
        assert_eq!(classify(id), Some(expected), "{id}");
        assert_eq!(classify(&id.to_ascii_uppercase()), None);
        assert_eq!(classify(&format!("{id} ")), None);
        assert_eq!(classify(&format!("{id}.unknown")), None);
    }
    assert_eq!(keys.len(), 200);
    assert_eq!(keys.into_iter().collect::<Vec<_>>(), COMMANDS);
    for unknown in [
        "",
        "script",
        "layer.unknown",
        "user.command",
        "text.set_style\0",
    ] {
        assert_eq!(classify(unknown), None);
    }
}
