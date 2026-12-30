//! A plug-in can tell when to use its own UI, and still render a frame.

mod install;

#[test]
fn unavailable_window_calls_fail_and_are_named_once() {
    let folder = tempfile::tempdir().unwrap();
    let plugin = install::install(folder.path(), "window_answers", false);
    let output = std::process::Command::new(install::RUNNER)
        .arg("try")
        .arg(plugin)
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&output.stderr);
    let frames = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{frames}\n{log}");
    for name in [
        "AEGP_ShowHideAllFloaters",
        "PF_SaveBackgroundState",
        "PF_ForceForeground",
        "PF_RestoreBackgroundState",
        "PF_CreateNewAppProgressDialog",
        "PF_AppProgressDialogUpdate",
        "PF_DisposeAppProgressDialog",
    ] {
        let reply = format!(
            "answer {name} {}",
            after_effects_sys::PF_Err_INVALID_CALLBACK
        );
        assert_eq!(log.matches(&reply).count(), 2, "{name}\n{log}");
        let warning = format!("callback not provided: {name}");
        assert_eq!(log.matches(&warning).count(), 1, "{name}\n{log}");
    }
    assert_eq!(log.matches("empty handle true").count(), 2, "{log}");
    assert_eq!(
        log.matches("answer PF_RefreshAllWindows 0").count(),
        2,
        "{log}"
    );
    assert!(log.contains("answer PF_GetFontStyleSheet 0"), "{log}");
    assert!(log.contains("font size 11"), "{log}");
}
