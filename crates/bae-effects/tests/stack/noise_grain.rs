use super::*;

#[test]
fn point_defaults_follow_source_size_on_apply_and_reset() {
    assert_reference_points(&[
        ("VISINF Grain Duplication", 14, [15.5, 6.5]),
        ("VISINF Grain Removal", 30, [15.5, 6.5]),
    ]);
}

#[test]
fn grain_amount_reopens_old_switches_as_held_numbers() {
    use bae_model::{Interpolation, Keyframe, Value};
    let mut fx = Fx::new();
    let comp = fx.comp();
    let layer = fx.solid(&comp, [0.5; 3], [32, 32]);
    let effect = fx.apply(&layer, "VISINF Grain Removal");
    let amount = fx.apply(&layer, "VISINF Grain Removal");
    fx.param(&amount, 63, json!(Value::Float(0.375)));
    fx.param(&effect, 63, json!(Value::Bool(true)));
    for (time, on) in [(0, false), (10, true)] {
        fx.run("key.set",json!({"path":effect,"attr":"param:0063","time":time,"keyframe":Keyframe::linear(Value::Bool(on))}));
    }
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("grain.bae");
    Project::from_stage(fx.stage).save_as(&file).unwrap();
    let project = Project::open(&file).unwrap();
    let spec = project
        .stage
        .prim(&effect)
        .unwrap()
        .attr("param:0063")
        .unwrap();
    assert_eq!(spec.value, Some(Value::Float(1.)));
    assert_eq!(spec.keyframes[&Time::ZERO].interp_out, Interpolation::Hold);
    assert_eq!(spec.keyframes[&Time::ZERO].value, Value::Float(0.));
    assert_eq!(
        spec.keyframes.values().last().unwrap().value,
        Value::Float(1.)
    );
    assert_eq!(
        project.stage.prim(&amount).unwrap().value("param:0063"),
        Some(&Value::Float(0.375))
    );
}
