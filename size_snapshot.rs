//! Snapshot both sides of AE's registration adjustments and the full bilingual catalog.
fn main() {
    let start = std::time::Instant::now();
    let effects = bae_effects::builtins();
    if std::env::args().len() > 1 { eprintln!("{} effects in {} us", effects.len(), start.elapsed().as_micros()); }
    if std::env::args().len() == 1 {
        for effect in effects {
            println!("{}", serde_json::to_string(&(effect.def(), effect.registered_def(), format!("{:?}", effect.info))).unwrap());
        }
    }
}
