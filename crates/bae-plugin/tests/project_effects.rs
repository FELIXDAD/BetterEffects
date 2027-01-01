//! Round trips use fresh, empty registries: there is no installed authoring
//! extension or surviving compiled shader for the reopened file to rely on.

use bae_app::Registry;
use bae_interop_ae::{aep, export, open_document_into};
use bae_model::{AuthorId, CommandRegistry, PrimPath, Project, Stage};
use bae_motion::extension_data;
use bae_plugin::{AppEffectRegistries, Notices, project_effects::ProjectEffects};
use serde_json::{Value as Json, json};
use std::{path::Path, sync::Arc};

const PLUGIN: &str = "com.example.panel";

fn registries() -> (AppEffectRegistries, ProjectEffects) {
    let regs = AppEffectRegistries {
        definitions: Arc::new(Registry::new()),
        effects: Arc::new(Registry::new()),
    };
    (regs.clone(), ProjectEffects::new(regs, Notices::default()))
}

fn definition() -> Json {
    json!({
        "name":"Gain","id":"gain",
        "param":[{"id":1,"key":"amount","name":"Amount","type":"float","default":1.0,"range":[0.0,2.0]}],
        "wgsl":"fn pixel(c: vec4<f32>, px: BaePixel) -> vec4<f32> { return vec4<f32>(c.rgb * params.amount, c.a); }"
    })
}

fn author() -> AuthorId {
    AuthorId::new("user:test").unwrap()
}

#[test]
fn project_effects_port_uses_the_same_checks_without_a_public_definition() {
    let (regs, _) = registries();
    let port = bae_plugin::project_effects::port;
    assert!(port(PLUGIN, definition()["wgsl"].as_str().unwrap()).is_err());
    assert!(
        port(
            PLUGIN,
            "fn pixel(c: vec4<f32>, p: BaePixel) -> vec4<f32> { return c; }"
        )
        .is_ok()
    );
    assert!(regs.definitions.get("BAE.Panel.Port").is_none());
    assert!(regs.effects.get("BAE.Panel.Port").is_none());
}

fn install(stage: &mut Stage, effects: &ProjectEffects, spec: Json) -> String {
    let d = effects.prepare(stage, PLUGIN, spec).unwrap();
    stage
        .transact(&author(), "Define", |tx| {
            extension_data::define_effect(tx, d.previous.as_deref(), &d.def, d.encoded)
        })
        .unwrap();
    d.def.match_name
}

#[test]
fn project_effects_update_in_place_retain_animation_and_restore_on_undo() {
    let (regs, effects) = registries();
    let mut stage = Stage::new();
    effects.watch(&mut stage);
    let name = install(&mut stage, &effects, definition());
    let first = regs.effects.get(&name).unwrap();
    assert!(name.len() <= 31);
    assert_ne!(
        name,
        effects
            .prepare(&stage, "com.example.other", definition())
            .unwrap()
            .def
            .match_name
    );
    let mut commands = CommandRegistry::with_builtins();
    bae_motion::register_commands(&mut commands);
    bae_motion::effect::register_effect_commands(&mut commands, regs.definitions.clone());
    let run = |s: &mut Stage, id: &str, params: Json| {
        commands.execute(s, &author(), id, params).unwrap().output
    };
    let comp = run(&mut stage, "comp.create", json!({}))["path"].clone();
    let layer = run(
        &mut stage,
        "layer.create",
        json!({"comp":comp,"kind":"solid"}),
    )["path"]
        .clone();
    let effect = run(
        &mut stage,
        "effect.apply",
        json!({"match_name":name,"layers":[layer]}),
    )["effects"][0]
        .clone();
    let path: PrimPath = serde_json::from_value(effect.clone()).unwrap();
    run(
        &mut stage,
        "key.set",
        json!({"path":effect,"attr":"param:0001","time":0,"keyframe":{"value":{"type":"float","value":0.5}}}),
    );
    run(
        &mut stage,
        "attr.set_expression",
        json!({"path":effect,"attr":"param:0001","source":"value * 0.75"}),
    );
    let before = stage
        .prim(&path)
        .unwrap()
        .attr("param:0001")
        .unwrap()
        .clone();
    let mut replacement = definition();
    replacement["wgsl"] = json!("fn pixel(c:vec4<f32>, p:BaePixel)->vec4<f32> {return c;}");
    assert_eq!(install(&mut stage, &effects, replacement.clone()), name);
    assert!(!Arc::ptr_eq(&first, &regs.effects.get(&name).unwrap()));
    replacement["param"] = json!([]);
    install(&mut stage, &effects, replacement);
    assert!(regs.definitions.get(&name).unwrap().params.is_empty());
    install(&mut stage, &effects, definition());
    assert_eq!(stage.prim(&path).unwrap().attr("param:0001"), Some(&before));
    stage.undo(&author()).unwrap();
    assert!(regs.definitions.get(&name).unwrap().params.is_empty());
    stage.redo(&author()).unwrap();
    assert_eq!(regs.definitions.get(&name).unwrap().params.len(), 1);
    effects.sync(&Stage::new());
    assert!(regs.effects.get(&name).is_none());
}

#[test]
fn project_effects_reopen_from_bae_and_ae_without_installed_extension() {
    let mut project = Project::new();
    let mut commands = CommandRegistry::with_builtins();
    bae_motion::register_commands(&mut commands);
    let (regs, effects) = registries();
    effects.watch(&mut project.stage);
    bae_motion::effect::register_effect_commands(&mut commands, regs.definitions.clone());
    let name = install(&mut project.stage, &effects, definition());
    let mut run = |id: &str, params: Json| {
        commands
            .execute(&mut project.stage, &author(), id, params)
            .unwrap()
            .output
    };
    let comp = run("comp.create", json!({"width":320,"height":240}))["path"].clone();
    let layer = run(
        "layer.create",
        json!({"comp":comp,"kind":"solid","name":"Card"}),
    )["path"]
        .clone();
    let effect =
        run("effect.apply", json!({"match_name":name,"layers":[layer]}))["effects"][0].clone();
    let path: PrimPath = serde_json::from_value(effect).unwrap();
    project
        .stage
        .transact(&author(), "Graph", |tx| {
            extension_data::set(tx, PLUGIN, Some(&path), "graph", Some(&json!("<A&B>")))?;
            extension_data::set(tx, PLUGIN, None, "theme", Some(&json!("blue")))
        })
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("fx.bae");
    project.save_as(&file).unwrap();
    let loaded = Project::open(file).unwrap();
    let check = |stage: &Stage| {
        let (fresh, reader) = registries();
        reader.sync(stage);
        assert!(fresh.effects.get(&name).is_some());
        assert_eq!(
            extension_data::get(stage, PLUGIN, None, "theme").unwrap(),
            Some(json!("blue"))
        );
        let comp = &bae_motion::query::comps(stage)[0];
        let layer = &bae_motion::query::comp_layers(stage, comp)[0];
        let path = &bae_motion::effect::effects_of(stage, layer)[0];
        assert_eq!(
            extension_data::get(stage, PLUGIN, Some(path), "graph").unwrap(),
            Some(json!("<A&B>"))
        );
    };
    check(&loaded.stage);
    let model = aep::with_ids(export::export(&loaded.stage, &Default::default()), None);
    let defs = |key: &str| regs.definitions.get(key).map(|d| (*d).clone());
    let bytes = aep::encode(&model, &defs).unwrap();
    let back = aep::read_aep(&bytes, "fx.aep").unwrap();
    let mut stage = Stage::new();
    open_document_into(&back, Path::new("fx.aep"), &mut stage, &|_| None).unwrap();
    check(&stage);
}

#[test]
fn project_effects_reject_unsafe_shaders_bad_ids_and_oversize_defs() {
    let (_, effects) = registries();
    let stage = Stage::new();
    for (field, value) in [
        ("name", json!("名".repeat(32))),
        ("id", json!("invalid/other")),
        ("native", json!("library")),
        ("wgsl", json!("x".repeat(256 << 10))),
        (
            "wgsl",
            json!(
                "fn pixel(c:vec4<f32>,p:BaePixel)->vec4<f32>{var x=c; loop{x=x*0.9; if(x.a==p.layer_pos.x){break;}}return x;}"
            ),
        ),
    ] {
        let mut bad = definition();
        bad[field] = value;
        assert!(effects.prepare(&stage, PLUGIN, bad).is_err(), "{field}");
    }
    let mut bad = definition();
    bad["param"][0]["id"] = json!(10_000_000);
    assert!(effects.prepare(&stage, PLUGIN, bad).is_err());
    let mut bad = definition();
    bad["wgsl"] = json!("fn pixel(c:vec4<f32>, p:BaePixel)->vec4<f32>{ return unknown; }");
    let diag = effects.prepare(&stage, PLUGIN, bad).err().unwrap();
    assert!(diag.line.is_some() && diag.column.is_some(), "{diag}");
}
