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
    let file = dir.join("Scene.bae");
    p.save_as(&file).unwrap();
    edit(&mut p, 70.0);
    let status = |key: &str| {
        let s = fs::read_to_string("/proc/self/status").unwrap();
        s.lines()
            .find(|line| line.starts_with(key))
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse::<usize>()
            .unwrap()
    };
    fs::write("/proc/self/clear_refs", "5").unwrap();
    let before = status("VmRSS:");
    let keep = std::env::var("KEEP").unwrap();
    let start = Instant::now();
    let data = p.contents();
    let data = if keep == "yes" { data.pinned() } else { data };
    let snapshot = start.elapsed().as_micros();
    let handle = std::thread::spawn(move || data.write(&file, WriteJob::default()).unwrap());
    let mut count = 0;
    let mut longest = 0;
    while !handle.is_finished() {
        let t = Instant::now();
        edit(&mut p, 40.0 + f64::from(count % 40));
        longest = longest.max(t.elapsed().as_micros());
        count += 1;
        std::thread::sleep(std::time::Duration::from_millis(16));
    }
    let result = handle.join().unwrap();
    let elapsed = start.elapsed().as_millis();
    p.saved(&result);
    p.settle(result);
    let peak = status("VmHWM:");
    eprintln!(
        "SAVE pinned={keep} snapshot_us={snapshot} elapsed_ms={elapsed} edits={count} longest_edit_us={longest} before_KiB={before} peak_KiB={peak}"
    );
    assert!(count > 1);
}
