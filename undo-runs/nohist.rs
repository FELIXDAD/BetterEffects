//! Not kept: writes a project without its history, and measures what that gives.
//! `nohist write <in> <out>` | `nohist measure <folder>`
use bae_model::{AuthorId, CommandRegistry, Project, WriteJob};
use bae_package::{PackSource, open_project, save_without_history};
use serde_json::json;
use std::path::Path;
use std::time::Instant;

fn write(from: &Path, to: &Path) {
    let opened = open_project(from).unwrap();
    let report = save_without_history(&PackSource::project(&opened.project), to, WriteJob::default()).unwrap();
    println!("written {} far {} says {}", to.display(), report.far_footage, report.says_folders.len());
}

/// 400 layers edited over and over by two people, a fifth of them deleted.
fn worked_on(edits: usize) -> Project {
    let reg = CommandRegistry::with_builtins();
    let who = [AuthorId::new("user:ann").unwrap(), AuthorId::new("user:ben").unwrap()];
    let mut project = Project::new();
    let run = |project: &mut Project, i: usize, id: &str, p| drop(reg.execute(&mut project.stage, &who[i % 2], id, p).unwrap());
    run(&mut project, 0, "prim.create", json!({"path": "/Film", "prim_type": "Comp"}));
    for i in 0..500 {
        run(&mut project, i, "prim.create", json!({"path": format!("/Film/l{i}"), "prim_type": "Layer"}));
    }
    for i in 0..edits {
        let value = json!({"type": "float", "value": (i * 37 % 1000) as f64 / 7.0});
        let path = format!("/Film/l{}", i * 13 % 500);
        if i % 5 == 0 {
            let frame = (i * 7 % 50) as i64 * 705_600_000 / 25;
            run(&mut project, i, "key.set", json!({"path": path, "attr": "transform:opacity", "time": frame, "keyframe": {"value": value}}));
        } else {
            run(&mut project, i, "attr.set", json!({"path": path, "attr": "transform:rotation", "value": value}));
        }
    }
    for i in (0..500).step_by(5) {
        run(&mut project, i, "prim.delete", json!({"path": format!("/Film/l{i}")}));
    }
    project
}

fn middle(mut ms: Vec<f64>) -> f64 {
    ms.sort_by(f64::total_cmp);
    ms[ms.len() / 2]
}

/// A project of somebody's: saved as ever and without its history, as a .bae and as a .baez.
fn real(from: &Path, dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    let mib = |f: &Path| std::fs::metadata(f).unwrap().len() as f64 / 1048576.0;
    for kind in ["bae", "baez"] {
        let (ever, clean) = (dir.join(format!("ever.{kind}")), dir.join(format!("clean.{kind}")));
        let mut opened = open_project(from).unwrap();
        let t = Instant::now();
        let left = bae_package::embed::save_as(&mut opened.project, &ever).unwrap();
        println!("REAL .{kind} saved as ever in {:.2} s, footage missing {}", t.elapsed().as_secs_f64(), left.missing.len());
        let t = Instant::now();
        write(from, &clean);
        println!("REAL .{kind} written without its history, reading it included, in {:.2} s", t.elapsed().as_secs_f64());
        let (mut a, mut b) = (Vec::new(), Vec::new());
        let mut prims = Vec::new();
        for _ in 0..7 {
            for (file, ms) in [(&ever, &mut a), (&clean, &mut b)] {
                let t = Instant::now();
                let there = Project::open(file).unwrap();
                ms.push(t.elapsed().as_secs_f64() * 1e3);
                prims.push(there.stage.traverse().len());
            }
        }
        prims.dedup();
        println!("REAL .{kind}: {:.1} MiB -> {:.1} MiB; opens in {:.0} ms -> {:.0} ms; prims {prims:?}", mib(&ever), mib(&clean), middle(a), middle(b));
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args[0] == "write" {
        return write(args[1].as_ref(), args[2].as_ref());
    }
    if args[0] == "real" {
        return real(args[1].as_ref(), args[2].as_ref());
    }
    let dir = Path::new(&args[1]);
    std::fs::create_dir_all(dir).unwrap();
    for edits in [2_000, 20_000, 100_000] {
        let (film, clean) = (dir.join(format!("{edits}.bae")), dir.join(format!("{edits}-clean.bae")));
        let mut project = worked_on(edits);
        project.save_as(&film).unwrap();
        drop(project);
        let t = Instant::now();
        write(&film, &clean);
        let took = t.elapsed().as_secs_f64() * 1e3;
        let (mut a, mut b) = (Vec::new(), Vec::new());
        for _ in 0..7 {
            for (file, ms) in [(&film, &mut a), (&clean, &mut b)] {
                let t = Instant::now();
                let opened = Project::open(file).unwrap();
                ms.push(t.elapsed().as_secs_f64() * 1e3);
                assert_eq!(opened.stage.traverse().len(), 401);
            }
        }
        let size = |f: &Path| std::fs::metadata(f).unwrap().len() as f64 / 1024.0;
        println!("NOHIST {edits} edits: {:.0} KiB -> {:.0} KiB; opens in {:.1} ms -> {:.1} ms; writing it {took:.0} ms",
            size(&film), size(&clean), middle(a), middle(b));
    }
}
