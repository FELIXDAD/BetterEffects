/// Save the actual line segments emitted by Show Mesh in layer pixels.
#[test]
fn record_first_pin_overlay() {
    use std::{fmt::Write as _, fs};
    for kind in ["rect", "ellipse"] {
        let mut h = H::new();
        let solid = h.solid([320., 180.], [320., 180.]);
        h.run(
            "mask.create",
            json!({"layer":solid,"kind":kind,"position":[160.,90.],"size":[140.,90.]}),
        );
        h.select(&[&solid]);
        h.frame(Vec::new(), Modifiers::NONE);
        h.tools().lock().set(Tool::PuppetPosition);
        h.tools().lock().options.puppet_show_mesh = true;
        let r = h.click(320., 180., Modifiers::NONE);
        h.apply(&r);
        let fx = bae_motion::puppet::effect_on(&h.stage, &solid).unwrap();
        h.frame(Vec::new(), Modifiers::NONE);
        let origin = h.screen(160., 90.);
        let scale = (h.screen(480., 270.) - origin) / vec2(320., 180.);
        let mut record = String::new();
        let wanted = egui::Color32::from_rgba_unmultiplied(250, 215, 40, 150);
        for s in &h.shapes {
            if let egui::Shape::LineSegment { points, stroke } = &s.shape
                && stroke.color == wanted
            {
                let [a, b] = points.map(|p| (p - origin) / scale);
                writeln!(record, "{}\t{}\t{}\t{}", a.x, a.y, b.x, b.y).unwrap();
            }
        }
        let c = bae_anim::evaluate_comp(&h.stage, &h.comp, bae_model::Time::ZERO).unwrap();
        let effect = &c.layer(&solid).unwrap().effects[0];
        let pins = bae_anim::puppet::pins(&effect.children);
        let rig = bae_effects::effects::puppet::rig(
            &pins,
            bae_render::IRect::new(0, 0, 320, 180),
            |id| effect.param(id),
            10.,
            3.,
        );
        let mut raw = String::new();
        for tri in &rig.mesh.tris {
            let [a, b, c] = tri.map(|i| rig.mesh.rest[i as usize]);
            for (p, q) in [(a, b), (b, c), (c, a)] {
                writeln!(raw, "{}\t{}\t{}\t{}", p.x, p.y, q.x, q.y).unwrap();
            }
        }
        let label = std::env::var("PAIR").unwrap();
        println!(
            "overlay {label} {kind} lines {} reference {} triangles {} vertices {} stored {:?}",
            record.lines().count(),
            raw.lines().count(),
            rig.mesh.tris.len(),
            rig.mesh.rest.len(),
            h.value(&fx, "param:0006").is_some()
        );
        let target =
            std::path::PathBuf::from(std::env::var("GITHUB_WORKSPACE").unwrap()).join("pictures");
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join(format!("{label}-{kind}.tsv")), record).unwrap();
        fs::write(target.join(format!("{label}-{kind}-rig.tsv")), raw).unwrap();
    }
}
