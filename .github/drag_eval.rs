#[test]
fn feedback_drag_evaluation() {
    use bae_model::{AuthorId, Op};
    let mut stage = Stage::new();
    let author = AuthorId::new("user:test").unwrap();
    let comp = PrimPath::new("/c").unwrap();
    let mut paths = Vec::new();
    stage
        .transact(&author, "build", |tx| {
            for (path, kind) in [("/c", PrimType::COMP), ("/c/layers", PrimType::FOLDER)] {
                tx.apply(Op::CreatePrim {
                    path: PrimPath::new(path)?,
                    specifier: Default::default(),
                    prim_type: Some(kind),
                    index: None,
                })?;
            }
            for i in 0..1000 {
                let path = PrimPath::new(&format!("/c/layers/a{i}"))?;
                tx.apply(Op::CreatePrim {
                    path: path.clone(),
                    specifier: Default::default(),
                    prim_type: Some(PrimType::LAYER),
                    index: None,
                })?;
                paths.push(path);
            }
            Ok::<_, bae_model::ModelError>(())
        })
        .unwrap();
    for n in [0, 1, 1000] {
        let mut e = Evaluator::new();
        let ct = Time::from_seconds(3.);
        let first = e.evaluate_comp_shared(&stage, &comp, ct).unwrap();
        assert_eq!(first.layers.len(), 1000);
        drop(first);
        let mut samples = Vec::new();
        for step in 0..37 {
            let d = Time::from_seconds((step as f64 + 1.) / 60.);
            let mut changes = Vec::new();
            for path in &paths[..n] {
                for (attr, t) in [
                    ("start_time", d),
                    ("in_point", d),
                    ("out_point", d + Time::from_seconds(10.)),
                ] {
                    changes.push(AttrOverride {
                        prim: path.clone(),
                        attr: attr.into(),
                        spec: AttrSpec::with_value(Value::Time(t)),
                    });
                }
            }
            let start = std::time::Instant::now();
            e.set_overrides(changes);
            let frame = e.evaluate_comp_shared(&stage, &comp, ct).unwrap();
            let elapsed = start.elapsed().as_nanos();
            if step >= 6 {
                samples.push(elapsed);
            }
            if step == 36 {
                eprintln!(
                    "CHANGED {}",
                    frame
                        .layers
                        .iter()
                        .filter(|l| l.timing.start_time == d)
                        .count()
                );
            }
        }
        samples.sort_unstable();
        eprintln!(
            "EVAL selected={n} median_us={} p95_us={}",
            samples[15] / 1000,
            samples[29] / 1000
        );
    }
}
