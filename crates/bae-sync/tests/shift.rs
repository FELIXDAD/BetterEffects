use bae_model::{
    AuthorId, Command, CommandRegistry, Keyframe, PREVIEW, Project, Stage, UNDO_GROUP, UndoGroup,
    Value,
    commands::{SetAttr, SetAttrParams},
    loro::VersionVector,
};
use bae_sync::{
    ClientId, DocKey, DocSet, HubLimits, Message, SessionConfig, SyncError, SyncSession, Transport,
};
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
fn report(p: &mut Project, label: &str) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("film.bae");
    let start = Instant::now();
    p.save_as(&path).unwrap();
    let save = start.elapsed();
    let size = path.metadata().unwrap().len();
    let start = Instant::now();
    let opened = Project::open(&path).unwrap();
    let open = start.elapsed();
    assert_eq!(p.stage.version(&root()), opened.stage.version(&root()));
    drop(opened);
    let mut lean = Project::from_stage(
        p.stage
            .without_history(&AuthorId::system(), &mut |_| {})
            .unwrap(),
    );
    let copy = dir.path().join("copy.bae");
    lean.save_as(&copy).unwrap();
    let lean_size = copy.metadata().unwrap().len();
    drop(lean);
    let start = Instant::now();
    let wire = data(&p.stage, &VersionVector::default());
    let bytes = wire.len();
    let mut blank = Stage::new();
    blank.import(&root(), &wire).unwrap();
    assert_eq!(blank.version(&root()), p.stage.version(&root()));
    eprintln!(
        "SIZE {label} ops={} bae={size} fresh={lean_size} diff={} wire={bytes} save={save:?} open={open:?} encode_import={:?}",
        count(&p.stage),
        size as i64 - lean_size as i64,
        start.elapsed()
    );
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
struct Limit(usize, usize, bool);
impl Transport for Limit {
    fn send(&mut self, msg: Message) -> Result<(), SyncError> {
        let size = msg.encoded_len();
        if size > self.0 {
            return Err(SyncError::MessageTooLarge {
                doc: msg.doc().cloned(),
                size,
                max: self.0,
            });
        }
        if matches!(msg, Message::Updates { .. }) {
            self.1 += 1;
        }
        Ok(())
    }
    fn recv(&mut self) -> Result<Option<Message>, SyncError> {
        Ok(std::mem::take(&mut self.2).then(|| Message::Hello {
            client: ClientId::new("other").unwrap(),
            protocol: 2,
            seq: 1,
            ack: Some(0),
            versions: vec![],
        }))
    }
    fn max_message_size(&self) -> Option<usize> {
        Some(self.0)
    }
}
fn check(s: &mut Stage, limit: usize) {
    let mut t = Limit(limit, 0, true);
    let mut session = SyncSession::new(SessionConfig::new(ClientId::new("editor").unwrap()));
    for step in 0..3 {
        if step == 2 {
            session.reset();
            t.2 = true;
        }
        let out = session.pump(s, &mut t).unwrap();
        eprintln!(
            "LIMIT step={step} limit={limit} updates={} too_large={:?} errors={:?}",
            t.1,
            session.too_large(s),
            out.errors
        );
    }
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
    report(&mut p, "seed");
    for kind in ["drag", "key", "text", "swap", "effect"] {
        for (index, (s, who)) in [(&mut p.stage, &first), (&mut b, &second)]
            .into_iter()
            .enumerate()
        {
            for i in 0..480usize {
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
        report(&mut p, kind);
    }
    let mut grouped = Stage::new();
    grouped
        .import(&root(), &p.stage.export_snapshot(&root()).unwrap())
        .unwrap();
    let before = count(&grouped);
    let group = UndoGroup::new();
    for j in 0..30 {
        cmd.execute(&mut grouped,&first,"attr.set",json!({"path":"/Cut/layers/L0","attr":"transform:opacity","value":Value::Float(j as f64),UNDO_GROUP:group})).unwrap();
    }
    eprintln!(
        "GROUP thirty committed samples ops={}",
        count(&grouped) - before
    );
    let path = "/Cut/layers/L0/Fx0";
    let mut bytes = noise(4);
    for i in 0..=9 {
        let version = p.stage.version(&root()).unwrap();
        let before = count(&p.stage);
        if i == 2 {
            set(&mut p.stage, &first, path, "param:0", Value::Float(201.));
        } else {
            if i >= 3 {
                bytes[i] ^= 7;
            }
            set(
                &mut p.stage,
                &first,
                path,
                "state",
                Value::Bytes(bytes.clone().into()),
            );
        }
        eprintln!(
            "STATE slot={i} ops={} delta={}",
            count(&p.stage) - before,
            data(&p.stage, &version).len()
        );
    }
    report(&mut p, "shift");
    check(&mut p.stage, 8 << 20);
    let mut large = noise(16);
    for i in 0..16 {
        large[i] ^= 1;
        set(
            &mut p.stage,
            &first,
            path,
            "state",
            Value::Bytes(large.clone().into()),
        );
        p.stage.clear_undo();
    }
    report(&mut p, "stress");
    check(&mut p.stage, HubLimits::default().max_message);
}
