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
