#[test]
fn paired_closed_menu_cost() {
    use egui::{Id, RawInput, Rect, Sense, pos2, vec2};
    let ctx = crate::testing::ctx_with_fonts();
    let mut samples = [Vec::new(), Vec::new()];
    for frame in 0..2080 {
        let version = usize::from(matches!(frame % 4, 1 | 2));
        let start = std::time::Instant::now();
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(900., 4200.))),
                ..Default::default()
            },
            |ui| {
                for i in 0..200 {
                    let r = ui.interact(
                        Rect::from_min_size(pos2(0., 20. * i as f32), vec2(180., 19.)),
                        Id::new(i),
                        Sense::click_and_drag(),
                    );
                    let mut closed = |_: &mut Ui| -> () { unreachable!() };
                    if version == 0 {
                        // Same entry point as the train immediately before the press feature.
                        show_popup(context_popup(&r), &mut closed);
                    } else {
                        context_menu(&r, &mut closed);
                    }
                }
            },
        );
        out.textures_delta.clear();
        if frame >= 80 {
            samples[version].push(start.elapsed().as_nanos());
        }
    }
    for (name, times) in ["before", "after"].into_iter().zip(&mut samples) {
        times.sort_unstable();
        println!(
            "200 closed menus {name} n={} median_ns={} p95_ns={}",
            times.len(),
            times[499],
            times[949]
        );
    }
    let factor = samples[1][499] as f64 / samples[0][499] as f64;
    println!("paired median factor = {factor:.5}");
}
