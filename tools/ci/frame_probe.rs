#[test]
#[ignore = "directed same-machine performance comparison"]
fn measure018_paint_cost_with_two_hundred_layers() {
    use std::time::Instant;
    fn median(t: &mut [f64]) -> f64 {
        t.sort_by(f64::total_cmp);
        t[t.len() / 2]
    }
    let (mut h, mut tl) = shared();
    h.painted_text = None;
    h.tessellate = true;
    let layers = vec![json!({"comp":h.comp,"kind":"solid"}); 199];
    h.run("layer.create_many", json!({"layers":layers}));
    assert_eq!(query::comp_layers(&h.stage, &h.comp).len(), 200);
    for _ in 0..8 {
        h.frame(&mut tl, vec![], Modifiers::NONE);
    }
    let layer = tl.last_bars[1].0.clone();
    let mut stationary = vec![];
    let mut active = vec![];
    for trial in 0..3 {
        let delta = if trial == 1 { -SEC } else { SEC };
        for moving in [false, true] {
            if moving {
                remote(
                    &mut h,
                    "layer.shift_time",
                    json!({"layers":[layer], "delta":delta}),
                );
            }
            let mut samples = vec![];
            for frame in 0..12 {
                let t = Instant::now();
                h.frame(&mut tl, vec![], Modifiers::NONE);
                samples.push(t.elapsed().as_secs_f64() * 1000.);
                if moving && frame == 1 {
                    let goal = tl
                        .last_bars
                        .iter()
                        .find(|(p, _)| p == &layer)
                        .unwrap()
                        .1
                        .center();
                    assert!(tl.motion_anchor(&layer, None, goal).is_some());
                }
            }
            let first = samples[0];
            let typical = median(&mut samples);
            println!(
                "RESULT trial={trial} layers=200 moving={moving} visible={} first={first:.4}ms median={typical:.4}ms",
                tl.last_bars.len()
            );
            if moving {
                active.push(typical);
            } else {
                stationary.push(typical);
            }
            for _ in 0..8 {
                h.frame(&mut tl, vec![], Modifiers::NONE);
            }
        }
    }
    let delta = median(&mut active) - median(&mut stationary);
    println!(
        "RESULT 200 layer stationary {:.4} active {:.4} ms",
        stationary[1], active[1]
    );
    println!("RESULT 200 layer active overhead {delta:.4} ms");
    assert!(delta <= 0.3);
}
