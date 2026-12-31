use bae_model::{
    AuthorId, CommandRegistry, Project, Stage, Sublayer, SublayerId,
    loro::{ExportMode, VersionVector},
};
use bae_sync::{DocKey, DocSet};
use serde_json::json;
use std::path::PathBuf;
fn create(s: &mut Stage, name: &str) {
    CommandRegistry::with_builtins()
        .execute(
            s,
            &AuthorId::system(),
            "prim.create",
            json!({"path":name,"prim_type":"Comp"}),
        )
        .unwrap();
}
#[test]
fn roundtrip() {
    let dir = PathBuf::from(std::env::var_os("PROBE").unwrap());
    let id = SublayerId::root();
    let key = DocKey::sublayer(&id);
    if std::env::var_os("GENERATE").is_some() {
        let mut p = Project::new();
        create(&mut p.stage, "/Before");
        create(&mut p.stage, "/Boundary");
        let d = p.stage.document(&key).unwrap();
        let boundary = d.oplog_frontiers();
        create(&mut p.stage, "/After");
        let bytes = d.export(ExportMode::shallow_snapshot(&boundary)).unwrap();
        let layer = Sublayer::from_snapshot(id, &bytes).unwrap();
        let mut slim = Project::from_stage(Stage::from_sublayers(vec![layer]).unwrap());
        for (f, data) in [("slim", &mut slim), ("full", &mut p)] {
            data.save_as(dir.join(format!("{f}.bae"))).unwrap();
            data.write_baez(dir.join(format!("{f}.baez")), &[]).unwrap();
        }
    }
    for ext in ["bae", "baez"] {
        let mut p = Project::open(dir.join(format!("slim.{ext}"))).unwrap();
        let mut b = Project::open(dir.join(format!("full.{ext}"))).unwrap();
        let d = p.stage.document(&key).unwrap();
        assert!(d.is_shallow());
        assert_eq!(
            d.get_deep_value(),
            b.stage.document(&key).unwrap().get_deep_value()
        );
        let mut blank = Stage::new();
        let wire = p.stage.export_updates(&key, &VersionVector::default());
        let r = wire.and_then(|bytes| blank.import(&key, &bytes).map(|_| ()));
        eprintln!(
            "JOIN {ext} empty_updates={r:?} complete={}",
            blank.version(&key) == p.stage.version(&key)
        );
        let mut fresh = Stage::new();
        fresh
            .import(&key, &p.stage.export_snapshot(&key).unwrap())
            .unwrap();
        assert_eq!(fresh.version(&key), p.stage.version(&key));
        create(&mut p.stage, "/FromSlim");
        create(&mut b.stage, "/FromFull");
        let up = p
            .stage
            .export_updates(&key, &b.stage.version(&key).unwrap())
            .unwrap();
        let back = b
            .stage
            .export_updates(&key, &p.stage.version(&key).unwrap())
            .unwrap();
        p.stage.import(&key, &back).unwrap();
        b.stage.import(&key, &up).unwrap();
        assert_eq!(
            d.get_deep_value(),
            b.stage.document(&key).unwrap().get_deep_value()
        );
        let path = dir.join(format!("roundtrip.{ext}"));
        p.save_as(&path).unwrap();
        let saved = Project::open(&path).unwrap();
        assert_eq!(
            saved.stage.document(&key).unwrap().get_deep_value(),
            d.get_deep_value()
        );
        eprintln!("PASS {ext} shallow open, snapshot join, concurrent edits, save, reopen");
    }
}
