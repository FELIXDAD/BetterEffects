//! Build this example in each release tag, with that tag's dependency lock.
use bae_model::{AuthorId, CommandRegistry, Project, SublayerId};
use bae_sync::{ClientId, Connection, ConnectionConfig, Target};
use std::{
    env,
    sync::Arc,
    time::{Duration, Instant},
};
fn main() {
    let args = env::args().skip(1).collect::<Vec<_>>();
    let [id, kind, where_, project, output] = args.as_slice() else {
        panic!("expected 5 arguments")
    };
    let target = if kind == "hub" {
        Target::Hub {
            url: format!("ws://{where_}/projects/film"),
            token: Some("test-token-only-0123456789".into()),
        }
    } else {
        Target::Folder(where_.into())
    };
    if project == "synthetic" {
        let mut p = Project::new();
        CommandRegistry::with_builtins()
            .execute(
                &mut p.stage,
                &AuthorId::new(&format!("user:client{id}")).unwrap(),
                "prim.create",
                serde_json::json!({"path":format!("/From{id}"),"prim_type":"Effect"}),
            )
            .unwrap();
        p.save_as(output).unwrap();
        return;
    }
    let mut stage = Project::open(project).unwrap().stage;
    let root = SublayerId::root();
    stage.set_edit_target(&root).unwrap();
    let empty: Vec<_> = stage
        .sublayers()
        .filter(|l| l.id() != &root)
        .map(|l| {
            assert_eq!(l.paths().count(), 0);
            l.id().clone()
        })
        .collect();
    for layer in empty {
        stage.remove_sublayer(&layer).unwrap();
    }
    assert!(stage.has_prim(&format!("/From{id}").parse().unwrap()));
    let mut c = Connection::start(
        target,
        ConnectionConfig::new(ClientId::new(id).unwrap(), Arc::new(|| {})),
    );
    let start = Instant::now();
    let mut replied = false;
    loop {
        let o = c.pump(&mut stage);
        assert!(o.errors.is_empty(), "{:?}", o.errors);
        if !replied
            && ["/From14", "/From15", "/New"]
                .iter()
                .all(|p| stage.has_prim(&p.parse().unwrap()))
        {
            CommandRegistry::with_builtins()
                .execute(
                    &mut stage,
                    &AuthorId::new(&format!("user:client{id}")).unwrap(),
                    "prim.create",
                    serde_json::json!({"path":format!("/Seen{id}"),"prim_type":"Effect"}),
                )
                .unwrap();
            replied = true;
        }
        if replied && stage.has_prim(&"/Commit".parse().unwrap()) {
            assert!(
                stage.has_prim(&"/Seen14".parse().unwrap())
                    && stage.has_prim(&"/Seen15".parse().unwrap())
            );
            std::fs::write(
                output,
                serde_json::to_vec(&stage.sublayer(&root).unwrap().to_trees()).unwrap(),
            )
            .unwrap();
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(85),
            "old link timeout"
        );
        std::thread::sleep(Duration::from_millis(12));
    }
}
