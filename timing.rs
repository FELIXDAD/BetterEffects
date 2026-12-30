
#[test]
fn feedback_puppet_overlay_cost() {
    let mut h = H::new();
    let solid = h.solid([400.0, 250.0], [320.0, 180.0]);
    h.select(&[&solid]);
    h.frame(Vec::new(), Modifiers::NONE);
    h.tools().lock().set(Tool::PuppetPosition);
    for column in 0..5 {
        for row in 0..4 {
            let press = h.click(200.0 + column as f64 * 60.0, 105.0 + row as f64 * 50.0, Modifiers::NONE);
            h.apply(&press);
            h.frame(Vec::new(), Modifiers::NONE);
        }
    }
    let effects = bae_motion::effect::effects_of(&h.stage, &solid);
    assert_eq!(bae_motion::puppet::pins_of(&h.stage, &effects[0]).len(), 20);
    let at = std::time::Instant::now();
    for _ in 0..80 {
        std::hint::black_box(h.frame(Vec::new(), Modifiers::NONE));
    }
    eprintln!("20 pins, 80 composition frames: {} us/frame", at.elapsed().as_micros() / 80);
}
