//! An opt-in file-format experiment, not a document reader or editing command.
//! Only a disposable copy gets the legacy arrays. The live replica never
//! expands its records. A second offline author starts at the same baseline.
use bae_model::{
    AuthorId, CommandRegistry, PrimPath, Project, Stage, Sublayer, SublayerId, Time, Value,
    effect::param_attr, export_sublayer_json,
};
use bae_vision::{ROTO, SPAN, STROKE_MODES, STROKES, append_stroke};
use serde_json::{Value as Json, json};
use std::{fs, path::Path};

const POINTS: usize = 256;
const MODES: [u8; 7] = [0, 1, 2, 3, 4, 5, 4];

fn run(stage: &mut Stage, name: &str, args: Json) -> Json {
    let mut commands = CommandRegistry::with_builtins();
    bae_motion::register_commands(&mut commands);
    commands
        .execute(stage, &AuthorId::system(), name, args)
        .unwrap()
        .output
}

fn set(stage: &mut Stage, path: &PrimPath, attr: &str, value: Value) {
    run(
        stage,
        "attr.set",
        json!({"path":path,"attr":attr,"value":value}),
    );
}

fn setup(stage: &mut Stage) -> PrimPath {
    let comp = run(
        stage,
        "comp.create",
        json!({"width":640,"height":360,"fps":25}),
    );
    let layer = run(
        stage,
        "layer.create",
        json!({"comp":comp["path"],"kind":"solid"}),
    );
    let layer = PrimPath::new(layer["path"].as_str().unwrap()).unwrap();
    let folder = layer.child("effects").unwrap();
    let effect = folder.child("Matte").unwrap();
    for (path, ty) in [(&folder, "Folder"), (&effect, "Effect")] {
        run(stage, "prim.create", json!({"path":path,"prim_type":ty}));
    }
    set(stage, &effect, "match_name", Value::String(ROTO.into()));
    set(
        stage,
        &effect,
        &param_attr(SPAN),
        Value::FloatList(vec![0., 0., 28_224_000.]),
    );
    effect
}

// This small sample has a single time, radius and mode per stroke. Its
// immutable attribute name is the record ID and fixes the merge order.
fn stroke(index: usize) -> Vec<f64> {
    let mut data = vec![
        0.,
        if index == 4 { -6. } else { 6. },
        f64::from(MODES[index]),
    ];
    for point in 0..POINTS {
        data.extend([
            (point * 2 + 32) as f64,
            (24 + index * 42 + point % 17) as f64,
        ]);
    }
    data
}

fn record(stage: &mut Stage, fx: &PrimPath, index: usize) {
    set(
        stage,
        fx,
        &format!("stroke:{index}"),
        Value::FloatList(stroke(index)),
    );
}

fn arrays(stage: &Stage, fx: &PrimPath, count: usize) -> (Value, Value) {
    let mut data = Vec::new();
    let mut modes = Vec::new();
    let prim = stage.prim(fx).unwrap();
    for i in 0..count {
        let Some(Value::FloatList(raw)) = prim.value(&format!("stroke:{i}")) else {
            panic!("missing stroke {i}");
        };
        assert_eq!(*raw, stroke(i));
        let (points, rest) = raw[3..].as_chunks::<2>();
        assert!(rest.is_empty());
        append_stroke(&mut data, Time(raw[0] as i64), raw[1], points);
        modes.extend(std::iter::repeat_n(raw[2], points.len()));
    }
    (Value::FloatList(data), Value::FloatList(modes))
}

fn expand(stage: &mut Stage, fx: &PrimPath, count: usize) {
    let (data, modes) = arrays(stage, fx, count);
    set(stage, fx, &param_attr(STROKES), data);
    set(stage, fx, &param_attr(STROKE_MODES), modes);
    set(
        stage,
        fx,
        "stroke:through",
        Value::String(format!("stroke:{}", count - 1)),
    );
}

fn check_projection(stage: &Stage, fx: &PrimPath, count: usize) {
    let (data, modes) = arrays(stage, fx, count);
    let prim = stage.prim(fx).unwrap();
    assert_eq!(prim.value(&param_attr(STROKES)), Some(&data));
    assert_eq!(prim.value(&param_attr(STROKE_MODES)), Some(&modes));
    assert_eq!(
        prim.value("stroke:through"),
        Some(&Value::String(format!("stroke:{}", count - 1)))
    );
}

fn root(project: &Project) -> &Sublayer {
    project.stage.sublayer(&SublayerId::root()).unwrap()
}

fn generate(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    let mut project = Project::new();
    let fx = setup(&mut project.stage);
    fs::write(dir.join("effect.txt"), fx.to_string()).unwrap();
    for i in 0..5 {
        record(&mut project.stage, &fx, i);
    }
    expand(&mut project.stage, &fx, 5);
    project.save_as(dir.join("base.bae")).unwrap();
    record(&mut project.stage, &fx, 5);
    project.save_as(dir.join("active.bae")).unwrap();
    let mut copy = Project::open(dir.join("active.bae")).unwrap();
    expand(&mut copy.stage, &fx, 6);
    copy.save_as(dir.join("expanded.bae")).unwrap();
    copy.write_baez(dir.join("expanded.baez"), &[]).unwrap();
    let expected = export_sublayer_json(&copy.stage, &SublayerId::root()).unwrap();
    fs::write(
        dir.join("expected.json"),
        serde_json::to_vec(&expected).unwrap(),
    )
    .unwrap();
    check_projection(&project.stage, &fx, 5);
}

fn rejoin(dir: &Path, path: &Path) {
    let id = SublayerId::root();
    let fx = PrimPath::new(&fs::read_to_string(dir.join("effect.txt")).unwrap()).unwrap();
    let mut a = Project::open(path).unwrap();
    let mut live = Project::open(dir.join("active.bae")).unwrap();
    let mut b = Project::open(dir.join("base.bae")).unwrap();
    check_projection(&a.stage, &fx, 6);
    check_projection(&live.stage, &fx, 5);
    let base = root(&b).version();
    let one = root(&live).export_updates(&base).unwrap();

    // The active A already knows every stroke that was saved. If importing
    // this delta still changes the legacy array from five strokes to six,
    // a full replacement travelled solely because of the projection.
    let before = root(&live).version();
    let different = before != root(&a).version();
    let extra = root(&a).export_updates(&before).unwrap();
    live.stage.import_updates(&id, &extra).unwrap();
    let (expanded, _) = arrays(&live.stage, &fx, 6);
    let resent = live.stage.prim(&fx).unwrap().value(&param_attr(STROKES)) == Some(&expanded);

    record(&mut b.stage, &fx, 6);
    let ab = root(&a).export_updates(&root(&b).version()).unwrap();
    let ba = root(&b).export_updates(&root(&a).version()).unwrap();
    b.stage.import_updates(&id, &ab).unwrap();
    a.stage.import_updates(&id, &ba).unwrap();
    assert_eq!(root(&a).version(), root(&b).version());
    assert_eq!(
        root(&a).doc().get_deep_value(),
        root(&b).doc().get_deep_value()
    );
    assert_eq!(arrays(&a.stage, &fx, 7), arrays(&b.stage, &fx, 7));
    let merged = b.stage.prim(&fx).unwrap().value(&param_attr(STROKES)) == Some(&expanded);
    println!(
        "{} old_segments={} merged_records=7 merged_segments={} lost=0 clock_changed={different} one_bytes={} projection_delta_bytes={} a_to_b={} b_to_a={} resent_complete_array={resent} legacy_array_reached_b={merged}",
        path.file_name().unwrap().to_string_lossy(),
        6 * POINTS,
        7 * POINTS,
        one.len(),
        extra.len(),
        ab.len(),
        ba.len()
    );
}

#[test]
#[ignore = "generate fixtures or check the files saved by unmodified releases"]
fn stroke_compat() {
    let dir = std::env::var_os("STROKE_PROBE").unwrap();
    let dir = Path::new(&dir);
    if std::env::var_os("CHECK_RELEASES").is_some() {
        for version in 13..=16 {
            for ext in ["bae", "baez"] {
                rejoin(dir, &dir.join(format!("saved-{version}.{ext}")));
            }
        }
    } else {
        generate(dir);
        for ext in ["bae", "baez"] {
            rejoin(dir, &dir.join(format!("expanded.{ext}")));
        }
    }
}
