
#[test]
fn menu_closed_cost() {
    use egui::{Id, RawInput, Rect, Sense, pos2, vec2};
    let ctx = crate::testing::ctx_with_fonts();
    let mut samples = Vec::new();
    for frame in 0..110 {
        let start = std::time::Instant::now();
        let mut out = ctx.run_ui(RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(900.,4200.))),
            ..Default::default()
        }, |ui| {
            for i in 0..200 {
                let r = ui.interact(Rect::from_min_size(pos2(0.,20.*i as f32),vec2(180.,19.)),Id::new(i),Sense::click_and_drag());
                context_menu(&r,&mut |_| unreachable!());
            }
        });
        out.textures_delta.clear();
        if frame >= 10 {samples.push(start.elapsed().as_micros());}
    }
    samples.sort_unstable();
    println!("200 closed menus median_us={} p95_us={}",samples[49],samples[94]);
}
