//! An old history for testing the official desktop's close-time cleanup.
use bae_model::{AuthorId, CommandRegistry, Project, SublayerId, Value};
use bae_sync::{History, HistoryRetention, Line, history::compact_file};
use serde_json::json;
use std::path::PathBuf;

#[test]
fn prepare_history() {
    let path = PathBuf::from(std::env::var_os("FIXTURE").unwrap());
    assert!(!path.exists());
    let mut project = Project::new();
    let mut history = History::new();
    let commands = CommandRegistry::with_builtins();
    let who = AuthorId::system();
    let root = SublayerId::root();
    let timestamp: i64 = 1_767_225_600;
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    let mut edit = |name, args, index: i64| {
        project
            .stage
            .sublayer(&root)
            .unwrap()
            .doc()
            .set_next_commit_timestamp(timestamp + index);
        commands
            .execute(&mut project.stage, &who, name, args)
            .unwrap();
    };
    edit(
        "prim.create",
        json!({"path":"/Effect","prim_type":"Effect"}),
        0,
    );
    for i in 1..=12 {
        let data: Vec<u8> = (0..65536)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                state as u8
            })
            .collect();
        edit(
            "attr.set",
            json!({"path":"/Effect","attr":"state","value":Value::Bytes(data.into())}),
            i,
        );
    }
    history
        .create_checkpoint(&Line::Main, &project.stage, &who, "KeepMe", "")
        .unwrap();
    history.set_retention(&who, HistoryRetention::Hour).unwrap();
    project.save_as(&path).unwrap();
    history.save(&path).unwrap();
    let copy = path.with_file_name("control.bae");
    std::fs::copy(&path, &copy).unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    assert!(compact_file(&copy, now as i64).unwrap());
    assert!(copy.metadata().unwrap().len() < path.metadata().unwrap().len());
    println!(
        "original {} control {}",
        path.metadata().unwrap().len(),
        copy.metadata().unwrap().len()
    );
}
