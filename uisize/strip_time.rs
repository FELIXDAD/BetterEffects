//! What `bae_ui::strip` adds to a pass: the same 25 groups of controls drawn straight and through a strip.
use bae_ui::strip::{self, Strip};
use std::time::{Duration, Instant};

const NAMES: [&str; 25] = [
    "Home", "Select", "Hand", "Zoom", "Orbit", "Pan", "Dolly", "Rotate", "Anchor", "Shape", "Cube", "Pen", "Type",
    "Brush", "Stamp", "Eraser", "Roto", "Puppet", "Axis", "Gizmo", "Snapping", "Fill", "Stroke", "Add", "Auto-Open",
];

fn group(ui: &mut egui::Ui, i: usize) {
    let _ = ui.button(NAMES[i]);
}

fn pass(ctx: &egui::Context, through: bool) -> Duration {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(3000.0, 900.0))),
        ..Default::default()
    };
    let mut took = Duration::ZERO;
    let mut out = ctx.run_ui(input, |ui| {
        ui.horizontal(|ui| {
            let right = ui.max_rect().right();
            let began = Instant::now();
            if through {
                strip::show(ui, "tools", right, &mut |ui, strip: &mut Strip| {
                    for i in 0..NAMES.len() {
                        strip.group(ui, NAMES[i], |ui| group(ui, i));
                    }
                });
            } else {
                for i in 0..NAMES.len() {
                    group(ui, i);
                }
            }
            took = began.elapsed();
        });
    });
    out.textures_delta.clear();
    took
}

#[test]
fn what_a_strip_adds() {
    let ctxs = [bae_ui::testing::ctx_with_fonts(), bae_ui::testing::ctx_with_fonts()];
    let mut all = [Vec::new(), Vec::new()];
    for n in 0..4000 {
        for (i, ctx) in ctxs.iter().enumerate() {
            let took = pass(ctx, i == 1);
            if n > 200 {
                all[i].push(took.as_nanos() as f64 / 1000.0);
            }
        }
    }
    let [straight, through] = all.map(|mut v| {
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    });
    println!("differ: 25 groups straight {straight:.1} us, through a strip {through:.1} us, {:.1} us more", through - straight);
}
