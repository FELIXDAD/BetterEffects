#[cfg(test)]
#[test]
fn time_idle_numbers() {
    let ctx=crate::testing::ctx_with_fonts();
    crate::clicks::split_passes(&ctx);
    let mut nums=[43.;64];
    let mut frame=||{
        let raw=egui::RawInput{
            screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.,2300.))),
            ..Default::default()
        };
        let mut out=ctx.run_ui(raw,|ui|{
            for n in &mut nums {
                ui.add(HotNumber::new(n).decimals(1));
            }
        });
        out.textures_delta.clear();
    };
    for _ in 0..24 {frame()}
    let mut samples=Vec::new();
    for _ in 0..401 {
        let start=std::time::Instant::now();
        frame();
        samples.push(start.elapsed().as_nanos());
    }
    samples.sort();
    eprintln!("64 idle numbers, debug, median={}ns p95={}ns",samples[200],samples[380]);
}
