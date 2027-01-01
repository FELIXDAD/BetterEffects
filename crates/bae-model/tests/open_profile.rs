use bae_model::{AuthorId, CommandRegistry, PrimPath, Project, SublayerId};
use serde_json::json;
use std::time::Instant;

fn memory(phase: &str) {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let kv: Vec<_> = status
        .lines()
        .filter(|l| l.starts_with("VmRSS:") || l.starts_with("VmHWM:"))
        .collect();
    eprintln!("PROFILE {phase} {}", kv.join(" "));
}

#[test]
#[ignore = "one release process per open"]
fn open_and_edit() {
    let seed = std::env::var_os("SEED").unwrap();
    let registry = CommandRegistry::with_builtins();
    let author = AuthorId::new("user:artist").unwrap();
    let args = json!({"path":"/Log","prim_type":"Effect"});
    memory("start");
    let timer = Instant::now();
    let mut project = Project::open(seed).unwrap();
    let open_us = timer.elapsed().as_micros();
    memory("opened");
    let timer = Instant::now();
    project.stage.set_edit_target(&SublayerId::root()).unwrap();
    registry
        .execute(&mut project.stage, &author, "prim.create", args)
        .unwrap();
    let edit_us = timer.elapsed().as_micros();
    memory("first_edit");
    let nodes = project
        .stage
        .sublayers()
        .map(|l| l.paths().count())
        .sum::<usize>();
    assert_eq!(
        nodes,
        std::env::var("NODES").unwrap().parse::<usize>().unwrap() + 1
    );
    assert!(
        project
            .stage
            .prim(&PrimPath::new("/Log").unwrap())
            .is_some()
    );
    eprintln!("PROFILE open_us={open_us} first_edit_us={edit_us} nodes={nodes}");
}
