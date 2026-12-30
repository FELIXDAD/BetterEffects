use bae_model::{AuthorId, CommandRegistry, Project, Time, Value};
use serde_json::json;
use std::{fs, path::PathBuf};

#[test]
fn feedback_scene() {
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
    let keys: Vec<_> = (0..100)
        .map(|frame| {
            json!({
                "offset": Time::from_seconds(f64::from(frame) / 25.0),
                "keyframe": {"value": Value::Float(f64::from(frame))}
            })
        })
        .collect();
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
    p.save_as(&dir.join("Scene.bae")).unwrap();
    bae_host::aep::save_ae(&p, &mut None, &dir.join("Scene.aep")).unwrap();
}
