use bae_app::AppBuilder;
use bae_effects::{EffectsModule, registries::EffectRegistries};
use bae_motion::MotionModule;
fn main() {
    let parallel = std::env::args().nth(1).unwrap() == "new";
    let now = std::time::Instant::now();
    if parallel {
        let _ = std::thread::Builder::new()
            .name("effect definitions".into())
            .spawn(bae_effects::builtins);
    }
    let mut builder = AppBuilder::new();
    if parallel {
        builder.add_module(MotionModule).add_module(EffectsModule);
    } else {
        builder.add_module(EffectsModule).add_module(MotionModule);
    }
    let app = builder.build();
    let elapsed = now.elapsed();
    let published = app.resource::<EffectRegistries>().unwrap();
    let defs = app.get_registry::<bae_model::EffectDef>().unwrap();
    assert!(std::sync::Arc::ptr_eq(&defs, &published.defs));
    assert_eq!(defs.len(), 382);
    let commands = app.get_registry::<dyn bae_model::DynCommand>().unwrap();
    assert!(commands.contains("effect.apply"));
    assert!(published.def("ADBE Gaussian Blur 2").is_some());
    println!("modules parallel={parallel} defs={} commands={} elapsed_us={}", defs.len(), commands.len(), elapsed.as_micros());
}
