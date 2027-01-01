#[test]
#[ignore]
fn measure018_scroll_the_full_cjk_timeline_on_windows() {
    use crate::timeline::ROW_H;
    use std::time::Instant;
    fn median(values: &mut [f64]) -> f64 {
        values.sort_by(f64::total_cmp);
        values[values.len() / 2]
    }
    let mut h = H::new();
    h.tessellate = true;
    for i in 1..200 {
        h.run(
            "layer.create",
            json!({"comp":h.comp,"kind":"solid","name":format!("图层、合成、时间轴 测试 {i:03}")}),
        );
    }
    assert_eq!(query::comp_layers(&h.stage, &h.comp).len(), 200);
    let mut open_costs = [Vec::new(), Vec::new()];
    let mut scroll_costs = [Vec::new(), Vec::new()];
    for trial in 0..3 {
        let mut panels = Vec::new();
        for snap in [false, true] {
            let ctx = egui::Context::default();
            bae_ui::theme::apply(&ctx);
            let mut defs = bae_ui::theme::ui_font_definitions();
            assert!(defs.font_data.values().any(|f| f.snap_small_glyphs));
            for data in defs.font_data.values_mut() {
                if data.snap_small_glyphs {
                    std::sync::Arc::make_mut(data).snap_small_glyphs = snap;
                }
            }
            ctx.set_fonts(defs);
            h.ctx = ctx.clone();
            let mut ready = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.label("时间轴");
            });
            ready.textures_delta.clear();
            panels.push((ctx, TimelinePanel::default(), Vec::new(), Vec::new()));
        }
        let mut initial = vec![];
        let mut advanced = vec![];
        // A single paired traversal. Alternate frame order and omit setup,
        // layer creation, font lookup and any screen capture from the timers.
        for frame in 0..=120 {
            for pass in 0..2 {
                let mode = (pass + frame + trial) % 2;
                let (ctx, tl, costs, counts) = &mut panels[mode];
                h.ctx = ctx.clone();
                tl.pan_rows = Some(frame as f32 * ROW_H);
                let start = Instant::now();
                h.frame(tl, vec![], Modifiers::NONE);
                let micros = start.elapsed().as_secs_f64() * 1e6;
                counts.push(ctx.fonts(|f| f.num_galleys_in_cache()));
                let top = tl.last_bars.first().unwrap().0.clone();
                if frame == 0 {
                    initial.push(top.clone());
                    open_costs[mode].push(micros);
                    println!("RESULT open snap={mode} first={top} us={micros:.2}");
                } else {
                    costs.push(micros);
                    if frame == 120 {
                        advanced.push(top.clone());
                    }
                }
                if frame % 40 == 0 {
                    println!(
                        "RESULT snap={mode} frame={frame} top={top} offset={} cache={}",
                        tl.rows_offset,
                        counts.last().unwrap()
                    );
                }
            }
        }
        assert_eq!(initial[0], initial[1]);
        assert_eq!(advanced[0], advanced[1]);
        assert_ne!(advanced[0], initial[0]);
        assert!(panels[0].1.rows_offset > 100. * ROW_H);
        println!(
            "RESULT cache trial={trial} max {:?} {:?}",
            panels[0].3.iter().max(),
            panels[1].3.iter().max()
        );
        assert_eq!(panels[0].3, panels[1].3);
        for (mode, (_, _, mut times, _)) in panels.into_iter().enumerate() {
            scroll_costs[mode].push(median(&mut times));
            println!(
                "RESULT scroll snap={mode} frames={} median-us={:.2}",
                times.len(),
                median(&mut times)
            );
        }
    }
    for i in [0, 1] {
        println!(
            "RESULT compare snap={i} open-us={:.2} scroll-us={:.2}",
            median(&mut open_costs[i]),
            median(&mut scroll_costs[i])
        );
    }
}
