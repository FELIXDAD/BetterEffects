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

fn verify_capacity(stage: &Stage) {
    let (fresh, reader) = registries();
    reader.sync(stage);
    let attr = PrimPath::new("/project").unwrap();
    let project = stage.prim(&attr).unwrap();
    let names = project.attr_names();
    let names: Vec<_> = names
        .into_iter()
        .filter_map(|s| s.strip_prefix(bae_plugin::project_effects::PREFIX))
        .collect();
    assert_eq!(names.len(), 64);
    for name in names {
        assert!(fresh.effects.get(name).is_some(), "{name}");
    }
    let comp = &bae_motion::query::comps(stage)[0];
    let layers = bae_motion::query::comp_layers(stage, comp);
    assert_eq!(layers.len(), 3);
    for scope in std::iter::once(None).chain(layers.iter().map(Some)) {
        let blob = extension_data::get(stage, PLUGIN, scope, "capacity.data")
            .unwrap()
            .unwrap();
        assert_eq!(blob, json!("x".repeat(extension_data::MAX_SCOPE - 2)));
    }
}

#[test]
#[ignore = "requires a file saved by another application"]
fn project_effects_check_external_resave() {
    assert!(
        std::env::var_os("BAE_PANEL_REOPEN_BAE").is_some()
            || std::env::var_os("BAE_PANEL_REOPEN_AEP").is_some()
    );
    if let Some(path) = std::env::var_os("BAE_PANEL_REOPEN_BAE") {
        verify_capacity(&Project::open(path).unwrap().stage);
    }
    if let Some(path) = std::env::var_os("BAE_PANEL_REOPEN_AEP") {
        let file = std::fs::read(path).unwrap();
        let data = aep::read_aep(&file, "return.aep").unwrap();
        let mut stage = Stage::new();
        open_document_into(&data, Path::new("return.aep"), &mut stage, &|_| None).unwrap();
        verify_capacity(&stage);
    }
}

#[test]
fn project_effects_capacity_and_aep_total_limit() {
    let mut project = Project::new();
    let mut commands = CommandRegistry::with_builtins();
    bae_motion::register_commands(&mut commands);
    let (regs, effects) = registries();
    effects.watch(&mut project.stage);
    let comp = commands
        .execute(
            &mut project.stage,
            &author(),
            "comp.create",
            json!({"name":"Capacity","width":320,"height":240}),
        )
        .unwrap()
        .output["path"]
        .clone();
    let mut layers = Vec::<PrimPath>::new();
    for i in 0..3 {
        let path = commands
            .execute(
                &mut project.stage,
                &author(),
                "layer.create",
                json!({"comp":comp,"name":format!("Card{i}"),"kind":"solid"}),
            )
            .unwrap()
            .output["path"]
            .clone();
        layers.push(serde_json::from_value(path).unwrap());
    }
    for i in 0..64 {
        let mut spec = definition();
        spec["id"] = json!(format!("gain{i}"));
        install(&mut project.stage, &effects, spec);
    }
    let mut extra = definition();
    extra["id"] = json!("over");
    assert!(effects.prepare(&project.stage, PLUGIN, extra).is_err());
    let fill = |stage: &mut Stage, id: &str| {
        let full = json!("x".repeat(extension_data::MAX_SCOPE - 2));
        stage
            .transact(&author(), "Capacity", |tx| {
                for scope in std::iter::once(None).chain(layers.iter().map(Some)) {
                    extension_data::set(tx, id, scope, "capacity.data", Some(&full))?;
                }
                Ok::<_, bae_model::CommandError>(())
            })
            .unwrap();
    };
    fill(&mut project.stage, PLUGIN);
    if let Some(path) = std::env::var_os("BAE_PANEL_FIXTURE_BAE") {
        project.save_as(path).unwrap();
    }
    let encode = |stage: &Stage| {
        let model = aep::with_ids(export::export(stage, &Default::default()), None);
        let defs = |key: &str| regs.definitions.get(key).map(|d| (*d).clone());
        aep::encode(&model, &defs)
    };
    let bytes = encode(&project.stage).unwrap();
    if let Some(path) = std::env::var_os("BAE_PANEL_FIXTURE_AEP") {
        std::fs::write(path, &bytes).unwrap();
    }
    let back = aep::read_aep(&bytes, "capacity.aep").unwrap();
    let mut stage = Stage::new();
    open_document_into(&back, Path::new("capacity.aep"), &mut stage, &|_| None).unwrap();
    verify_capacity(&stage);
    for i in 1..4 {
        fill(&mut project.stage, &format!("com.example.panel{i}"));
    }
    encode(&project.stage).unwrap();
    project
        .stage
        .transact(&author(), "Overflow", |tx| {
            extension_data::set(
                tx,
                "com.example.panel4",
                Some(&layers[0]),
                "more",
                Some(&json!(0)),
            )
        })
        .unwrap();
    let error = encode(&project.stage).unwrap_err().to_string();
    assert!(
        error.contains("4 MiB") && error.contains("com.example.panel"),
        "{error}"
    );
}

#[test]
fn project_effects_invalid_stored_json_disables_only_the_damaged_definition() {
    let (regs, effects) = registries();
    let mut stage = Stage::new();
    effects.watch(&mut stage);
    let name = install(&mut stage, &effects, definition());
    let mut second = definition();
    second["id"] = json!("other");
    let other = install(&mut stage, &effects, second);
    let def = regs.definitions.get(&name).unwrap();
    stage
        .transact(&author(), "Damaged data", |tx| {
            extension_data::define_effect(tx, None, &def, "{".into())
        })
        .unwrap();
    assert!(regs.effects.get(&name).is_none());
    assert!(regs.effects.get(&other).is_some());
    let (fresh, reader) = registries();
    reader.sync(&stage);
    assert!(fresh.effects.get(&name).is_none());
    assert!(fresh.effects.get(&other).is_some());
    assert!(effects.prepare(&stage, PLUGIN, definition()).is_err());
    stage.undo(&author()).unwrap();
    assert!(regs.effects.get(&name).is_some());
}
