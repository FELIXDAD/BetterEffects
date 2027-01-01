use bae_model::{
    AuthorId, CommandRegistry, Project, Stage, Sublayer, SublayerId, loro::ExportMode,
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
}
