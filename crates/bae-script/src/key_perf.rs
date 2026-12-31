use super::*;
use bae_motion::{keys::KeyRef, query};
use std::time::{Duration, Instant};

#[test]
fn script_500_layer_walk() {
    let reg = standard_commands(Arc::new(Registry::new()));
    let mut env = ScriptEnv {
        commands: &|id| reg.get(id).cloned(),
        effects: &|_| None,
        active_comp: None,
        selected_layers: vec![],
        time: Time::ZERO,
        view: None,
        time_limit: Some(Duration::from_secs(180)),
    };
    let author = AuthorId::new("user:test").unwrap();
    let mut stage = Stage::new();
    let props = r#"
        function props(l) {
            var t = l.property("ADBE Transform Group");
            return [t.anchorPoint,t.xPosition,t.yPosition,t.zPosition,t.scale,
                    t.orientation,t.xRotation,t.yRotation,t.rotation,t.opacity];
        }
    "#;
    let setup = r#"
        var c = app.project.items.addComp("Probe",200,100,1,4,25);
        var l = c.layers.addSolid([1,0,0],"Test",50,50,1);
        l.threeDLayer = true;
        l.position.dimensionsSeparated = true;
        var ps = props(l);
        for (var i=0; i<10; i++) {
            var v = ps[i].value;
            ps[i].setValueAtTime(0,v);
            ps[i].setValueAtTime(1,v);
        }
        for (var i=1; i<500; i++) l.duplicate();
        c.numLayers
    "#;
    let (report, _) = run(
        &mut stage,
        &author,
        &env,
        "fixture",
        &format!("{props}{setup}"),
    )
    .unwrap();
    assert_eq!(report.error, None);
    let comp = query::comps(&stage).remove(0);
    let paths = query::comp_layers(&stage, &comp);
    assert_eq!(paths.len(), 500);
    env.active_comp = Some(comp);
    let mut keys = vec![];
    for path in &paths {
        for name in [
            "anchor_point",
            "position_x",
            "position_y",
            "position_z",
            "scale",
            "orientation",
            "rotation_x",
            "rotation_y",
            "rotation",
            "opacity",
        ] {
            let attr = format!("transform:{name}");
            let spec =
                query::attr_spec(&stage, path, &attr).unwrap_or_else(|| panic!("missing {name}"));
            assert_eq!(spec.keyframes.len(), 2, "{name}");
            for time in spec.keyframes.keys() {
                keys.push(KeyRef::new(path.clone(), &attr, *time));
            }
        }
    }
    assert_eq!(keys.len(), 10000);
    let walk = r#"
        var c = app.project.activeItem, total = 0;
        for(var i=1;i<=500;++i) {
            var ps = props(c.layer(i));
            for(var j=0;j<10;++j) if(ps[j].selected) total++;
        }
        total
    "#;
    let code = format!("{props}{walk}");
    stage
        .transact(&author, "read", |tx| {
            let mut state = new_state(tx, &env, "walk", ProjectAccess::Read);
            state.selected_keys = keys.into();
            let start = Instant::now();
            let found = engine::execute(&mut state, engine::Program::File(&code)).unwrap();
            let ms = start.elapsed().as_secs_f64() * 1000.;
            assert_eq!(found.as_f64(), Some(5000.0));
            println!("KEY_WALK_MS={ms:.3} count={found}");
            Ok::<(), CommandError>(())
        })
        .unwrap();
}
