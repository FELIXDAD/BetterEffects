//! Unsupported registrations must fail without taking down the effect.

mod install;

#[test]
fn only_supported_registrations_succeed() {
    let folder = tempfile::tempdir().unwrap();
    install::install_as(folder.path(), "registration_answers", "Probe", "BAE Probe");
    let file = if cfg!(windows) {
        "Probe.aex"
    } else {
        "Probe.plugin"
    };
    let output = std::process::Command::new(install::RUNNER)
        .arg("try")
        .arg(folder.path().join(file))
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&output.stderr);
    let frames = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{frames}\n{log}");
    for name in [
        "AEGP_RegisterArtisan",
        "AEGP_RegisterInteractiveArtisan",
        "AEGP_RegisterTracker",
        "AEGP_RegisterImportFlavorFileTypes",
        "AEGP_RegisterImportFlavorImportCallbacks",
    ] {
        let expected = format!(
            "answer {name} {} {}",
            after_effects_sys::A_Err_PARAMETER,
            after_effects_sys::PF_Err_INVALID_CALLBACK
        );
        assert!(log.contains(&expected), "{expected}\n{log}");
        let warning = format!("callback not provided: {name}");
        assert_eq!(log.matches(&warning).count(), 1, "{log}");
    }
    assert!(
        log.contains("answer AEGP_RegisterImportFlavor 0 0 true"),
        "{log}"
    );
    assert!(log.contains("missing extension 3"), "{log}");
}
