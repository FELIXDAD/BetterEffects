//! Reading the queue during SmartFX must not try to edit the project.
mod install;

#[test]
fn smartfx_queue_answers_match_ae_26_during_setup_and_render() {
    let folder = tempfile::tempdir().unwrap();
    install::install_as(folder.path(), "queue_state", "Queue", "BAE Queue State");
    let plugin = folder.path().join(if cfg!(windows) {
        "Queue.aex"
    } else {
        "Queue.plugin"
    });
    let output = std::process::Command::new(install::RUNNER)
        .env("BAE_EXAMINER", folder.path())
        .args(["try", "--frames", "64x64x1"])
        .arg(plugin)
        .output()
        .unwrap();
    let log = std::fs::read_to_string(folder.path().join("answers.tsv")).unwrap_or_default();
    assert!(
        output.status.success(),
        "{}\n{}\n{log}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    for when in ["GLOBAL_SETUP", "PARAMS_SETUP"] {
        assert!(log.contains(&format!("\t{when}\t0\tstate 0 ")), "{log}");
    }
    for when in ["SMART_PRE_RENDER", "SMART_RENDER"] {
        assert!(log.contains(&format!("\t{when}\t3\tstate 9 ")), "{log}");
    }
}
