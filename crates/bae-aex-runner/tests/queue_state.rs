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

/// AE 26.2.1: register, deregister and register again. No session is
/// created just by attaching the listener. Never invent IDs to probe it.
#[test]
fn the_monitor_accepts_a_listener_again_after_removal() {
    use bae_aex_host::ipc::Runner;
    use std::path::Path;
    let folder = tempfile::tempdir().unwrap();
    let plugin = install::install(folder.path(), "queue_monitor", true);
    std::fs::write(
        folder.path().join("examiner-folder.txt"),
        folder.path().to_str().unwrap(),
    )
    .unwrap();
    let mut runner = Runner::start(Path::new(install::RUNNER)).unwrap();
    let (sent, received) = std::sync::mpsc::channel();
    runner.set_service("io", move |call, _| {
        assert_eq!(call.path, "io/queue");
        assert_eq!(call.op, bae_aex_host::service::Op::Subscribe);
        sent.send(call.data.as_bool().unwrap()).unwrap();
        Ok((serde_json::Value::Null, None))
    });
    assert!(runner.stay(&plugin, 0).unwrap().idle);
    assert_eq!(received.try_iter().collect::<Vec<_>>(), [true, false, true]);
    let answers = std::fs::read_to_string(folder.path().join("answers.tsv")).unwrap();
    let calls = answers
        .lines()
        .map(|line| {
            let (call, id) = line.rsplit_once('\t').unwrap();
            assert!(id.parse::<i32>().unwrap() > 0);
            call
        })
        .collect::<Vec<_>>();
    assert_eq!(
        calls,
        [
            "AEGP_RegisterListener\tqueue\tstart\t0",
            "AEGP_DeregisterListener\tqueue\tstart\t0",
            "AEGP_RegisterListener\tqueue\tagain\t0",
        ]
    );
}
