//! Exercise the live links with the default renderer and a procedural cube.
//! Nothing needs a window, installed components or third-party assets.
use bae_anim::{Evaluator, LayerSource, glam::DVec3};
use bae_model::{AuthorId, CommandRegistry, PrimPath, Project, Stage, Time, Value};
use serde_json::{Value as Json, json};

struct Rig {
    stage: Stage,
    commands: CommandRegistry,
}

impl Rig {
    fn run(&mut self, command: &str, params: Json) -> Json {
        self.commands
            .execute(
                &mut self.stage,
                &AuthorId::new("user:test").unwrap(),
                command,
                params,
            )
            .unwrap_or_else(|e| panic!("{command}: {e}"))
            .output
    }
    fn create(&mut self, command: &str, params: Json) -> PrimPath {
        let v = self.run(command, params);
        PrimPath::new(v["path"].as_str().unwrap()).unwrap()
    }
    fn set(&mut self, path: &PrimPath, key: &str, value: Value) {
        self.run("attr.set", json!({"path":path,"attr":key,"value":value}));
    }
}

#[test]
fn the_surface_point_hides_behind_its_moving_parent() {
    bae_render::model::surface::install();
    let mut commands = CommandRegistry::with_builtins();
    bae_motion::register_commands(&mut commands);
    let mut rig = Rig {
        stage: Stage::new(),
        commands,
    };
    let mut comp = |name: &str| {
        rig.create(
            "comp.create",
            json!({"name":name,"width":1920,"height":1080,"fps":30}),
        )
    };
    let overlay = comp("Overlay");
    let scene = comp("Scene");
    let cube = rig.create("layer.create_mesh", json!({"comp":scene,"shape":"cube"}));
    let camera=rig.create("layer.create",json!({"comp":scene,"kind":"camera","position_3d":[960,540,-1800],"point_of_interest":[960,540,0]}));
    let source = rig.create(
        "layer.create",
        json!({"comp":overlay,"kind":"pre_comp","source":scene}),
    );
    let linked = rig.create("scene.link_camera", json!({"scene":source}));
    let mut eval = Evaluator::new();
    let world = eval.evaluate_comp(&rig.stage, &scene, Time::ZERO).unwrap();
    let eye = DVec3::new(960., 540., -1800.);
    let hit =
        bae_render::model::surface::pick(&rig.stage, &world, &|_| None, eye, DVec3::Z).unwrap();
    assert_eq!(hit.layer, cube);
    assert!((hit.distance - 1700.).abs() < 1e-4);
    assert!(DVec3::from_array(hit.position).abs_diff_eq(DVec3::new(0., 0., -100.), 1e-4));
    let point = rig.create(
        "scene.place_point",
        json!({"parent":hit.layer,"position":hit.position}),
    );
    let label = rig.create(
        "layer.create",
        json!({"comp":overlay,"kind":"solid","size":[18,18],"color":[1.,0.2,0.1,1.]}),
    );
    rig.run(
        "scene.follow_point",
        json!({"layer":label,"scene":source,"point":point}),
    );
    rig.run(
        "attr.set_expression",
        json!({"path":cube,"attr":"transform:rotation_y","source":"180*time","enabled":true}),
    );
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Depth.bae");
    Project::from_stage(rig.stage).save_as(&file).unwrap();
    rig.stage = Project::open(&file).unwrap().stage;
    let mut eval = Evaluator::new();
    for (seconds, opacity) in [(0., 1.), (1., 0.), (2., 1.)] {
        let frame = eval
            .evaluate_comp_shared(&rig.stage, &overlay, Time::from_seconds(seconds))
            .unwrap();
        assert!(frame.errors.is_empty(), "{:?}", frame.errors);
        let LayerSource::Comp {
            nested: Some(inner),
            ..
        } = &frame.layer(&source).unwrap().source
        else {
            panic!()
        };
        assert_eq!(
            inner
                .layer(&camera)
                .unwrap()
                .camera
                .as_ref()
                .unwrap()
                .world_matrix,
            frame
                .layer(&linked)
                .unwrap()
                .camera
                .as_ref()
                .unwrap()
                .world_matrix
        );
        let hidden =
            bae_render::model::surface::occlusion(&rig.stage, &frame, &label, &|_| None).unwrap();
        assert_eq!(hidden as f64, 1. - opacity);
        assert_eq!(frame.layer(&label).unwrap().opacity, opacity);
    }
    let before = rig.stage.revision();
    rig.set(
        &camera,
        "transform:position",
        Value::Vec3([960., 540., 1800.]),
    );
    for change in rig.stage.changes_since(before).unwrap() {
        eval.invalidate(change);
    }
    let frame = eval
        .evaluate_comp_shared(&rig.stage, &overlay, Time::from_seconds(2.))
        .unwrap();
    assert_eq!(frame.layer(&label).unwrap().opacity, 0.);
}

#[test]
fn imported_object_keys_expressions_and_pin_survive_reopen() {
    bae_render::model::surface::install();
    let mut commands = CommandRegistry::with_builtins();
    bae_motion::register_commands(&mut commands);
    let mut rig = Rig {
        commands,
        stage: Stage::new(),
    };
    let dir = tempfile::tempdir().unwrap();
    let gltf = dir.path().join("part.gltf");
    let points = [0f32, 0., 0., 1., 0., 0., 0., 1., 0.];
    std::fs::write(
        dir.path().join("tri.bin"),
        points.map(f32::to_le_bytes).concat(),
    )
    .unwrap();
    std::fs::write(
        &gltf,
        json!({
            "asset":{"version":"2.0"},"scenes":[{"nodes":[0]}],"scene":0,
            "nodes":[{"name":"Rig","children":[1]},{"name":"Wheel","mesh":0}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}],
            "buffers":[{"uri":"tri.bin","byteLength":36}],
            "bufferViews":[{"buffer":0,"byteLength":36}],
            "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"}]
        })
        .to_string(),
    )
    .unwrap();
    let bae_render::model::State::Ready(model) = bae_render::model::get(&gltf, true) else {
        panic!()
    };
    let key = &model.objects.nodes[1].key;
    let comp = rig.create(
        "comp.create",
        json!({"name":"Parts","width":1920,"height":1080,"fps":30}),
    );
    let asset = PrimPath::new("/model").unwrap();
    rig.run("prim.create", json!({"path":asset,"prim_type":"Asset"}));
    rig.set(&asset, "kind", Value::Enum("model".into()));
    rig.set(
        &asset,
        "file:original",
        Value::String(gltf.to_string_lossy().to_string()),
    );
    let layer = rig.create(
        "layer.create",
        json!({"comp":comp,"kind":"footage","source":asset}),
    );
    rig.set(
        &asset,
        "model:body_color",
        Value::Color([0.5, 0.2, 0.4, 1.]),
    );
    rig.run("model.migrate_paint", json!({}));
    assert!(
        rig.stage
            .prim(&asset)
            .unwrap()
            .value("model:body_color")
            .is_none()
    );
    rig.run("model.edit_objects",json!({"layer":layer,"edits":[{"source":key,"slot":{"name":""},"values":[["slot:roughness",Value::Float(0.65)],["slot:metallic",Value::Float(0.25)],["slot:opacity",Value::Float(0.7)],["slot:base",Value::Color([0.2,0.1,0.,1.])]]}]}));
    let pin = rig.create(
        "scene.place_point",
        json!({"parent":layer,"object":key,"position":[0.,0.,0.]}),
    );
    let node = rig
        .stage
        .prim(&pin)
        .unwrap()
        .value("scene:object")
        .unwrap()
        .as_prim_ref()
        .unwrap()
        .clone();
    for (time, x) in [(Time::ZERO, 0.), (Time::ONE_SECOND, 1.)] {
        rig.run("model.edit_objects",json!({"layer":layer,"time":time,"auto_key":true,"edits":[{"source":key,"values":[["transform:position",Value::Vec3([x,0.,0.])]]}]}));
    }
    rig.run("attr.set_expression",json!({"path":node,"attr":"transform:position","source":"value + [0, time, 0]","enabled":true}));
    let file = dir.path().join("objects.bae");
    Project::from_stage(rig.stage).save_as(&file).unwrap();
    let stage = Project::open(&file).unwrap().stage;
    let mut eval = Evaluator::new();
    let mut places = Vec::new();
    for time in [Time::ZERO, Time::ONE_SECOND] {
        let c = eval.evaluate_comp(&stage, &comp, time).unwrap();
        assert!(c.errors.is_empty(), "{:?}", c.errors);
        let edits = &c.layer(&layer).unwrap().objects;
        let object = &edits[0];
        let paint = edits.last().unwrap().materials[0].base.unwrap();
        assert!((paint[0] - 0.21404114).abs() < 0.00001);
        let slots = model.slots(edits, &model.objects.instances(edits, None));
        let m = model.materials[0].overridden(&slots[&0]);
        assert_eq!(m.base_color, [0.2, 0.1, 0.0, 0.7]);
        assert_eq!((m.roughness, m.metallic), (0.65, 0.25));
        let n = time.as_seconds();
        assert_eq!(object.position, [n, n, 0.]);
        places.push(c.layer(&pin).unwrap().world_matrix.w_axis.truncate());
    }
    assert!(
        (places[1] - places[0]).abs_diff_eq(DVec3::new(512., -512., 0.), 0.001),
        "{places:?}"
    );
}
