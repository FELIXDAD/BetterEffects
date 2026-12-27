//! Layers that were copied in After Effects, pasted in BAE, and written for After Effects again
//! (Edit ▸ Copy to After Effects): the way there and back without a window.
//!
//! `BAE_AEP_OUT` keeps what is written, for After Effects itself to open
//! (`tools/ae/clipboard/back_in_ae.jsx` puts it into a comp and tells what it is there);
//! `BAE_FOOTAGE` is the folder its two files are in there.

use std::path::Path;

use bae_app::AppBuilder;
use bae_model::{AuthorId, CommandRegistry, PrimPath, Stage, Time};
use bae_motion::{from_ae, query};
use serde_json::{Value as Json, json};

const LAYERS: &str = include_str!("../../bae-motion/tests/from_ae/layers.bae-interchange.json");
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

fn path(v: &Json) -> PrimPath {
    PrimPath::new(v.as_str().unwrap()).unwrap()
}

#[test]
fn layers_come_from_after_effects_and_go_back() {
    let mut builder = AppBuilder::new();
    builder.add_module(bae_effects::EffectsModule);
    let app = builder.build();
    let mut commands = CommandRegistry::with_builtins();
    bae_motion::register_commands(&mut commands);
    let defs = app.registry::<bae_model::EffectDef>();
    bae_motion::effect::register_effect_commands(&mut commands, defs);
    let mut stage = Stage::new();
    let who = AuthorId::new("user:test").unwrap();
    let mut run = |stage: &mut Stage, id: &str, params: Json| {
        let ran = commands.execute(stage, &who, id, params);
        ran.unwrap_or_else(|e| panic!("{id}: {e}")).output
    };

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("layers.bae-interchange.json");
    let footage = std::env::var("BAE_FOOTAGE").unwrap_or_else(|_| "/film".into());
    std::fs::write(&file, LAYERS.replace("/film/", &format!("{footage}/"))).unwrap();
    let size =
        json!({"width": 320, "height": 180, "fps": 25, "duration_seconds": 4, "name": "Here"});
    let comp = path(&run(&mut stage, "comp.create", size)["path"]);
    let pasted = json!({"file": file, "comp": comp});
    let pasted = run(&mut stage, "layer.paste_from_ae", pasted);
    let unlike = pasted["unlike"].as_array().unwrap();
    let unlike: Vec<&Json> = unlike.iter().filter(|u| u["kind"] != "footage").collect();
    assert!(unlike.is_empty(), "{unlike:?}");
    let layers = query::comp_layers(&stage, &comp);
    // A layer whose parent goes along.
    let parent = json!({"layers": [layers[2]], "parent": layers[3]});
    run(&mut stage, "layer.set_parent", parent);

    let copied = bae_motion::copy_layers(&stage, &layers, Time::ZERO);
    let alone = from_ae::Alone::of(&stage, &comp, copied).project().unwrap();
    for version in [26, 25, 24, 23] {
        let aep = dir.path().join(format!("layers-{version}.aep"));
        let lacks = bae_host::aep::write_for(&alone, None, &aep, version).unwrap();
        assert!(lacks.is_empty(), "{version}: {lacks:?}");
        let back = bae_interop_ae::read_project(&aep).unwrap();
        let comps = &back.root("comps").unwrap().children;
        let there = comps.iter().find(|c| {
            let name = c.spec.attrs.get("name").and_then(|a| a.value.as_ref());
            name.and_then(|v| v.as_str()) == Some(from_ae::ALONE)
        });
        let there = there.unwrap().children.iter().find(|c| c.name == "layers");
        let names: Vec<&str> = (there.unwrap().children.iter())
            .map(|l| {
                l.spec.attrs["name"]
                    .value
                    .as_ref()
                    .unwrap()
                    .as_str()
                    .unwrap()
            })
            .collect();
        assert_eq!(names, NAMES, "{version}");
        if let Some(out) = std::env::var_os("BAE_AEP_OUT") {
            std::fs::copy(&aep, Path::new(&out).join(aep.file_name().unwrap())).unwrap();
        }
    }
}
