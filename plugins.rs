#[path="crates/bae-aex-host/src/testing.rs"]
#[allow(dead_code)]
mod testing;
fn main() {
    for name in ["Mint", "Maple", "Mango"] {
        let path = std::path::PathBuf::from("samples").join(format!("{name}.aex"));
        let missing = if name == "Maple" { "bae-test-color-correction-and-compositing-runtime-for-Maple-x64.dll".to_owned() } else { format!("bae-test-{name}.dll") };
        testing::effect_aex(&path, &format!("BAE {name}"), name, 1, &[&missing]);
    }
    std::fs::rename("samples/Mango.aex", "samples/Mango - Camera Lens and Film Color Correction Professional Edition.aex").unwrap();
}
