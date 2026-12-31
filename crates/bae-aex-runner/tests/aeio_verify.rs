//! Discovery and use happen in separate processes. The module registered
//! on a plug-in's stack is still callable after its entry point returns.
mod install;

use bae_aex_host::ipc::Runner;
use install::{RUNNER, install};
use std::path::Path;

#[test]
fn the_same_runner_verifies_multiple_files_after_startup() {
    let dir = tempfile::tempdir().unwrap();
    let plugin = install(dir.path(), "aeio_reader", true);
    let mut runner = Runner::start_for(Path::new(RUNNER), &plugin).unwrap();
    let formats = runner.file_formats(&plugin).unwrap();
    let [reader] = &formats[..] else {
        panic!("{formats:?}")
    };
    let id = runner.pid();
    let path = dir.path().join("三帧.b3f");
    std::fs::write(&path, [0; 16]).unwrap();
    assert!(!runner.verify_file(reader, &path).unwrap());
    std::fs::write(&path, b"BAE3red!grn!blu!").unwrap();
    assert!(runner.verify_file(reader, &path).unwrap());
    let mut stale = reader.clone();
    stale.signature = -1;
    assert!(runner.verify_file(&stale, &path).is_err());
    stale = reader.clone();
    stale.index = 1;
    assert!(runner.verify_file(&stale, &path).is_err());
    assert!(runner.verify_file(reader, &path).unwrap());
    assert_eq!(id, runner.pid());
}
