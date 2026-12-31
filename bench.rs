
#[test]
fn gizmo_paint_cost() {
    use crate::viewer::gizmo3d::{Gizmo,Part,Style};
    let mut h = H::new();
    let l = h.solid([180.0,120.0],[320.0,180.0]);
    h.run("attr.set", json!({"path":l,"attr":"three_d","value":{"type":"bool","value":true}}));
    h.select(&[&l]);
    for orientation in [[0.,0.,0.],[20.,30.,15.]] {
        h.run("attr.set",json!({"path":l,"attr":"transform:orientation","value":{"type":"vec3","value":orientation}}));
        h.frame(Vec::new(), Modifiers::NONE);
        let scene = bae_anim::evaluate_comp(&h.stage,&h.comp,bae_model::Time::ZERO).unwrap();
        let v = h.viewer.last_view.unwrap();
        let g = Gizmo::of(scene.layer(&l).unwrap(),&v,crate::tools::AxisMode::Local).unwrap();
        for active in [None,Some(Part::Ring(1))] {
            let mut times = Vec::new();
            for _ in 0..3 {
                let _ = h.ctx.run_ui(egui::RawInput::default(),|ui|{
                    let start = std::time::Instant::now();
                    for _ in 0..1000 { g.paint(ui.painter(),&v,Style::Universal,active); }
                    times.push(start.elapsed().as_nanos()/1000);
                });
            }
            times.sort();
            println!("paint ns {orientation:?} {active:?} {times:?}");
        }
    }
}
