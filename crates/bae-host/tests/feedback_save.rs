use bae_model::{AuthorId, CommandRegistry, Project, Time, Value, WriteJob};
use serde_json::json;
use std::{fs, path::PathBuf, time::Instant};

#[test]
fn feedback_save() {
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
                "kind": Value::String("footage".to_owned())
            }})
        })
        .collect();
    let items = run(&mut p, "item.import", json!({"files": files}))["items"].clone();
    assert_eq!(items.as_array().unwrap().len(), 300);
    let keys: Vec<_> = (0..100)
        .map(|frame| {
            json!({
                "offset": Time::from_seconds(f64::from(frame) / 25.0),
                "keyframe": {"value": Value::Float(f64::from(frame))}
            })
        })
        .collect();
    let mut first = None;
    for shot in 0..30_usize {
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
    let mark = |name: &str, start: Instant| eprintln!("SAVE {name}: {:?}", start.elapsed());
    let file = dir.join("Scene.bae");
    let start = Instant::now();
    p.save_as(&file).unwrap();
    mark("BAE initial write", start);
    edit(&mut p, 70.0);
    for (what, path) in [
        ("BAE", file),
        ("Save As", dir.join("As.bae")),
        ("Auto", dir.join("Auto.bae")),
    ] {
        let start = Instant::now();
        let mut data = p.contents();
        if what == "Auto" {
            data = data.with_files_of(None);
        }
        let shown = (what == "Save As").then(|| p.stage.reading_copy());
        mark(&format!("{what} prepare"), start);
        let start = Instant::now();
        let result = std::thread::spawn(move || {
            drop(shown);
            data.write(&path, WriteJob::default()).unwrap()
        })
        .join()
        .unwrap();
        mark(&format!("{what} worker write"), start);
        if what == "BAE" {
            let start = Instant::now();
            p.saved(&result);
            p.settle(result);
            mark("BAE apply", start);
        }
    }
    let start = Instant::now();
    let reader = p.stage.snapshot_reader();
    mark("pin stage", start);
    drop(reader);
    let mut source = None;
    let ae = dir.join("Scene.aep");
    for (label, v) in [("AEP Save As", 60.0), ("AEP save", 55.0)] {
        edit(&mut p, v);
        let start = Instant::now();
        let notes = bae_host::aep::save_ae(&p, &mut source, &ae).unwrap();
        mark(label, start);
        eprintln!("SAVE notes: {notes:?}");
    }
}
