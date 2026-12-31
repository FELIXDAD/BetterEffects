use bae_model::{
    AuthorId, Command, CommandRegistry, Project, Stage, Value,
    commands::{SetAttr, SetAttrParams},
};
use bae_sync::{DocKey, DocSet};
use serde_json::json;
use std::time::Instant;

fn root() -> DocKey {
    DocKey::sublayer(&bae_model::SublayerId::root())
}
fn set(s: &mut Stage, who: &AuthorId, path: &str, attr: &str, value: Value) {
    s.transact(who, "edit", |tx| {
        SetAttr.run(
            tx,
            SetAttrParams {
                path: path.parse().unwrap(),
                attr: attr.into(),
                value,
            },
        )
    })
    .unwrap();
}
fn noise(mib: usize) -> Vec<u8> {
    let mut v = vec![0; mib << 20];
    let mut x = 197u64;
    for part in v.chunks_exact_mut(8) {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        part.copy_from_slice(&x.to_le_bytes());
    }
    v
}

fn make(f: &std::path::Path) {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
        + 120;
    let author = AuthorId::system();
    for size in [4] {
        let mut h = bae_sync::History::new();
        let mut p = Project::new();
        let path = "/Effect";
        CommandRegistry::with_builtins()
            .execute(
                &mut p.stage,
                &author,
                "prim.create",
                json!({"path":path,"prim_type":"Effect"}),
            )
            .unwrap();
        let mut state = noise(size);
        state.truncate(3400000);
        let count = 60;
        let doc = p.stage.document(&root()).unwrap();
        doc.set_change_merge_interval(0);
        for i in 0..count {
            doc.set_next_commit_timestamp(t + (i + 1) * 28800 / count);
            state[i as usize * 41089] ^= 1;
            set(
                &mut p.stage,
                &author,
                path,
                "state",
                Value::Bytes(state.clone().into()),
            );
            p.stage.clear_undo();
            {
                h.create_checkpoint(
                    &bae_sync::Line::Main,
                    &p.stage,
                    &author,
                    &format!("State {i}"),
                    "",
                )
                .unwrap();
            }
        }

        h.set_retention(&author, bae_sync::HistoryRetention::Hour)
            .unwrap();
        p.save_as(f).unwrap();
        h.save(f).unwrap();
        eprintln!(
            "MADE {} 60 checkpoints now={}",
            f.metadata().unwrap().len(),
            t + 28800
        );
    }
}
fn main() {
    let mode = std::env::args().nth(1).unwrap();
    let path = std::path::Path::new("Film.bae");
    if mode == "make" {
        return make(path);
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
        + 31000;
    let start = Instant::now();
    if mode == "cut" {
        assert!(bae_sync::history::compact_file(path, now).unwrap());
        eprintln!(
            "CUT bytes={} time={:?}",
            path.metadata().unwrap().len(),
            start.elapsed()
        );
        let project = Project::open(path).unwrap();
        let h = bae_sync::History::load(path).unwrap();
        let cps = h.checkpoints(&bae_sync::Line::Main);
        assert_eq!(cps.len(), 60);
        for cp in &cps {
            assert!(
                h.view(&project.stage, &cp.id)
                    .unwrap()
                    .stage()
                    .has_prim(&"/Effect".parse().unwrap())
            );
        }
        eprintln!("VERIFIED {} checkpoints", cps.len());
        return;
    }
    let mut p = Project::open(path).unwrap();
    eprintln!("OPEN {mode} {:?}", start.elapsed());
    for i in 0..3 {
        set(
            &mut p.stage,
            &AuthorId::system(),
            "/Effect",
            "opacity",
            Value::Int(i),
        );
        let save = Instant::now();
        p.save().unwrap();
        let cost = save.elapsed();
        let timer = Instant::now();
        if mode == "again" {
            assert!(
                !bae_sync::history::compact_on_save(path, now + i, bae_sync::history::HUB_BASELINE)
                    .unwrap()
                    .written
            );
        }
        eprintln!("SAVE {mode} base={cost:?} extra={:?}", timer.elapsed());
    }
}
