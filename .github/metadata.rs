
#[test]
fn time_footage_facts() {
    use bae_model::{Op, AuthorId, Specifier};
    let mut stage=Stage::new();
    let path=PrimPath::new("/file").unwrap();
    let make=Op::CreatePrim{path:path.clone(),prim_type:Some(PrimType::ASSET),specifier:Specifier::Def,index:None};
    stage.transact(&AuthorId::system(),"source", |tx| tx.apply(make).map(drop)).unwrap();
    let view=stage.prim(&path).unwrap();
    let run=|| std::hint::black_box(footage_facts(std::hint::black_box(&view)));
    for _ in 0..2000 {run();}
    for _ in 0..3 {
        let start=std::time::Instant::now();
        for _ in 0..100000 {run();}
        println!("ns per source {:.2}",start.elapsed().as_nanos() as f64 / 100000.);
    }
}
