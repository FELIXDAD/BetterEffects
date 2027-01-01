
#[test]
fn output_control_fits_when_the_native_dialog_resizes() {
    // Real Shell layout on the disposable desktop, without opening the full application.
    let folder = tempfile::tempdir().unwrap();
    std::fs::create_dir(folder.path().join("Existing")).unwrap();
    let request = bae_ui::files::SaveRequest {
        title: "Native sizing test".into(),
        directory: Some(folder.path().to_owned()),
        file_name: "test.gif".into(),
        filters: vec![("Animated GIF".into(), vec!["gif".into()])],
    };
    let mut resize = std::process::Command::new("python")
        .arg("-u").arg(std::env::var("RESIZE_SCRIPT").unwrap()).spawn().unwrap();
    assert!(output(None, &request, "Existing", true).unwrap().is_none());
    assert!(resize.wait().unwrap().success());
}
