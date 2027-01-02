use bae_model::{
    AuthorId, CommandRegistry, Keyframe, PrimPath, Project, Stage, SublayerId, Time, Value,
    export_flattened_json, export_sublayer_json,
};
use serde_json::json;
use std::{fs, path::Path, time::Instant};

fn create(reg: &CommandRegistry, s: &mut Stage, who: &AuthorId, count: usize) {
    reg.execute(
        s,
        who,
        "prim.create",
        json!({"path":"/c","prim_type":"Comp"}),
    )
    .unwrap();
    let make = reg.get("prim.create").unwrap().clone();
    let set = reg.get("attr.set").unwrap().clone();
    s.transact(who,"Layers",|tx| {
        for i in 0..count {
            let path=format!("/c/l{i}");
            make.run_json(tx,json!({"path":path,"prim_type":"Layer"}))?;
            for a in 0..12 {
                set.run_json(tx,json!({"path":path,"attr":format!("a{a}"),"value":Value::Float((i*a) as f64 + 0.5)}))?;
            }
        }
        Ok::<_,bae_model::CommandError>(())
    }).unwrap();
    s.clear_undo();
}
fn set(reg: &CommandRegistry, s: &mut Stage, who: &AuthorId, path: &str, attr: &str, v: f64) {
    reg.execute(
        s,
        who,
        "attr.set",
        json!({"path":path,"attr":attr,"value":Value::Float(v)}),
    )
    .unwrap();
}
fn dump(s: &Stage) {
    let parts: Vec<_> = s
        .layer_stack()
        .iter()
        .map(|id| export_sublayer_json(s, id).unwrap())
        .collect();
    println!(
        "{}",
        json!({"flattened":export_flattened_json(s),"parts":parts})
    );
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let mode = args[1].as_str();
    if mode == "pair" {
        two_machines(&args[2]);
        return;
    }
    let file = Path::new(&args[2]);
    let user = AuthorId::new("user:editor").unwrap();
    let agent = AuthorId::new("agent:editor").unwrap();
    let id = SublayerId::new("agent/editor").unwrap();
    let reg = CommandRegistry::with_builtins();
    match mode {
        "make" | "save" | "drag" => {
            let mut s = Stage::new();
            create(
                &reg,
                &mut s,
                &user,
                match mode {
                    "make" => 4,
                    "save" => 4000,
                    _ => 1000,
                },
            );
            let has_agent = args[3] == "yes";
            if has_agent {
                s.create_sublayer(id.clone(), 0).unwrap();
                s.set_edit_target(&id).unwrap();
                for i in 0..if mode == "make" { 3 } else { 200 } {
                    set(&reg, &mut s, &agent, &format!("/c/l{i}"), "a3", 9.);
                }
                if mode == "make" {
                    reg.execute(&mut s,&agent,"key.set",json!({"path":"/c/l1","attr":"a4","time":Time(100),"keyframe":Keyframe::linear(Value::Float(22.))})).unwrap();
                    reg.execute(
                        &mut s,
                        &agent,
                        "attr.set_expression",
                        json!({"path":"/c/l2","attr":"a1","source":"time*10"}),
                    )
                    .unwrap();
                    s.undo(&agent).unwrap();
                    s.redo(&agent).unwrap();
                }
                s.set_edit_target(&SublayerId::root()).unwrap();
            }
            if mode == "make" {
                reg.execute(&mut s, &user, "prim.delete", json!({"path":"/c/l3"}))
                    .unwrap();
                s.undo(&user).unwrap();
                dump(&s);
            }
            if mode == "drag" {
                let t = Instant::now();
                for n in 0..2000 {
                    set(&reg, &mut s, &user, "/c/l500", "a1", n as f64);
                }
                let drag = t.elapsed().as_nanos() as f64 / 2000.;
                let t = Instant::now();
                for _ in 0..100 {
                    s.undo(&user).unwrap();
                }
                let undo = t.elapsed().as_nanos();
                assert_eq!(
                    s.prim(&PrimPath::new("/c/l500").unwrap())
                        .unwrap()
                        .value("a1"),
                    Some(&Value::Float(1899.))
                );
                println!("DRAG ns/step {drag} UNDO100 ns {undo} agent {has_agent}");
            }
            Project::from_stage(s).save_as(file).unwrap();
            if mode != "make" {
                println!("BYTES {}", fs::metadata(file).unwrap().len());
            }
        }
        "open" => {
            let start = Instant::now();
            let project = Project::open(file).unwrap();
            let elapsed = start.elapsed().as_micros();
            assert_eq!(
                project.stage.children(&PrimPath::new("/c").unwrap()).len(),
                4000
            );
            let proc = fs::read_to_string("/proc/self/status").unwrap();
            for entry in proc
                .lines()
                .filter(|l| l.starts_with("VmRSS:") || l.starts_with("VmHWM:"))
            {
                println!("{entry}");
            }
            println!("OPEN us {elapsed}");
            std::hint::black_box(project);
        }
        "read" => {
            let mut project = Project::open(file).unwrap();
            dump(&project.stage);
            if let Some(copy) = args.get(3) {
                project.save_as(copy).unwrap();
            }
            // Hold this version open while the other reader checks the very same file.
            use std::io::Write;
            std::io::stdout().flush().unwrap();
            let mut line = String::new();
            std::io::stdin().read_line(&mut line).unwrap();
        }
        _ => panic!(),
    }
}
fn two_machines(side: &str) {
    let id = SublayerId::root();
    let mut s = Stage::new();

    let reg = CommandRegistry::with_builtins();
    let who = AuthorId::new(&format!("user:{side}")).unwrap();
    let attr = |s: &Stage, k: &str| {
        s.prim(&PrimPath::new("/c/l0").unwrap())
            .unwrap()
            .value(k)
            .and_then(|v| v.as_f64())
            .unwrap()
    };
    let send = |s: &Stage, step: &str| {
        let data = s.sublayer(&id).unwrap().export_snapshot().unwrap();
        fs::write("sending", data).unwrap();
        fs::rename("sending", step).unwrap();
        println!("{side} {step} {} {}", attr(s, "a1"), attr(s, "a2"));
    };
    let get = |s: &mut Stage, step: &str| {
        let start = Instant::now();
        while !Path::new(step).exists() {
            assert!(start.elapsed().as_secs() < 240, "missing {step}");
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        let bytes = fs::read(step).unwrap();
        s.import_updates(&id, &bytes).unwrap();
    };
    if side == "a" {
        create(&reg, &mut s, &who, 1);
        let set = reg.get("attr.set").unwrap();
        s.transact(&who, "both", |tx| {
            for k in ["a1", "a2"] {
                set.run_json(
                    tx,
                    json!({"path":"/c/l0","attr":k,"value":Value::Float(2.)}),
                )?;
            }
            Ok::<_, bae_model::CommandError>(())
        })
        .unwrap();
        send(&s, "a1.loro");
        get(&mut s, "b1.loro");
        assert_eq!(attr(&s, "a1"), 3.);
        let e = s.undo(&who).unwrap();
        assert!(!e.notes.is_empty());
        assert_eq!((attr(&s, "a1"), attr(&s, "a2")), (3., 0.5));
        send(&s, "a2.loro");
        get(&mut s, "b2.loro");
        assert_eq!((attr(&s, "a1"), attr(&s, "a2")), (2., 0.5));
        s.redo(&who).unwrap();
        assert_eq!((attr(&s, "a1"), attr(&s, "a2")), (2., 2.));
        send(&s, "a3.loro");
        get(&mut s, "b3.loro");
    } else {
        get(&mut s, "a1.loro");
        set(&reg, &mut s, &who, "/c/l0", "a1", 3.);
        send(&s, "b1.loro");
        get(&mut s, "a2.loro");
        assert_eq!((attr(&s, "a1"), attr(&s, "a2")), (3., 0.5));
        s.undo(&who).unwrap();
        assert_eq!((attr(&s, "a1"), attr(&s, "a2")), (2., 0.5));
        send(&s, "b2.loro");
        get(&mut s, "a3.loro");
        s.redo(&who).unwrap();
        send(&s, "b3.loro");
    }
    assert_eq!((attr(&s, "a1"), attr(&s, "a2")), (3., 2.));
    println!("TWO-PEER {side} PASS");
}
