use bae_model::{AuthorId, PrimPath, Project, Stage, Sublayer, SublayerId};
use bae_motion::extension_data::{MAX_SCOPE, get, set};
use serde_json::{Value, json};

const OWNER: &str = "com.example.panel";

fn author() -> AuthorId {
    AuthorId::new("user:editor").unwrap()
}

fn write(stage: &mut Stage, key: &str, value: Option<&Value>) {
    stage
        .transact(&author(), "Write", |tx| set(tx, OWNER, None, key, value))
        .unwrap();
}

#[test]
fn extension_data_public_keys_do_not_alias_model_attributes() {
    let mut stage = Stage::new();
    let plugin = "org.bae.bspline";
    let keys = [
        "pen.1d488f6f3e53449d",
        "pen_1d488f6f3e53449d",
        ".",
        "_",
        "..",
        "._",
        "A-b.",
    ];
    for (i, key) in keys.iter().enumerate() {
        stage
            .transact(&author(), "Write", |tx| {
                set(tx, plugin, None, key, Some(&json!(i)))
            })
            .unwrap();
    }
    for (i, key) in keys.iter().enumerate() {
        assert_eq!(get(&stage, plugin, None, key).unwrap(), Some(json!(i)));
        assert_eq!(get(&stage, "org.bae-bspline", None, key).unwrap(), None);
    }
    let id = format!("org.{}", "a".repeat(124));
    let key = ".".repeat(64);
    stage
        .transact(&author(), "Write", |tx| {
            set(tx, &id, None, &key, Some(&json!(1)))
        })
        .unwrap();
    assert_eq!(get(&stage, &id, None, &key).unwrap(), Some(json!(1)));
}

#[test]
fn extension_data_round_trip_undo_and_namespace() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("example.bae");
    let mut project = Project::new();
    let data = json!({"nodes": ["α", "中心"], "edges": []});
    write(&mut project.stage, "graph", Some(&data));
    assert_eq!(
        get(&project.stage, "com.example", None, "graph").unwrap(),
        None
    );
    assert!(get(&project.stage, OWNER, None, "bad:key").is_err());
    let path = PrimPath::new("/project").unwrap();
    assert!(get(&project.stage, OWNER, Some(&path), "graph").is_err());
    write(&mut project.stage, "graph", Some(&Value::Null));
    assert_eq!(
        get(&project.stage, OWNER, None, "graph").unwrap(),
        Some(Value::Null)
    );
    write(&mut project.stage, "graph", None);
    assert_eq!(get(&project.stage, OWNER, None, "graph").unwrap(), None);
    project.stage.undo(&author()).unwrap();
    project.stage.undo(&author()).unwrap();
    project.save_as(&file).unwrap();
    let mut project = Project::open(&file).unwrap();
    project.save().unwrap();
    assert_eq!(
        get(&Project::open(file).unwrap().stage, OWNER, None, "graph").unwrap(),
        Some(data)
    );
}

#[test]
fn extension_data_limit_counts_encoded_values_and_replacements() {
    let mut stage = Stage::new();
    let full = json!("x".repeat(MAX_SCOPE - 2));
    write(&mut stage, "a", Some(&full));
    assert!(
        stage
            .transact(&author(), "Overflow", |tx| set(
                tx,
                OWNER,
                None,
                "b",
                Some(&json!(0))
            ))
            .is_err()
    );
    write(&mut stage, "a", Some(&json!(0)));
    write(&mut stage, "b", Some(&json!(1)));
    assert_eq!(get(&stage, OWNER, None, "b").unwrap(), Some(json!(1)));
}

#[test]
fn extension_data_offline_edits_merge_by_key() {
    let mut a = Stage::new();
    write(&mut a, "old", Some(&json!(0)));
    let root = SublayerId::root();
    let layer = a.sublayer(&root).unwrap();
    let version = layer.version();
    let bytes = layer.export_snapshot().unwrap();
    let mut b = Stage::from_sublayers(vec![Sublayer::from_snapshot(root.clone(), &bytes).unwrap()])
        .unwrap();
    write(&mut a, "a", Some(&json!(1)));
    write(&mut b, "b", Some(&json!(2)));
    let edits = b.sublayer(&root).unwrap().export_updates(&version).unwrap();
    a.import_updates(&root, &edits).unwrap();
    for (key, n) in [("old", 0), ("a", 1), ("b", 2)] {
        assert_eq!(get(&a, OWNER, None, key).unwrap(), Some(json!(n)));
    }
}

#[test]
fn extension_data_ten_thousand_layer_sparse_quota() {
    use bae_model::{CommandError, Op, PrimType};
    let mut stage = Stage::new();
    let layer = |i| PrimPath::new(&format!("/layer{i}")).unwrap();
    stage
        .transact(&author(), "Create layers", |tx| {
            for i in 0..10_000 {
                tx.apply(Op::CreatePrim {
                    path: layer(i),
                    specifier: Default::default(),
                    prim_type: Some(PrimType::LAYER),
                    index: None,
                })?;
            }
            Ok::<_, CommandError>(())
        })
        .unwrap();
    let edit = |s: &mut Stage, i, v: Option<&Value>| {
        s.transact(&author(), "Write", |tx| {
            set(tx, OWNER, Some(&layer(i)), "pen.1", v)
        })
    };
    let small = json!(1);
    edit(&mut stage, 9999, Some(&small)).unwrap();
    let start = std::time::Instant::now();
    edit(&mut stage, 9999, Some(&json!(2))).unwrap();
    let elapsed = start.elapsed();
    eprintln!("store.set 10,000 layers including transaction {elapsed:?}");
    if !cfg!(debug_assertions) {
        assert!(elapsed <= std::time::Duration::from_millis(1));
    }
    let full = json!("x".repeat(MAX_SCOPE - 2));
    for i in 9996..10_000 {
        edit(&mut stage, i, Some(&full)).unwrap();
    }
    assert!(edit(&mut stage, 0, Some(&small)).is_err());
    edit(&mut stage, 9999, None).unwrap();
    assert_eq!(
        stage
            .sublayers()
            .map(|s| s.extension_data().count())
            .sum::<usize>(),
        3
    );
    stage.undo(&author()).unwrap();
    assert!(edit(&mut stage, 0, Some(&small)).is_err());
    let root = SublayerId::root();
    let bytes = stage.sublayer(&root).unwrap().export_snapshot().unwrap();
    let mut peer =
        Stage::from_sublayers(vec![Sublayer::from_snapshot(root, &bytes).unwrap()]).unwrap();
    assert!(edit(&mut peer, 0, Some(&small)).is_err());
    edit(&mut peer, 9999, None).unwrap();
    edit(&mut peer, 0, Some(&small)).unwrap();
}
