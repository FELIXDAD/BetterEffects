#[test]
fn cards_bench() {
    for n in [50, 200] {
        for cross in [false, true] {
            let mut r = renderer().unwrap();
            for scene in 0..if std::env::var("SNAPSHOT").is_ok() {
                3
            } else {
                1
            } {
                r.set_frame_cache_budget(0);
                r.set_layer_cache(None);
                let mut b = SceneBuilder::new();
                let mut comp = |name| {
                    let p = b
                        .comp(name, 960, 540, FrameRate::FPS_25, Time::ONE_SECOND)
                        .unwrap();
                    b.set(&p, "renderer", Value::Enum("advanced_3d".into()))
                        .unwrap();
                    p
                };
                let (main, red, blue) = (comp("main"), comp("red"), comp("blue"));
                let mut s = Scene {
                    b,
                    main: main.clone(),
                };
                for cell in 0..n / 10 {
                    let x = (cell % 5) as f64 * 192. + 96. + if scene == 2 { 5.25 } else { 0. };
                    let y = (cell / 5) as f64 * 135. + 67.;
                    s.solid(
                        &red,
                        &format!("r{cell}"),
                        [1., 0., 0., 1.],
                        [136, 90],
                        [x, y, if cross { 0. } else { -46. }],
                        &[
                            THREE_D,
                            (
                                "transform:rotation_y",
                                Value::Float(if cross { 45. } else { 0. }),
                            ),
                        ],
                    );
                    for i in 0..9 {
                        s.solid(
                            &blue,
                            &format!("b{cell}_{i}"),
                            [0., 0., 1., 1.],
                            [136, 90],
                            [x, y, (i as f64 - 4.) * 9.],
                            &[THREE_D],
                        );
                    }
                }
                for inner in [red, blue] {
                    let p =
                        s.b.layer(&main, inner.name(), "pre_comp", Some(&inner))
                            .unwrap();
                    s.set(
                        &p,
                        &[
                            THREE_D,
                            ("collapse_transformation", Value::Bool(true)),
                            ("transform:anchor_point", v3(480., 270., 0.)),
                            ("transform:position", v3(480., 270., 0.)),
                        ],
                    );
                }
                let stage = s.b.into_stage();
                let rc = AnimEvaluator::new(None)
                    .evaluate(&stage, &main, Time::ZERO)
                    .unwrap();
                let snapshot = std::env::var("SNAPSHOT").ok();
                for frame in 0..if snapshot.is_some() { 1 } else { 35 } {
                    let t = std::time::Instant::now();
                    let f = r.render_frame(&rc, &RenderRequest::full()).unwrap();
                    r.wait_idle().unwrap();
                    let wall = t.elapsed();
                    assert!(!f.from_cache);
                    if let Some(out) = &snapshot {
                        let img = r.read_rgba8(&f, OutputAlpha::Premultiplied).unwrap();
                        std::fs::write(format!("{out}-{n}-{cross}-{scene}.rgba"), img.data)
                            .unwrap();
                    }
                    let a = f.stats;
                    println!(
                        "BENCH {n} {cross} {frame} {} {} {} {} {} {}",
                        a.draws,
                        a.draw_calls,
                        a.passes,
                        a.build.as_nanos(),
                        a.encode.as_nanos(),
                        wall.saturating_sub(a.build).as_nanos()
                    );
                }
            }
        }
    }
}
