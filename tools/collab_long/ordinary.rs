fn position(actor: usize, k: usize) -> Value {
    Value::Vec3([100. + k as f64, 200. + (actor * 210 + k) as f64, 0.])
}

#[test]
fn everyday() {
    let mut r = Room::new(2);
    let paths = [solid(&mut r.docs[0]), solid(&mut r.docs[0])]
        .map(|v| v.as_str().unwrap().parse::<PrimPath>().unwrap());
    r.start(0);
    r.start(1);
    r.settle(true);
    measure("begin");
    let started = Instant::now();
    let mut k = 0;
    for second in 1..=720usize {
        while k < second * 200 / 720 {
            k += 1;
            for (i, d) in r.docs.iter_mut().enumerate() {
                let key = SetKeyParams {
                    path: paths[i].clone(),
                    attr: "transform:position".into(),
                    time: Time(k as i64 * T),
                    keyframe: bae_model::Keyframe::linear(position(i, k)),
                };
                d.project
                    .stage
                    .transact(&d.author, "move", |tx| SetKey.run(tx, key))
                    .unwrap();
            }
        }
        let end = started + Duration::from_secs(second as u64);
        loop {
            r.pump();
            if Instant::now() >= end {
                break;
            }
        }
        if second % 60 == 0 {
            let marks = [mark(&r.docs[0]), mark(&r.docs[1])];
            cut();
            r.recoveries.push(Recovery {
                at: Instant::now(),
                marks,
                online: [None; 2],
                data: [None; 2],
                history: [None; 2],
            });
            r.stats("ordinary");
            r.diagnose();
        }
    }
    assert_eq!(k, 200);
    r.settle(false);
    r.stats("two");
    let [_, _, _, _, _, _, retries, cuts, closed, _, _] = measure("stats");
    assert_eq!((cuts, closed), (12, 24));
    assert!(retries > 0);
    for (actor, d) in r.docs.iter().enumerate() {
        for (i, path) in paths.iter().enumerate() {
            let layer = d.stage().prim(path).unwrap();
            let attr = layer.attr("transform:position").unwrap();
            assert_eq!(attr.keyframes.len(), 200);
            for k in 1..=200 {
                let key = &attr.keyframes[&Time(k as i64 * T)];
                assert_eq!(key.value, position(i, k));
            }
            println!("POSITIONS actor={actor} author={i} count=200 all_match=true");
        }
    }
    println!("CHECKED two complete projects and all 400 positions");
}
