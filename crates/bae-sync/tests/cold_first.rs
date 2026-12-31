use bae_model::{AuthorId, Op, PrimType, Specifier, Stage, SublayerId, project::Project};
use std::time::Instant;

fn edit(stage: &mut Stage, name: &str) {
    stage
        .transact(&AuthorId::system(), "edit", |tx| {
            tx.apply(Op::CreatePrim {
                path: format!("/{name}").parse().unwrap(),
                specifier: Specifier::Def,
                prim_type: Some(PrimType::new("Effect")),
                index: None,
            })
        })
        .unwrap();
}
fn main_layer(s: &Stage) -> &bae_model::Sublayer {
    s.sublayer(&SublayerId::root()).unwrap()
}
#[test]
fn first_overlap() {
    let source = std::env::var("SEED").unwrap();
    let mut a = Project::open(&source).unwrap();
    let mut b = Project::open(&source).unwrap();
    let id = SublayerId::root();
    let (a, b) = (&mut a.stage, &mut b.stage);
    a.set_edit_target(&id).unwrap();
    b.set_edit_target(&id).unwrap();
    for s in [&*a, &*b] {
        main_layer(s).probe_prepare();
    }
    let updates = |x: &Stage, y: &Stage| {
        main_layer(x)
            .export_updates(&main_layer(y).doc().oplog_vv())
            .unwrap()
    };
    edit(a, "Log");
    b.import_updates(&id, &updates(a, b)).unwrap();
    for j in 0..3 {
        edit(a, &format!("A{j}"));
        edit(b, &format!("B{j}"));
        let (left, right) = (updates(b, a), updates(a, b));
        for (actor, s, data) in [("A", &mut *a, left), ("B", &mut *b, right)] {
            let t = Instant::now();
            s.import_updates_batch(&id, &[data]).unwrap();
            eprintln!(
                "RESULT {j} {actor} {:.3}ms",
                t.elapsed().as_secs_f64() * 1000.
            );
        }
        assert_eq!(
            main_layer(a).doc().oplog_vv(),
            main_layer(b).doc().oplog_vv()
        );
        for path in main_layer(a).paths() {
            assert_eq!(main_layer(a).spec(path), main_layer(b).spec(path));
        }
    }
}
