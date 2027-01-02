use bae_model::{AuthorId, CommandRegistry, Keyframe, PrimPath, Stage, Sublayer, Time, Value};
use serde_json::json;
use std::collections::BTreeMap;
use std::hint::black_box;
use std::time::Instant;

fn main() {
    let debug = cfg!(debug_assertions);
    let mut registry = CommandRegistry::with_builtins();
    bae_motion::register_commands(&mut registry);
    let mut stage = Stage::new();
    let mut run = |cmd, args| {
        registry
            .execute(&mut stage, &AuthorId::system(), cmd, args)
            .unwrap()
            .output
    };
    let comp = run("comp.create", json!({"width":1920,"height":1080,"fps":30}));
    let layer = run("layer.create", json!({"kind":"solid","comp":comp["path"]}));
    let path = PrimPath::new(layer["path"].as_str().unwrap()).unwrap();
    let attr = "transform:rotation";
    run(
        "attr.set_animated",
        json!({"path":path,"attr":attr,"animated":true,"time":Time(0)}),
    );
    let n: i64 = if debug { 12 } else { 512 };
    let params = |i: i64| json!({"path":path,"attr":attr,"time":Time(i % n * 23520000),"value":Value::Float(i as f64)});
    for i in 0..n {
        run("attr.set_at", params(i));
    }
    let loops = if debug { 12 } else { 2000 };
    let t = Instant::now();
    for i in n..n + loops {
        run("attr.set_at", params(i));
    }
    println!("edit {}", t.elapsed().as_nanos() / loops as u128);
    let doc = stage.sublayer(stage.edit_target()).unwrap();
    assert_eq!(doc.attr(&path, attr).unwrap().keyframes.len(), n as usize);
    let snap = doc.export_snapshot().unwrap();
    let repeats = if debug { 1 } else { 40 };
    let t = Instant::now();
    for _ in 0..repeats {
        let open = Sublayer::from_snapshot(doc.id().clone(), black_box(&snap)).unwrap();
        assert_eq!(open.attr(&path, attr).unwrap().keyframes.len(), n as usize);
        black_box(open);
    }
    println!("restore {}", t.elapsed().as_nanos() / repeats);
    let keys: BTreeMap<_, _> = (0..n)
        .map(|i| {
            let mut key = Keyframe::linear(Value::Vec3([i as f64, (i % 7) as f64, 0.0]));
            key.flags.roving = i > 0 && i < n - 1;
            (Time(i * 23520000), key)
        })
        .collect();
    let repeats = if debug { 1 } else { 220 };
    let t = Instant::now();
    for _ in 0..repeats {
        let roved = bae_anim::edit::rove(black_box(&keys));
        assert_eq!(roved.len(), keys.len());
        black_box(roved);
    }
    println!("rove {}", t.elapsed().as_nanos() / repeats);
    let repeats = if debug { 1 } else { 4000 };
    let t = Instant::now();
    for _ in 0..repeats {
        let existing = black_box(&keys)
            .range(Time(0)..Time((n - 1) * 23520000))
            .map(|(&time, k)| (time, k.clone()));
        let copied: BTreeMap<_, _> = existing.collect();
        black_box(copied);
    }
    println!("paste_range {}", t.elapsed().as_nanos() / repeats);
}
