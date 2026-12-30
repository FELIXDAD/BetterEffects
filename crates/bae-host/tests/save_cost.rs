// Generated scene adapted from the #3296 benchmark (e28a426896a).
use bae_model::{AuthorId, CommandRegistry, Project, Time, Value, WriteJob};
use serde_json::json;
use std::{fs, path::PathBuf, time::Instant};

#[test]
fn save_cost() {
    let dir = PathBuf::from(std::env::var_os("FEEDBACK_DIR").unwrap());
    fs::create_dir_all(&dir).unwrap();
    let mut reg = CommandRegistry::with_builtins();
    bae_motion::register_commands(&mut reg);
    let author = AuthorId::new("user:benchmark").unwrap();
    let mut p = Project::new();
    let run = |project: &mut Project, id: &str, data| {
        reg.execute(&mut project.stage, &author, id, data)
            .unwrap()
            .output
    };
    // A real 2x2 BGR bitmap per footage item. No source footage required.
    let mut bmp = vec![0_u8; 70];
    bmp[..2].copy_from_slice(b"BM");
    for (at, v) in [
        (2, 70),
        (10, 54),
        (14, 40),
        (18, 2),
        (22, 2),
        (26, 1),
        (28, 24),
        (34, 16),
    ] {
        bmp[at] = v;
    }
    let files: Vec<_> = (0..300)
        .map(|i| {
            let file = dir.join(format!("Footage{i:03}.bmp"));
            bmp[54] = i as u8;
            fs::write(&file, &bmp).unwrap();
            json!({"path": file, "attrs": {
                "width": Value::Int(2), "height": Value::Int(2), "has_video": Value::Bool(true),
                "kind": Value::Enum("footage".to_owned())
            }})
        })
        .collect();
    let items = run(&mut p, "item.import", json!({"files": files}))["items"].clone();
    assert_eq!(items.as_array().unwrap().len(), 300);
    let keys: Vec<_> = (0..30)
        .map(|frame| {
            json!({
                "offset": Time::from_seconds(f64::from(frame) / 25.0),
                "keyframe": {"value": Value::Float(f64::from(frame))}
            })
        })
        .collect();
    let mut first = None;
    for shot in 0..51_usize {
        let comp = run(
            &mut p,
            "comp.create",
            json!({
                "name": format!("Scene{shot:02}"), "width": 320, "height": 180, "fps": 25
            }),
        )["path"]
            .clone();
        let layers: Vec<_> = (0..100_usize)
            .map(|i| {
                json!({
                    "name": format!("Layer{i:02}"), "comp": comp, "kind": "footage",
                    "source": items[(shot * 100 + i) % 300]
                })
            })
            .collect();
        let paths = run(&mut p, "layer.create_many", json!({"layers": layers}))["paths"].clone();
        let paths = paths.as_array().unwrap();
        assert_eq!(paths.len(), 100);
        first.get_or_insert_with(|| paths[0].clone());
        let batch: Vec<_> = paths
            .iter()
            .map(|path| {
                json!({
                    "path": path, "attr": "transform:rotation", "time": Time::ZERO, "keys": keys
                })
            })
            .collect();
        run(&mut p, "key.paste_many", json!({"items": batch}));
    }
    let edit = |p: &mut Project, value| {
        run(
            p,
            "attr.set",
            json!({"path": first, "attr": "transform:opacity","value": Value::Float(value)}),
        );
    };
    let mark =
        |name: &str, start: Instant| eprintln!("SAVE {name} {} us", start.elapsed().as_micros());
    let file = dir.join("Scene.bae");
    let start = Instant::now();
    p.save_as(&file).unwrap();
    mark("BAE initial", start);
    edit(&mut p, 70.0);
    eprintln!("SAVE BAE changed");
    let start = Instant::now();
    let data = p.contents();
    mark("snapshot", start);
    let worker = Instant::now();
    let result = std::thread::spawn(move || data.write(&file, WriteJob::default()).unwrap())
        .join()
        .unwrap();
    mark("worker", worker);
    let apply = Instant::now();
    p.saved(&result);
    p.settle(result);
    mark("apply", apply);
    let mut source = None;
    for (label, v) in [("AEP initial", 60.0), ("AEP changed", 55.0)] {
        edit(&mut p, v);
        eprintln!("SAVE {label}");
        let ae = dir.join("Scene.aep");
        let start = Instant::now();
        let stage = p.stage.reading_copy();
        let base = p.base_dir().map(std::path::Path::to_owned);
        mark("snapshot", start);
        let worker = Instant::now();
        let (saved, notes) = std::thread::spawn(move || {
            let what = bae_host::aep::Saving {
                stage: &stage,
                base_dir: base.as_deref(),
                view: None,
            };
            bae_host::aep::write_aep(what, source.as_ref(), false, &ae).unwrap()
        })
        .join()
        .unwrap();
        mark("worker", worker);
        source = Some(saved);
        eprintln!("SAVE notes: {}", notes.len());
    }
    for file in ["Scene.aep", "Scene.bae"] {
        eprintln!(
            "SAVE {file} {} bytes",
            std::fs::metadata(dir.join(file)).unwrap().len()
        );
    }
}
