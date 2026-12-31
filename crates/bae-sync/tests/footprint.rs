use bae_model::{
    AuthorId, Command, CommandRegistry, Keyframe, PREVIEW, Project, Stage, UNDO_GROUP, UndoGroup,
    Value,
    commands::{SetAttr, SetAttrParams},
    loro::VersionVector,
};
use bae_sync::{ClientId, DocKey, DocSet, SessionConfig, SyncSession};
use serde_json::json;
use std::time::Instant;

fn root() -> DocKey {
    DocKey::sublayer(&bae_model::SublayerId::root())
}
fn count(s: &Stage) -> usize {
    s.document(&root()).unwrap().len_ops()
}
fn data(s: &Stage, since: &VersionVector) -> Vec<u8> {
    s.export_updates(&root(), since).unwrap()
}
fn merge(a: &mut Stage, b: &mut Stage) {
    b.import(&root(), &data(a, &b.version(&root()).unwrap()))
        .unwrap();
    a.import(&root(), &data(b, &a.version(&root()).unwrap()))
        .unwrap();
    assert_eq!(a.version(&root()), b.version(&root()));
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

#[test]
fn shift() {
    let cmd = CommandRegistry::with_builtins();
    let first = AuthorId::new("user:first").unwrap();
    let second = AuthorId::new("user:second").unwrap();
    let mut p = Project::new();
    let create = |s: &mut Stage, path: &str, t: &str| {
        cmd.execute(s, &first, "prim.create", json!({"path":path,"prim_type":t}))
            .unwrap();
    };
    create(&mut p.stage, "/Cut", "Comp");
    create(&mut p.stage, "/Cut/layers", "Folder");
    for i in 0..100 {
        create(&mut p.stage, &format!("/Cut/layers/L{i}"), "Layer");
    }
    for i in 0..10 {
        create(&mut p.stage, &format!("/Source{i}"), "Asset");
    }
    let mut b = Stage::new();
    b.import(&root(), &p.stage.export_snapshot(&root()).unwrap())
        .unwrap();

    let mut h = bae_sync::History::new();
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
        + 120;
    for hour in 0..8 {
        for kind in ["drag", "key", "text", "swap", "effect"] {
            for (index, (s, who)) in [(&mut p.stage, &first), (&mut b, &second)]
                .into_iter()
                .enumerate()
            {
                for i in hour * 60..(hour + 1) * 60usize {
                    s.document(&root())
                        .unwrap()
                        .set_next_commit_timestamp(t + hour as i64 * 3600 + 2);
                    let path = format!("/Cut/layers/L{}", i % 50 + 50 * index);
                    match kind {
                        "drag" => {
                            let before = count(s);
                            for j in 0..30 {
                                cmd.execute(s,who,"attr.set",json!({"path":path,"attr":"transform:opacity","value":Value::Float(((i+j)%100) as f64),PREVIEW:true})).unwrap();
                            }
                            let mid = count(s);
                            set(
                                s,
                                who,
                                &path,
                                "transform:opacity",
                                Value::Float(((i + 30) % 100) as f64),
                            );
                            if i == 0 || i == 51 {
                                eprintln!(
                                    "DRAG person={index} drag={i} preview={} release={}",
                                    mid - before,
                                    count(s) - mid
                                );
                            }
                        }
                        "key" => {
                            for j in 0..3 {
                                cmd.execute(s,who,"key.set",json!({"path":path,"attr":"transform:position","time":(i*3+j)*28224000,"keyframe":Keyframe::linear(Value::Vec3([i as f64,j as f64,0.]))})).unwrap();
                            }
                        }
                        "text" if i % 2 == 0 => set(
                            s,
                            who,
                            &path,
                            "title",
                            Value::String(format!("第 {i} 段标题，现场录音和字幕 · scene {index}")),
                        ),
                        "swap" if i % 10 == 0 => set(
                            s,
                            who,
                            &path,
                            "source",
                            Value::PrimRef(format!("/Source{}", i / 10 % 10).parse().unwrap()),
                        ),
                        "effect" if i % 60 == 0 => {
                            let effect = format!("{path}/Fx{i}");
                            cmd.execute(
                                s,
                                who,
                                "prim.create",
                                json!({"path":effect,"prim_type":"Effect"}),
                            )
                            .unwrap();
                            for j in 0..12 {
                                set(
                                    s,
                                    who,
                                    &effect,
                                    &format!("param:{j}"),
                                    Value::Float((i + j) as f64),
                                );
                            }
                        }
                        _ => {}
                    }
                }
            }
            merge(&mut p.stage, &mut b);
        }
        h.create_checkpoint(
            &bae_sync::Line::Main,
            &p.stage,
            &first,
            &format!("Hour {hour}"),
            "",
        )
        .unwrap();
    }
    for choice in [
        bae_sync::HistoryRetention::All,
        bae_sync::HistoryRetention::Week,
        bae_sync::HistoryRetention::Day,
        bae_sync::HistoryRetention::Hour,
    ] {
        sample(&mut p, &mut h, choice, t + 28800, "edits");
    }
}
#[test]
fn pressure() {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
        + 120;
    let author = AuthorId::system();
    for size in [4, 16] {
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
        let count = if size == 4 { 8 } else { 16 };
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
            if (i + 1) % (count / 8) == 0 {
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
        for choice in [
            bae_sync::HistoryRetention::All,
            bae_sync::HistoryRetention::Day,
            bae_sync::HistoryRetention::Hour,
        ] {
            sample(&mut p, &mut h, choice, t + 28800, &format!("{size}MiB"));
        }
    }
}

fn sample(
    p: &mut Project,
    h: &mut bae_sync::History,
    choice: bae_sync::HistoryRetention,
    now: i64,
    label: &str,
) {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("Film.bae");
    h.set_retention(&AuthorId::system(), choice).unwrap();
    let begin = Instant::now();
    p.save_as(&path).unwrap();
    h.save(&path).unwrap();
    let saved = begin.elapsed();
    let start = Instant::now();
    let cut = bae_sync::history::compact_file(&path, now).unwrap();
    let compact = start.elapsed();
    let start = Instant::now();
    let q = Project::open(&path).unwrap();
    let open = start.elapsed();
    let start = Instant::now();
    let mut fresh = Stage::new();
    let mut a = SyncSession::new(SessionConfig::new(ClientId::new("source").unwrap()));
    let mut b = SyncSession::new(SessionConfig::new(ClientId::new("fresh").unwrap()));
    let (mut al, mut bl) = bae_sync::MemoryTransport::pair();
    let mut q = q;
    b.pump(&mut fresh, &mut bl).unwrap();
    for _ in 0..1024 {
        let out = a.pump(&mut q.stage, &mut al).unwrap();
        assert!(out.errors.is_empty(), "{:?}", out.errors);
        let out = b.pump(&mut fresh, &mut bl).unwrap();
        assert!(out.errors.is_empty(), "{:?}", out.errors);
        if fresh.version(&root()) == p.stage.version(&root()) {
            break;
        }
    }
    let join = start.elapsed();
    assert_eq!(fresh.version(&root()), p.stage.version(&root()));
    let left = fresh.document(&root()).unwrap();
    let right = p.stage.document(&root()).unwrap();
    for doc in [&left, &right] {
        doc.get_map("meta");
        doc.get_tree("prims");
    }
    assert!(left.get_deep_value_with_id() == right.get_deep_value_with_id());
    eprintln!(
        "SIZE {label} {choice:?} {} saved={saved:?} compact={compact:?} open={open:?} join={join:?} cut={cut}",
        path.metadata().unwrap().len()
    );
}

#[test]
fn receipts() {
    let mut docs = [bae_sync::History::new(), bae_sync::History::new()];
    let mut stage = Stage::new();
    let writers = ["a", "b", "c"].map(|name| {
        (
            AuthorId::new(&format!("user:{name}")).unwrap(),
            ClientId::new(name).unwrap(),
        )
    });
    CommandRegistry::with_builtins()
        .execute(
            &mut stage,
            &writers[0].0,
            "prim.create",
            json!({"path":"/One","prim_type":"Comp"}),
        )
        .unwrap();
    for t in 0..=960 {
        for (who, client) in &writers {
            set(
                &mut stage,
                who,
                "/One",
                client.as_str(),
                Value::String(t.to_string()),
            );
        }
        let v = bae_sync::ProjectVersion::current(&stage);
        for (i, h) in docs.iter_mut().enumerate() {
            if i == 0 || t % 60 == 0 {
                for (a, id) in &writers {
                    h.confirm_read(a, id, id.as_str(), &v).unwrap();
                }
            }
        }
    }
    eprintln!(
        "RECEIPTS 3 users 8h every 30s={} every 30m={}",
        docs[0].export_snapshot().unwrap().len(),
        docs[1].export_snapshot().unwrap().len()
    );
}
