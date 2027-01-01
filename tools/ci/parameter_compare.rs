//! CI-only check against serde for every field, including error priority and unknown names.
use bae_model::Command;
use serde_json::{Value, json};

fn sample(name: &str, id: &str) -> Value {
    match name {
        "path" | "comp" | "layer" | "parent" => json!("/a"),
        "from" | "to" if id == "prim.move" => json!("/a"),
        "from" | "to" | "into" | "id" => json!("root"),
        "name" | "source" | "renderer" => json!("example"),
        "attr" => json!("opacity"),
        "prim_type" => json!("Comp"),
        "time" | "start" | "end" | "index" | "label" => json!(1),
        "enabled" | "keep" => json!(true),
        "value" => json!({"type":"float","value":42.0}),
        "keyframe" => json!({"value":{"type":"float","value":42.0}}),
        "items" | "moves" | "references" => json!([]),
        "file" => json!({"original":"sample.png","size":12}),
        _ => Value::Null,
    }
}

fn check<C: Command>(names: &[&str]) -> usize
where
    C::Params: std::fmt::Debug,
{
    let seq: Vec<_> = names.iter().map(|name| sample(name, C::ID)).collect();
    let mut object = json!({});
    for (&name, value) in names.iter().zip(&seq) {
        object[name] = value.clone();
    }
    let mut inputs = vec![
        json!(null),
        json!(false),
        json!(""),
        json!(-1),
        json!(1.5),
        json!([]),
        json!({}),
        json!([null]),
        json!({"extra":[4]}),
        object.clone(),
        json!(seq),
    ];
    let mut extra = object.clone();
    extra["alias"] = json!(["extra", {}]);
    extra["unknown"] = json!("foo");
    inputs.push(extra);
    let mut long = seq.clone();
    long.push(json!("extra"));
    inputs.push(json!(long));
    for (i, &name) in names.iter().enumerate() {
        let mut missing = object.clone();
        missing.as_object_mut().unwrap().remove(name);
        inputs.push(missing.clone());
        missing[&format!("alias_{name}")] = seq[i].clone();
        inputs.push(missing);
        inputs.push(json!(seq[..i]));
        for v in [
            json!(null),
            json!(-3),
            json!(7),
            json!("foo"),
            json!(""),
            json!([]),
            json!({}),
            json!(false),
        ] {
            let mut other = object.clone();
            other[name] = v.clone();
            inputs.push(other);
            let mut list = seq.clone();
            list[i] = v.clone();
            inputs.push(json!(list));
            inputs.push(json!({(name):v}));
        }
    }
    let mut accepted = 0;
    let mut failures = 0;
    for input in &inputs {
        let old = serde_json::from_value::<C::Params>(input.clone());
        let new = C::read_params(input.clone());
        accepted += usize::from(old.is_ok());
        let show = |r: Result<C::Params, serde_json::Error>| {
            r.map(|p| format!("{p:?}")).map_err(|e| e.to_string())
        };
        let (old, new) = (show(old), show(new));
        if old != new {
            if failures < 5 {
                eprintln!("{}: {input}: {old:?} vs {new:?}", C::ID);
            }
            failures += 1;
        }
    }
    println!("{} cases={} accepted={}", C::ID, inputs.len(), accepted);
    if accepted == 0 || failures > 0 {
        eprintln!("{} invalid test or mismatch count={failures}", C::ID);
    }
    failures + usize::from(accepted == 0)
}

fn main() {
    let mut failures = 0;
    failures += check::<bae_model::commands::CreatePrim>(&["path", "prim_type", "index"]);
    failures += check::<bae_model::commands::CreateTextAnimator>(&["layer", "name"]);
    failures += check::<bae_model::commands::DeletePrim>(&["path"]);
    failures += check::<bae_model::commands::MovePrim>(&["from", "to", "index"]);
    failures += check::<bae_model::commands::RenamePrim>(&["path", "name"]);
    failures += check::<bae_model::commands::SetAttr>(&["path", "attr", "value"]);
    failures += check::<bae_model::commands::ClearAttr>(&["path", "attr"]);
    failures += check::<bae_model::commands::SetKey>(&["path", "attr", "time", "keyframe"]);
    failures += check::<bae_model::commands::RemoveKey>(&["path", "attr", "time"]);
    failures += check::<bae_model::commands::SetExpression>(&["path", "attr", "source", "enabled"]);
    failures += check::<bae_model::commands::SetReferences>(&["path", "references"]);
    failures += check::<bae_model::commands::CreateSublayer>(&["id", "index"]);
    failures += check::<bae_model::commands::SetEditTarget>(&["id"]);
    failures += check::<bae_model::commands::MoveOpinions>(&["path", "attr", "from", "to", "keep"]);
    failures += check::<bae_model::commands::MoveOpinionsUp>(&["moves"]);
    failures += check::<bae_model::commands::FlattenSublayer>(&["from", "into", "keep"]);
    failures += check::<bae_model::commands::SetAssetFile>(&["path", "file"]);
    failures += check::<bae_motion::comp::SetCompSettings>(&[
        "comp",
        "name",
        "width",
        "height",
        "anchor",
        "pixel_aspect",
        "fps",
        "drop_frame",
        "resolution",
        "start_timecode",
        "duration",
        "bg_color",
        "shutter_angle",
        "shutter_phase",
        "samples_per_frame",
        "adaptive_sample_limit",
        "preserve_frame_rate",
        "preserve_resolution",
        "renderer",
    ]);
    failures += check::<bae_motion::comp::SetWorkArea>(&["comp", "start", "end"]);
    failures += check::<bae_motion::comp::CreateFolder>(&["items", "name", "parent", "label"]);
    assert_eq!(failures, 0);
}
