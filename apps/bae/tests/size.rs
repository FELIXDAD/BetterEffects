//! Size reports can be shared without the project.
use std::process::Command;

use bae_model::{AuthorId, CommandRegistry, Keyframe, Project, Value};
use serde_json::{Value as Json, json};

#[test]
fn size_of_an_ae_project_discloses_only_counts_and_sizes() {
    fn chunk(tag: &[u8; 4], bytes: &[u8]) -> Vec<u8> {
        let mut chunk = tag.to_vec();
        chunk.extend((bytes.len() as u32).to_be_bytes());
        chunk.extend(bytes);
        if bytes.len() % 2 == 1 {
            chunk.push(0);
        }
        chunk
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("PrivateFile.aep");
    let mut layer = b"Layr".to_vec();
    layer.extend(chunk(b"sdat", b"Private"));
    layer.extend(chunk(b"pnta", &[0; 4]));
    let mut body = b"Egg!".to_vec();
    body.extend(chunk(b"LIST", &layer));
    let bytes = chunk(b"RIFX", &body);
    std::fs::write(&path, &bytes).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_bae"))
        .env("BAE_HOME", dir.path().join("prefs"))
        .arg("size")
        .arg(&path)
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    let r: Json = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(r["layers"], 1);
    assert_eq!(r["strokes"], 1);
    assert_eq!(r["effect_state_bytes"], 7);
    assert!(r.as_object().unwrap().values().all(Json::is_u64));
    for stream in [&out.stdout, &out.stderr] {
        assert!(!String::from_utf8_lossy(stream).contains("Private"));
    }
}

#[test]
fn size_reports_bytes_even_for_deleted_items_without_disclosing_the_project() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("PrivateFile.bae");
    let mut project = Project::new();
    let commands = CommandRegistry::with_builtins();
    let who = AuthorId::new("user:PrivateUser").unwrap();
    let mut run = |cmd, args| {
        commands
            .execute(&mut project.stage, &who, cmd, args)
            .unwrap();
    };
    let prim = "/PrivateLayer";
    run("prim.create", json!({"path":prim,"prim_type":"Effect"}));
    let state = |n| Value::Bytes(vec![42; n].into());
    for bytes in [3000, 1000] {
        run(
            "attr.set",
            json!({"path":prim,"attr":"state","value":state(bytes)}),
        );
    }
    for i in 1..=12 {
        run(
            "attr.set",
            json!({"path":prim,"attr":format!("PrivateAttr{i}"),
            "value":Value::String("PrivateText".repeat(i))}),
        );
    }
    let key = Keyframe::linear(Value::Float(10.));
    for time in 0..600 {
        run(
            "key.set",
            json!({"path":prim, "attr":"PrivateKeys","time":time,"keyframe":key}),
        );
    }
    run(
        "attr.set_expression",
        json!({"path":prim,"attr":"PrivateKeys","source":"value // PrivateExpression"}),
    );
    run("prim.create", json!({"path":"/Gone","prim_type":"Effect"}));
    run(
        "attr.set",
        json!({"path":"/Gone","attr":"state","value":state(500)}),
    );
    run("prim.delete", json!({"path":"/Gone"}));
    project.save_as(&path).unwrap();
    let before = std::fs::read(&path).unwrap();
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_bae"))
            .env("BAE_HOME", dir.path().join("prefs"))
            .env("BAE_LANG", "en")
            .arg("size")
            .arg(&path)
            .output()
            .unwrap()
    };
    let out = run();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(std::fs::read(&path).unwrap(), before);
    for stream in [&out.stdout, &out.stderr] {
        assert!(!String::from_utf8_lossy(stream).contains("Private"));
    }
    let r: Json = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(r["file_bytes"], before.len());
    let by_kind = &r["payload_bytes"];
    let len = |n| serde_json::to_vec(&state(n)).unwrap().len();
    assert_eq!(by_kind["effect_state"]["current_bytes"], len(1000));
    assert_eq!(
        by_kind["effect_state"]["history_bytes"],
        len(3000) + len(500)
    );
    assert_eq!(
        by_kind["keyframe"]["current_bytes"],
        600 * serde_json::to_vec(&key).unwrap().len()
    );
    assert_eq!(by_kind["keyframe"]["history_bytes"], 0);
    assert!(by_kind["expression"]["current_bytes"].as_u64().unwrap() > 0);
    let largest = r["largest"].as_array().unwrap();
    assert_eq!(largest.len(), 10);
    assert_eq!(largest[0]["kind"], "keyframe");
    assert_eq!(largest[1]["history_bytes"], len(3000));
    assert!(
        largest
            .iter()
            .all(|row| row.as_object().unwrap().len() == 3)
    );
    std::fs::write(&path, b"PrivateBroken").unwrap();
    let bad = run();
    assert!(!bad.status.success());
    assert!(bad.stdout.is_empty());
    assert!(!String::from_utf8_lossy(&bad.stderr).contains("Private"));
    assert_eq!(std::fs::read(&path).unwrap(), b"PrivateBroken");
}
