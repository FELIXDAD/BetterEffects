#[path = "../tests/common/mod.rs"]
mod common;
use common::{config, start};
fn main() {
    tracing_subscriber::fmt()
        .with_ansi(false)
        .with_max_level(tracing::Level::INFO)
        .init();
    let d = tempfile::tempdir().unwrap();
    let h = start(config(d.path()));
    for role in ["writer", "reader", "partial"] {
        let r = std::process::Command::new(std::env::var("CURRENT").unwrap())
            .args(["hub", "335", role])
            .arg(d.path())
            .arg(h.local_addr().to_string())
            .env("PREFIX", d.path().join("prefix"))
            .status()
            .unwrap();
        assert!(r.success(), "{role} {r:?}");
    }
    h.shutdown();
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    println!(
        "RESULT server={} {}",
        env!("CARGO_PKG_VERSION"),
        status
            .lines()
            .find(|line| line.starts_with("VmHWM:"))
            .unwrap()
    );
}
