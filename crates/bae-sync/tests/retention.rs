use bae_model::{AuthorId, CommandRegistry, Stage};
use bae_sync::{ClientId, History, HistoryRetention, ProjectVersion, Retention};
use serde_json::json;
use std::time::Duration;

#[test]
fn older_files_are_unchanged_and_explicit_all_survives_reopen() {
    let mut h = History::new();
    let user = AuthorId::system();
    let old = h.version();
    assert_eq!(h.retention(), None);
    assert_eq!(h.version(), old);
    h.set_retention(&user, HistoryRetention::All).unwrap();
    let saved = History::from_snapshot(&h.export_snapshot().unwrap()).unwrap();
    assert_eq!(saved.retention(), Some(HistoryRetention::All));
    let last = *Retention::default().tiers.last().map(|t| &t.until).unwrap();
    assert_eq!(last, Duration::from_secs(180 * 86400));
}

#[test]
fn missing_peer_limits_the_cut_until_explicitly_excused() {
    let mut h = History::new();
    let user = AuthorId::system();
    let client = ClientId::new("other").unwrap();
    let mut s = Stage::new();
    h.set_retention(&user, HistoryRetention::Hour).unwrap();
    h.note_reader(&user, &client, "Bob").unwrap();
    CommandRegistry::with_builtins()
        .execute(
            &mut s,
            &user,
            "prim.create",
            json!({"path":"/A","prim_type":"Comp"}),
        )
        .unwrap();
    let here = ProjectVersion::current(&s);
    assert_eq!(
        h.blockers(&here),
        vec![("other".to_string(), "Bob".to_string())]
    );
    assert!(h.stop_waiting(&user, "other", &here).unwrap());
    assert!(h.blockers(&here).is_empty());
    assert!(!h.stop_waiting(&user, "other", &here).unwrap());
    h.confirm_read(&user, &client, "Bob", &here).unwrap();
    assert!(h.blockers(&here).is_empty());
    CommandRegistry::with_builtins()
        .execute(
            &mut s,
            &user,
            "prim.create",
            json!({"path":"/B","prim_type":"Comp"}),
        )
        .unwrap();
    assert_eq!(h.blockers(&ProjectVersion::current(&s)).len(), 1);
    let unchanged = h.version();
    h.confirm_read(&user, &client, "Bob", &here).unwrap();
    assert_eq!(h.version(), unchanged);
}

#[test]
fn archived_state_opens_compares_and_restores_without_touching_live_undo() {
    use bae_model::{Project, SublayerId, Value};
    use bae_sync::{Line, RevertScope, history::compact_file};
    let temp = tempfile::tempdir().unwrap();
    let user = AuthorId::system();
    let cmd = CommandRegistry::with_builtins();
    for ext in ["bae", "baez"] {
        let file = temp.path().join(format!("Test.{ext}"));
        let mut p = Project::new();
        let mut h = History::new();
        let path = "/Effect".parse().unwrap();
        cmd.execute(
            &mut p.stage,
            &user,
            "prim.create",
            json!({"path":"/Effect","prim_type":"Effect"}),
        )
        .unwrap();
        let old = Value::Bytes(vec![12; 65536].into());
        let set = |s: &mut Stage, value: &Value| {
            cmd.execute(
                s,
                &user,
                "attr.set",
                json!({"path":"/Effect","attr":"state","value":value}),
            )
            .unwrap();
        };
        set(&mut p.stage, &old);
        let point = h
            .create_checkpoint(&Line::Main, &p.stage, &user, "First", "")
            .unwrap();
        for n in 14..20 {
            set(&mut p.stage, &Value::Bytes(vec![n; 65536].into()));
        }
        let current = ProjectVersion::current(&p.stage);
        h.set_retention(&user, HistoryRetention::Hour).unwrap();
        let client = ClientId::new("other").unwrap();
        h.note_reader(&user, &client, "Bob").unwrap();
        p.save_as(&file).unwrap();
        h.save(&file).unwrap();
        let far = i64::MAX / 2;
        assert!(!compact_file(&file, far).unwrap());
        h.confirm_read(&user, &client, "Bob", &current).unwrap();
        h.save(&file).unwrap();
        assert!(compact_file(&file, far).unwrap());
        assert!(
            !p.stage
                .sublayer(&SublayerId::root())
                .unwrap()
                .doc()
                .is_shallow()
        );
        let mut q = Project::open(&file).unwrap();
        let saved = History::load(&file).unwrap();
        assert_eq!(ProjectVersion::current(&q.stage), current);
        assert!(
            q.stage
                .sublayer(&SublayerId::root())
                .unwrap()
                .doc()
                .is_shallow()
        );
        let past = saved.view(&q.stage, &point.id).unwrap();
        assert_eq!(past.stage().prim(&path).unwrap().value("state"), Some(&old));
        assert!(!saved.diff(&q.stage, &point.id, None).unwrap().is_empty());
        saved
            .revert_to(&mut q.stage, &user, &point.id, &RevertScope::Project)
            .unwrap();
        assert_eq!(q.stage.prim(&path).unwrap().value("state"), Some(&old));
    }
}

#[test]
fn an_excused_legacy_editor_can_recover_against_the_original_even_after_expiry() {
    use bae_model::{Project, SublayerId, project::HistoryRewrite};
    use bae_sync::{DocKey, DocSet, history::compact_file};
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("Cut.bae");
    let mut p = Project::new();
    let mut h = History::new();
    let user = AuthorId::system();
    let id = ClientId::new("Bob").unwrap();
    let make = |s: &mut Stage, path: &str| {
        CommandRegistry::with_builtins()
            .execute(
                s,
                &user,
                "prim.create",
                json!({"path":path,"prim_type":"Comp"}),
            )
            .unwrap();
    };
    make(&mut p.stage, "/Base");
    p.save_as(&file).unwrap();
    let mut offline = Project::open(&file).unwrap();
    make(&mut offline.stage, "/Offline");
    make(&mut p.stage, "/Other");
    make(&mut p.stage, "/More");
    h.set_retention(&user, HistoryRetention::Day).unwrap();
    h.note_reader(&user, &id, "Bob").unwrap();
    assert!(h.legacy_editor(id.as_str()));
    assert!(
        h.stop_waiting(&user, id.as_str(), &ProjectVersion::current(&p.stage))
            .unwrap()
    );
    p.save_as(&file).unwrap();
    h.save(&file).unwrap();
    assert!(compact_file(&file, i64::MAX / 2).unwrap());
    let saved = History::load(&file).unwrap();
    assert!(saved.released(id.as_str()));
    let backup = HistoryRewrite::begin(&file).unwrap().backup();
    std::fs::File::options()
        .write(true)
        .open(&backup)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(86400))
        .unwrap();
    h.observe_editor(&user, &id, "Bob", true).unwrap();
    assert!(!h.legacy_editor(id.as_str()));
    h.confirm_read(&user, &id, "Bob", &ProjectVersion::current(&p.stage))
        .unwrap();
    assert!(!h.released(id.as_str()));
    h.save(&file).unwrap();
    compact_file(&file, i64::MAX / 2).unwrap();
    let mut original = Project::open(&backup).unwrap();
    let key = DocKey::sublayer(&SublayerId::root());
    let data = offline
        .stage
        .export_updates(&key, &original.stage.version(&key).unwrap())
        .unwrap();
    original.stage.import(&key, &data).unwrap();
    for path in ["/Base", "/Offline", "/Other", "/More"] {
        assert!(original.stage.prim(&path.parse().unwrap()).is_some());
    }
}

#[test]
fn reconnecting_with_edits_after_release_never_uploads_or_clears_the_warning() {
    use bae_sync::{
        DocSet, MemoryTransport, Message, ProjectDocs, SessionConfig, SyncSession, Transport,
    };
    let cmd = CommandRegistry::with_builtins();
    let mut hub = Stage::new();
    let mut other = Stage::new();
    let user = AuthorId::system();
    let id = ClientId::new("Bob").unwrap();
    let mut history = History::new();
    for (stage, name) in [(&mut hub, "/A"), (&mut other, "/B")] {
        cmd.execute(
            stage,
            &user,
            "prim.create",
            json!({"path":name,"prim_type":"Comp"}),
        )
        .unwrap();
    }
    history.note_reader(&user, &id, "Bob").unwrap();
    history
        .stop_waiting(&user, id.as_str(), &ProjectVersion::current(&hub))
        .unwrap();
    history
        .confirm_read(&user, &id, "Bob", &ProjectVersion::current(&other))
        .unwrap();
    assert!(history.released(id.as_str()));
    let mut session = SyncSession::new(SessionConfig::new(id));
    let (mut link, mut peer) = MemoryTransport::pair();
    let mut target = ProjectDocs::new(&mut other, &mut history);
    let versions = hub
        .doc_keys()
        .into_iter()
        .map(|k| {
            let v = hub.version(&k).unwrap();
            (k, v)
        })
        .collect();
    peer.send(Message::Hello {
        protocol: 3,
        client: ClientId::new("hub").unwrap(),
        versions,
        seq: 1,
        ack: None,
    })
    .unwrap();
    let out = session.pump(&mut target, &mut link).unwrap();
    assert!(out.errors.iter().any(|e| matches!(
        e,
        bae_sync::SyncError::Model(bae_model::ModelError::OfflineHistory)
    )));
    session.flush(&target, &mut link).unwrap();
    while let Some(m) = peer.recv().unwrap() {
        assert!(!matches!(
            m,
            Message::Updates { .. } | Message::Snapshot { .. }
        ));
    }
}

#[test]
fn shared_blocks_survive_a_second_cut_and_the_deleted_node_is_reclaimed() {
    use bae_model::{Project, Value, project::ProjectDocs};
    use bae_sync::{Line, history::compact_file};
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("Tracking.bae");
    let mut p = Project::new();
    let mut h = History::new();
    let user = AuthorId::system();
    let cmd = CommandRegistry::with_builtins();
    h.set_retention(&user, HistoryRetention::Day).unwrap();
    cmd.execute(
        &mut p.stage,
        &user,
        "prim.create",
        json!({"path":"/Tracks","prim_type":"Effect"}),
    )
    .unwrap();
    let mut old = Vec::new();
    for i in 1..=4 {
        let binary = Value::Bytes(vec![i; 32768].into());
        let points = Value::FloatList(vec![f64::from(i); 4096]);
        for (attr, v) in [("tracker:solution", &binary), ("param:0000", &points)] {
            cmd.execute(
                &mut p.stage,
                &user,
                "attr.set",
                json!({"path":"/Tracks","attr":attr,"value":v}),
            )
            .unwrap();
        }
        let node = h
            .create_checkpoint(&Line::Main, &p.stage, &user, &format!("n{i}"), "")
            .unwrap();
        old.push((node, binary, points));
    }
    p.save_as(&file).unwrap();
    h.save(&file).unwrap();
    assert!(compact_file(&file, i64::MAX / 2).unwrap());
    let mut q = Project::open(&file).unwrap();
    let mut history = History::load(&file).unwrap();
    let id = bae_model::SublayerId::root();
    let key = |i: usize| {
        let v = old[i].0.version.get(&id);
        let peers: std::collections::BTreeMap<_, _> = v.iter().collect();
        format!(
            "checkpoints/nodes/{}",
            blake3::hash(&serde_json::to_vec(&(&id, peers)).unwrap()).to_hex()
        )
    };
    assert!(
        ProjectDocs::open(&file)
            .unwrap()
            .read(&key(0))
            .unwrap()
            .is_some()
    );
    history.delete_checkpoint(&old[0].0.id, &user).unwrap();
    cmd.execute(
        &mut q.stage,
        &user,
        "prim.create",
        json!({"path":"/Extra","prim_type":"Comp"}),
    )
    .unwrap();
    q.save_as(&file).unwrap();
    history.save(&file).unwrap();
    assert!(compact_file(&file, i64::MAX / 2).unwrap());
    assert!(
        ProjectDocs::open(&file)
            .unwrap()
            .read(&key(0))
            .unwrap()
            .is_none()
    );
    let q = Project::open(&file).unwrap();
    for (cp, bin, points) in &old[1..] {
        let view = history.view(&q.stage, &cp.id).unwrap();
        let prim = view.stage().prim(&"/Tracks".parse().unwrap()).unwrap();
        assert_eq!(prim.value("tracker:solution"), Some(bin));
        assert_eq!(prim.value("param:0000"), Some(points));
    }
}

#[test]
fn over_limit_snapshot_keeps_full_history_and_the_selected_policy() {
    use bae_model::{Project, SublayerId, project::HistoryRewrite};
    use bae_sync::history::compact_for_limit;
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("Big.bae");
    let mut p = Project::new();
    let mut h = History::new();
    let user = AuthorId::system();
    CommandRegistry::with_builtins()
        .execute(
            &mut p.stage,
            &user,
            "prim.create",
            json!({"path":"/Large","prim_type":"Comp"}),
        )
        .unwrap();
    h.set_retention(&user, HistoryRetention::Day).unwrap();
    p.save_as(&file).unwrap();
    h.save(&file).unwrap();
    let before = std::fs::read(&file).unwrap();
    let far = i64::MAX / 2;
    let outcome = compact_for_limit(&file, far, 64).unwrap();
    assert!(outcome.too_large && !outcome.written);
    assert_eq!(std::fs::read(&file).unwrap(), before);
    assert!(!HistoryRewrite::begin(&file).unwrap().backup().exists());
    assert_eq!(
        History::load(&file).unwrap().retention(),
        Some(HistoryRetention::Day)
    );
    assert!(
        !Project::open(&file)
            .unwrap()
            .stage
            .sublayer(&SublayerId::root())
            .unwrap()
            .doc()
            .is_shallow()
    );
    let outcome = compact_for_limit(&file, far, 1 << 20).unwrap();
    assert!(outcome.written && !outcome.too_large);
}

#[test]
fn first_limit_counts_unseen_recent_editors_until_their_own_receipt() {
    let owner = AuthorId::new("user:owner").unwrap();
    let bob = AuthorId::new("user:bob").unwrap();
    let former = AuthorId::new("user:former").unwrap();
    let mut stage = Stage::new();
    let mut h = History::new();
    let now = 2_000_000_000;
    for (who, name, days) in [
        (&former, "Old", 31),
        (&bob, "Away", 29),
        (&owner, "Here", 0),
    ] {
        stage
            .sublayers()
            .next()
            .unwrap()
            .doc()
            .set_next_commit_timestamp(now - days * 86400);
        CommandRegistry::with_builtins()
            .execute(
                &mut stage,
                who,
                "prim.create",
                json!({"path":format!("/{name}"),"prim_type":"Comp"}),
            )
            .unwrap();
    }
    h.set_name(&bob, Some("Bob")).unwrap();
    h.set_retention_for(&owner, HistoryRetention::Day, &stage, now)
        .unwrap();
    let here = ProjectVersion::current(&stage);
    assert_eq!(
        h.blockers(&here),
        vec![("user:bob".to_owned(), "Bob".to_owned())]
    );
    assert!(h.legacy_editor("user:bob"));
    h.confirm_read(&bob, &ClientId::new("mobile").unwrap(), "Bob", &here)
        .unwrap();
    assert!(h.blockers(&here).is_empty());
}

#[test]
fn copies_carry_checkpoints_after_the_source_is_gone() {
    use bae_model::{BaezAsset, Project, WriteJob};
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("Source.bae");
    let cmd = CommandRegistry::with_builtins();
    let mut p = Project::new();
    let mut h = History::new();
    let a = AuthorId::system();
    let mut cp = None;
    for name in ["First", "Second", "Third"] {
        cmd.execute(
            &mut p.stage,
            &a,
            "prim.create",
            json!({"path":format!("/{name}"),"prim_type":"Comp"}),
        )
        .unwrap();
        if cp.is_none() {
            cp = Some(
                h.create_checkpoint(&bae_sync::Line::Main, &p.stage, &a, "V1", "")
                    .unwrap(),
            );
        }
    }
    let cp = cp.unwrap();
    h.set_retention(&a, HistoryRetention::Day).unwrap();
    p.save_as(&src).unwrap();
    h.save(&src).unwrap();
    assert!(bae_sync::history::compact_file(&src, i64::MAX / 2).unwrap());
    let mut p = Project::open(&src).unwrap();
    let copy = d.path().join("Backup.bae");
    let normal = d.path().join("Another.bae");
    let package = d.path().join("WithFootage.baez");
    p.contents()
        .with_files_of(None)
        .write(&copy, WriteJob::default())
        .unwrap();
    let image = d.path().join("image.bin");
    std::fs::write(&image, b"test").unwrap();
    p.write_baez(
        &package,
        &[BaezAsset {
            name: "assets/image.bin".into(),
            source: image,
        }],
    )
    .unwrap();
    p.save_as(&normal).unwrap();
    std::fs::remove_file(src).unwrap();
    let check = |s: &Stage, h: &History| {
        let old = h.view(s, &cp.id).unwrap();
        assert!(old.stage().has_prim(&"/First".parse().unwrap()));
        assert!(!old.stage().has_prim(&"/Second".parse().unwrap()));
    };
    check(&p.stage, &h);
    for f in [normal, copy, package] {
        check(
            &Project::open(&f).unwrap().stage,
            &History::load(f).unwrap(),
        );
    }
}

#[test]
fn interactive_save_avoids_small_cuts_and_ignores_close_throttle_on_exit() {
    use bae_model::{Project, Value};
    use bae_sync::history::{HUB_BASELINE, compact_file, compact_on_save};
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("Time.bae");
    let a = AuthorId::system();
    let mut p = Project::new();
    let cmd = CommandRegistry::with_builtins();
    cmd.execute(
        &mut p.stage,
        &a,
        "prim.create",
        json!({"path":"/One","prim_type":"Effect"}),
    )
    .unwrap();
    let mut h = History::new();
    h.set_retention(&a, HistoryRetention::Hour).unwrap();
    let now = 2_000_000_000;
    let set = |p: &mut Project, n: u8| {
        p.stage
            .sublayers()
            .next()
            .unwrap()
            .doc()
            .set_next_commit_timestamp(now - 7200 + i64::from(n));
        let mut data = vec![0; 65536];
        let mut x = u64::from(n);
        for b in data.as_chunks_mut::<8>().0 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            b.copy_from_slice(&x.to_le_bytes());
        }
        cmd.execute(
            &mut p.stage,
            &a,
            "attr.set",
            json!({"path":"/One","attr":"state","value":Value::Bytes(data.into())}),
        )
        .unwrap();
    };
    set(&mut p, 1);
    p.save_as(&file).unwrap();
    h.save(&file).unwrap();
    assert!(!compact_on_save(&file, now, HUB_BASELINE).unwrap().written);
    assert!(compact_on_save(&file, now, 1).unwrap().too_large);
    assert!(compact_on_save(&file, now + 1799, 1).unwrap().too_large);
    for n in 2..12 {
        set(&mut p, n);
    }
    p.save().unwrap();
    assert!(
        !compact_on_save(&file, now + 1799, HUB_BASELINE)
            .unwrap()
            .written
    );
    let now = now + 1800;
    assert!(compact_on_save(&file, now, HUB_BASELINE).unwrap().written);
    for n in 12..20 {
        set(&mut p, n);
    }
    p.save().unwrap();
    assert!(
        !compact_on_save(&file, now + 1799, HUB_BASELINE)
            .unwrap()
            .written
    );
    assert!(compact_file(&file, now + 1799).unwrap());
}

/// Two live editors stay on their original undo stacks across a disk cut.
/// Advance the archival copy a little further so both must install its floor.
#[test]
fn both_editors_undo_after_naming_a_checkpoint_and_expiring_history() {
    use bae_model::{PrimPath, Project, SublayerId, Value};
    use bae_sync::{Line, history::compact_file};

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Two.bae");
    let cmd = CommandRegistry::with_builtins();
    let (a, b) = (
        AuthorId::new("user:a").unwrap(),
        AuthorId::new("user:b").unwrap(),
    );
    let root = SublayerId::root();
    let path = PrimPath::new("/One").unwrap();
    let mut alice = Stage::new();
    let mut bob = Stage::new();
    cmd.execute(
        &mut alice,
        &a,
        "prim.create",
        json!({"path":path,"prim_type":"Comp"}),
    )
    .unwrap();
    let set = |s: &mut Stage, who: &AuthorId, attr: &str, n: i64| {
        cmd.execute(
            s,
            who,
            "attr.set",
            json!({"path":path,"attr":attr,"value":Value::Int(n)}),
        )
        .unwrap();
    };
    let check = |s: &Stage, w: i64, h: i64| {
        let prim = s.prim(&path).unwrap();
        assert_eq!(prim.value("width"), Some(&Value::Int(w)));
        assert_eq!(prim.value("height"), Some(&Value::Int(h)));
    };
    let pass = |from: &Stage, into: &mut Stage| {
        let vv = into.sublayer(&root).unwrap().version();
        let data = from.sublayer(&root).unwrap().export_updates(&vv).unwrap();
        into.import_updates(&root, &data).unwrap();
    };
    set(&mut alice, &a, "width", 100);
    set(&mut alice, &a, "height", 200);
    alice.clear_undo();
    pass(&alice, &mut bob);
    let mut history = History::new();
    let cp = history
        .create_checkpoint(&Line::Main, &alice, &a, "Draft", "")
        .unwrap();
    let id = history
        .rename_checkpoint(&cp.id, &b, "Approved", None)
        .unwrap();
    set(&mut alice, &a, "width", 120);
    set(&mut bob, &b, "height", 240);
    pass(&alice, &mut bob);
    pass(&bob, &mut alice);
    check(&alice, 120, 240);
    check(&bob, 120, 240);

    let mut archive = Project::new();
    pass(&alice, &mut archive.stage);
    for n in 1..=4 {
        set(&mut archive.stage, &AuthorId::system(), "revision", n);
    }
    history.set_retention(&a, HistoryRetention::Hour).unwrap();
    archive.save_as(&file).unwrap();
    history.save(&file).unwrap();
    assert!(compact_file(&file, i64::MAX / 2).unwrap());
    let cut = Project::open(&file).unwrap();
    let saved = History::load(&file).unwrap();
    assert_eq!(saved.checkpoint(&id).unwrap().name, "Approved");
    check(saved.view(&cut.stage, &id).unwrap().stage(), 100, 200);
    let baseline = cut
        .stage
        .sublayer(&root)
        .unwrap()
        .export_snapshot()
        .unwrap();
    for s in [&mut alice, &mut bob] {
        s.import_updates(&root, &baseline).unwrap();
        assert!(s.sublayer(&root).unwrap().doc().is_shallow());
        check(s, 120, 240);
    }

    alice.undo(&a).unwrap();
    pass(&alice, &mut bob);
    check(&bob, 100, 240);
    bob.undo(&b).unwrap();
    pass(&bob, &mut alice);
    check(&alice, 100, 200);
    check(&bob, 100, 200);
    bob.redo(&b).unwrap();
    pass(&bob, &mut alice);
    check(&alice, 100, 240);
    alice.redo(&a).unwrap();
    pass(&alice, &mut bob);
    check(&alice, 120, 240);
    check(&bob, 120, 240);
    assert_eq!(
        ProjectVersion::current(&alice),
        ProjectVersion::current(&bob)
    );
}

#[test]
fn undo_keeps_write_identity_after_a_new_floor_and_leaves_receipts_alone() {
    use bae_model::{PrimPath, SublayerId, Value, loro::ExportMode};
    use bae_sync::Line;
    let mut local = Stage::new();
    let cmd = CommandRegistry::with_builtins();
    let alice = AuthorId::new("user:a").unwrap();
    let bob = AuthorId::new("user:b").unwrap();
    let root = SublayerId::root();
    let path = PrimPath::new("/One").unwrap();
    cmd.execute(
        &mut local,
        &alice,
        "prim.create",
        json!({"path":path,"prim_type":"Comp"}),
    )
    .unwrap();
    let set = |s: &mut Stage, who: &AuthorId, attr: &str, n: i64| {
        cmd.execute(
            s,
            who,
            "attr.set",
            json!({"path":path,"attr":attr,"value":Value::Int(n)}),
        )
        .unwrap();
    };
    let value = |s: &Stage, attr: &str| s.prim(&path).unwrap().value(attr).cloned();
    set(&mut local, &alice, "width", 1);
    set(&mut local, &alice, "width", 2);
    set(&mut local, &alice, "width", 3);
    local.undo(&alice).unwrap();
    assert_eq!(value(&local, "width"), Some(Value::Int(2)));
    let mut remote = Stage::new();
    let snap = local.sublayer(&root).unwrap().export_snapshot().unwrap();
    remote.import_updates(&root, &snap).unwrap();
    set(&mut remote, &bob, "height", 7);
    set(&mut remote, &bob, "height", 8);
    let doc = remote.sublayer(&root).unwrap().doc();
    let last = doc.oplog_frontiers().as_single().unwrap();
    assert!(
        doc.get_change(last)
            .unwrap()
            .message
            .unwrap()
            .contains("user:b")
    );
    // Move the last retained commit off /One. The only other editor's
    // change on /One must survive without an author or a commit message.
    cmd.execute(
        &mut remote,
        &AuthorId::system(),
        "prim.create",
        json!({"path":"/Other","prim_type":"Comp"}),
    )
    .unwrap();
    let base = remote
        .sublayer(&root)
        .unwrap()
        .doc()
        .export(ExportMode::state_only(None))
        .unwrap();
    local.import_updates(&root, &base).unwrap();
    let doc = local.sublayer(&root).unwrap().doc();
    assert!(doc.is_shallow());
    assert!(doc.get_change(last).is_none());
    assert_eq!(value(&local, "height"), Some(Value::Int(8)));
    let mut history = History::new();
    history
        .set_retention(&alice, HistoryRetention::Hour)
        .unwrap();
    let checkpoint = history
        .create_checkpoint(&Line::Main, &local, &alice, "Cut", "")
        .unwrap();
    let peer = ClientId::new("other").unwrap();
    history
        .confirm_read(&bob, &peer, "B", &checkpoint.version)
        .unwrap();
    let saved = history.version();
    local.undo(&alice).unwrap();
    assert_eq!(value(&local, "width"), Some(Value::Int(1)));
    assert_eq!(value(&local, "height"), Some(Value::Int(8)));
    local.redo(&alice).unwrap();
    assert_eq!(value(&local, "width"), Some(Value::Int(2)));
    // Even when the other writer's commit is below the new floor, undoing
    // the creation must not take their edit with it.
    for _ in 0..3 {
        local.undo(&alice).unwrap();
    }
    assert_eq!(value(&local, "height"), Some(Value::Int(8)));
    assert_eq!(history.version(), saved);
    assert_eq!(history.retention(), Some(HistoryRetention::Hour));
    assert!(history.blockers(&checkpoint.version).is_empty());
    assert_eq!(history.blockers(&ProjectVersion::current(&local)).len(), 1);
}

#[test]
fn replacing_a_baseline_keeps_the_archive_drag_and_three_undos() {
    use bae_model::{PREVIEW, Project, Value, loro::ExportMode};
    use bae_sync::{DocKey, DocSet};
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("Saved.bae");
    let a = AuthorId::system();
    let cmd = CommandRegistry::with_builtins();
    let mut p = Project::new();
    let mut h = History::new();
    cmd.execute(
        &mut p.stage,
        &a,
        "prim.create",
        json!({"path":"/One","prim_type":"Comp"}),
    )
    .unwrap();
    let old = h
        .create_checkpoint(&bae_sync::Line::Main, &p.stage, &a, "Before", "")
        .unwrap();
    let set = |s: &mut Stage, n: i64, preview: bool| {
        cmd.execute(
            s,
            &a,
            "attr.set",
            json!({"path":"/One","attr":"width","value":Value::Int(n),PREVIEW:preview}),
        )
        .unwrap();
    };
    set(&mut p.stage, 10, false);
    h.set_retention(&a, HistoryRetention::Hour).unwrap();
    p.save_as(&path).unwrap();
    h.save(&path).unwrap();
    assert!(bae_sync::history::compact_file(&path, i64::MAX / 2).unwrap());
    for drag in [false, true] {
        let mut s = Project::open(&path).unwrap().stage;
        let width = |s: &Stage| {
            s.prim(&"/One".parse().unwrap())
                .unwrap()
                .value("width")
                .cloned()
        };
        for n in 11..=13 {
            set(&mut s, n, false);
        }
        let key = DocKey::parse("root").unwrap();
        let other =
            bae_model::loro::LoroDoc::from_snapshot(&s.export_snapshot(&key).unwrap()).unwrap();
        for n in 1..=4 {
            other.get_map("meta").insert("other", n).unwrap();
            other.commit();
        }
        let base = other.export(ExportMode::state_only(None)).unwrap();
        if drag {
            set(&mut s, 14, true);
        }
        if drag {
            s.import_batch(&key, &[(other.oplog_vv(), base)]).unwrap();
        } else {
            s.import(&key, &base).unwrap();
        }
        assert_eq!(s.document(&key).unwrap().oplog_vv(), other.oplog_vv());
        if drag {
            assert!(s.has_preview());
            assert_eq!(width(&s), Some(Value::Int(14)));
            set(&mut s, 15, true);
            set(&mut s, 16, false);
            assert_eq!(width(&s), Some(Value::Int(16)));
            s.undo(&a).unwrap();
        }
        for n in (10..=12).rev() {
            s.undo(&a).unwrap();
            assert_eq!(width(&s), Some(Value::Int(n)));
        }
        assert_eq!(width(h.view(&s, &old.id).unwrap().stage()), None);
    }
}

#[test]
fn retained_checkpoints_survive_a_cut_on_both_sides_of_the_root() {
    use bae_model::{Project, SublayerId};
    use bae_sync::{Line, RevertScope, history::compact_file};
    let temp = tempfile::tempdir().unwrap();
    let user = AuthorId::system();
    let cmd = CommandRegistry::with_builtins();
    for ext in ["bae", "baez"] {
        let file = temp.path().join(format!("Test.{ext}"));
        let mut p = Project::new();
        let mut h = History::new();
        h.set_retention(&user, HistoryRetention::Hour).unwrap();
        let mut points = Vec::new();
        for n in 0..5 {
            let path = format!("/Layer{n}");
            cmd.execute(
                &mut p.stage,
                &user,
                "prim.create",
                json!({"path":path,"prim_type":"Layer"}),
            )
            .unwrap();
            points.push(
                h.create_checkpoint(&Line::Main, &p.stage, &user, &path, "")
                    .unwrap(),
            );
            if n == 2 {
                h.confirm_read(
                    &user,
                    &ClientId::new("other").unwrap(),
                    "Alice",
                    &ProjectVersion::current(&p.stage),
                )
                .unwrap();
            }
        }
        p.save_as(&file).unwrap();
        h.save(&file).unwrap();
        assert!(compact_file(&file, i64::MAX / 2).unwrap());
        let mut q = Project::open(&file).unwrap();
        let history = History::load(&file).unwrap();
        assert!(
            q.stage
                .sublayer(&SublayerId::root())
                .unwrap()
                .doc()
                .is_shallow()
        );
        let latest = ProjectVersion::current(&q.stage);
        for (n, cp) in points.iter().enumerate() {
            let view = history.view(&q.stage, &cp.id).unwrap();
            for i in 0..5 {
                assert_eq!(
                    view.stage()
                        .has_prim(&format!("/Layer{i}").parse().unwrap()),
                    i <= n
                );
            }
            assert_eq!(ProjectVersion::current(&q.stage), latest);
        }
        assert!(
            !history
                .diff(&q.stage, &points[3].id, None)
                .unwrap()
                .is_empty()
        );
        let read = q.stage.snapshot_reader();
        history
            .revert_to(&mut q.stage, &user, &points[3].id, &RevertScope::Project)
            .unwrap();
        let last = "/Layer4".parse().unwrap();
        assert!(!q.stage.has_prim(&last));
        assert!(read().unwrap().has_prim(&last));
        assert!(!q.stage.crash_reader()().unwrap().has_prim(&last));
    }
}
