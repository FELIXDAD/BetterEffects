
#[test]
fn footage_idle_panel_cost() {
    let h = Harness::new();
    let mut effects = crate::effects::browser::EffectsPanel::default();
    let mut project = ProjectPanel::default();
    let mut frame = || {
        h.frame("effects", &mut effects, vec![]);
        h.frame("project", &mut project, vec![]);
    };
    for _ in 0..15 { frame(); }
    let mut values = Vec::new();
    for _ in 0..250 {
        let start = std::time::Instant::now();
        frame();
        values.push(start.elapsed().as_nanos());
    }
    values.sort_unstable();
    println!("empty extension list, effects and project per frame: p50={} ns p95={} ns", values[125], values[237]);
}
