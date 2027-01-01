
#[test]
#[ignore = "benchmark"]
fn graph_cost_with_expression_600() {
    let mut h = H::new();
    h.tessellate = true;
    let keys: Vec<_> = (0..600)
        .map(|i| (f64::from(i) / 60., float(f64::from(i % 90))))
        .collect();
    h.keys(ROT, &keys);
    h.run("attr.set_expression", json!({"path":h.layer,"attr":ROT,"source":"value*2"}));
    let mut tl = h.graph();
    tl.graph_editor().settings.post_expressions.insert((h.layer.clone(), ROT.into()));
    tl.graph_editor().settings.graph_type = crate::graph::GraphType::Speed;
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert_eq!(h.spec(ROT).keyframes.len(), 600);
    let from = key_pos(&mut tl, &h.key(ROT, 4.), 0);
    h.frame(&mut tl, vec![Event::PointerMoved(from)], Modifiers::NONE);
    for drag in [false, true] {
        if drag {
            h.frame(
                &mut tl,
                vec![button(from, true, Modifiers::NONE)],
                Modifiers::NONE,
            );
        }
        let mut frames = Vec::new();
        for i in 0..28 {
            let at = from + vec2(0., -10. - (i % 30) as f32);
            let start = std::time::Instant::now();
            h.frame(&mut tl, vec![Event::PointerMoved(at)], Modifiers::NONE);
            if i >= 4 {
                frames.push(start.elapsed());
            }
        }
        if drag {
            assert!(h.session().lock().key_preview.is_some());
            let r = h.frame(
                &mut tl,
                vec![button(from - vec2(0., 39.), false, Modifiers::NONE)],
                Modifiers::NONE,
            );
            assert_eq!(r.invocations.len(), 1);
        }
        frames.sort_unstable();
        let ms = |i: usize| frames[i].as_secs_f64() * 1000.;
        eprintln!(
            "PERF EXPR 600 drag={drag} p50={:.3} p95={:.3} ms/frame",
            ms(12),
            ms(22)
        );
    }
}
