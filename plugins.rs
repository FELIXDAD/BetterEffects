#[path="crates/bae-aex-host/src/testing.rs"]
#[allow(dead_code)]
mod testing;
fn main() {
    let base = std::path::PathBuf::from("ae-apps/Adobe");
    for year in [2025, 2026] {
        let app = base.join(format!("Adobe After Effects {year}/Support Files"));
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(app.join("AfterFX.exe"), b"").unwrap();
        for n in 0..250 {
            let name = format!("Fixture{n:03}");
            let path = app.join(format!("Plug-ins/Test/{name}.aex"));
            let version = if n == 0 && year == 2026 { 2 } else { 1 };
            testing::effect_aex(&path, &format!("Fixture {n:03}"), &name, version, &[]);
        }
    }
}
