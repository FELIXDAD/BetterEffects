#[path="crates/bae-aex-host/src/testing.rs"]
#[allow(dead_code)]
mod testing;
fn main() {
    for name in ["Mint", "Maple", "Mango"] {
        let path = std::path::PathBuf::from("samples").join(format!("{name}.aex"));
        testing::effect_aex(&path, &format!("BAE {name}"), name, 1, &[&format!("bae-test-{name}.dll")]);
    }
}
