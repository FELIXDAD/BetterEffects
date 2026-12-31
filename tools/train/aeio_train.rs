//! Windows-only fixtures for the AEIO integration checks.
mod install;
use bae_aex_host::ipc::Runner;
use std::path::{Path, PathBuf};

#[test]
fn install_the_train_reader_and_its_audio_entry() {
    let reader = PathBuf::from(std::env::var_os("BAE_AEX_TEST_READER").unwrap());
    let pulse = PathBuf::from(std::env::var_os("BAE_AEX_TEST_PULSE").unwrap());
    let alpha = PathBuf::from(std::env::var_os("BAE_AEX_TEST_UNLABELED").unwrap());
    assert_eq!(
        install::install_entry(alpha.parent().unwrap(), "aeio_reader", Some("AlphaMain")),
        alpha
    );
    assert_eq!(
        install::install(reader.parent().unwrap(), "aeio_reader", true),
        reader
    );
    assert_eq!(
        install::install_entry(pulse.parent().unwrap(), "aeio_reader", Some("AudioMain")),
        pulse
    );
}

#[test]
fn the_unlabeled_input_really_omits_the_tag() {
    let dir = tempfile::tempdir().unwrap();
    let plugin = install::install_entry(dir.path(), "aeio_reader", Some("AlphaMain"));
    let mut runner = Runner::start_for(Path::new(install::RUNNER), &plugin).unwrap();
    let module = runner.file_formats(&plugin).unwrap().remove(0);
    assert_eq!(module.extensions, ["b3n"]);
    let path = dir.path().join("unlabeled.b3n");
    std::fs::write(&path, b"BAE3............").unwrap();
    let (id, info) = runner.open_file(&module, &path).unwrap();
    assert_eq!(info.depth, 32);
    assert_eq!(info.alpha, None);
    runner.close_file(id).unwrap();
}
