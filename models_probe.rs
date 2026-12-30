use std::{path::Path, time::Instant};
fn main() {
    let root = Path::new("crates/bae-render/tests/models");
    for (ext,model) in [("fbx", "box_cm"),("glb", "box")] {
        let paths=[model,"skin","shape_key","skin_turned","shape_key_half"].map(|m| root.join(format!("{m}.{ext}")));
        let start=Instant::now();
        let mut total=0;
        for _ in 0..300 {
            for path in &paths {
                let model = bae_render::model::load(path).unwrap();
                total+=model.parts.len();
                std::hint::black_box(model);
            }
        }
        println!("{ext} 1500 loads, {total} parts, us {}",start.elapsed().as_micros());
    }
}
