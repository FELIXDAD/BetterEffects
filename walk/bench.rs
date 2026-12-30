
#[test]
fn frame_generation_cost_014() {
    use std::{hint::black_box, time::Instant};
    let mut builder = bae_app::AppBuilder::new();
    builder.add_module(bae_render::RenderModule).add_module(bae_effects::EffectsModule);
    let mut app = builder.build();
    let registry = app.registry::<dyn Effect>();
    let mut h = Harness::new();
    let (comp, ..) = h.comp_with_layers();
    h.run("layer.create",json!({"comp":comp,"kind":"text","text":"Measure"}));
    let mut used=EffectsInUse::default();
    let stage=&h.stage;
    black_box(used.version(stage,&registry));
    black_box(used.fonts(stage,bae_text::fonts_version() as u64));
    let n=1_000_000;
    for enabled in [false,true] {
        let start=Instant::now();
        for _ in 0..n {
            let effect_gen=used.version(black_box(stage),black_box(&registry));
            let font_gen=if enabled {used.fonts(black_box(stage),bae_text::fonts_version() as u64)} else {0};
            black_box((effect_gen,font_gen));
        }
        println!("with_font_check={enabled} samples={n} ns_per_frame={:.2}",start.elapsed().as_nanos() as f64 / n as f64);
    }
}
