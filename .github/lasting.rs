//! A missing extension is an ordinary error, even with tracing on.
mod install;

#[test]
fn the_last_reserved_slot_keeps_the_next_frame_working() {
    let dir = tempfile::tempdir().unwrap();
    install::install_as(dir.path(), "asks_for_more", "More", "BAE More");
    let file = if cfg!(windows) {
        "More.aex"
    } else {
        "More.plugin"
    };
    let plugin = dir.path().join(file);
    let mut runner = std::process::Command::new(install::RUNNER);
    runner.args(["try", "--frames", "64x64x2"]).arg(plugin);
    if cfg!(windows) || cfg!(target_os = "macos") {
        runner.env("BAE_AEX_TRACE", "calls");
    }
    let result = runner.output().unwrap();
    let output = String::from_utf8_lossy(&result.stdout);
    let log = String::from_utf8_lossy(&result.stderr);
    assert!(
        result.status.success() && output.contains("rendered 64×64"),
        "{output}\n{log}"
    );
    for table in ["PF Handle Suite #13", "SP Basic Suite #14", "in_data.utils #"] {
        let message = format!("callback not provided: {table}");
        assert_eq!(log.matches(&message).count(), 1, "{log}");
    }
}
