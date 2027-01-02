//! AE 26.2.1 arm64, BAE Three v2. InitInSpecFromFile acquired IO In v8.
//! AEGP_SetInSpecDimensions, AEGP_SetInSpecDepth, AEGP_SetInSpecNativeFPS,
//! AEGP_SetInSpecDuration and AEGP_SetInSpecAlphaLabel all returned zero.
//! AEGP_GetInSpecFilePath returned zero and a handle. The first
//! AEGP_SetInSpecOptionsHandle returned zero and no displaced handle.
//! BAE Three v3 got a non-null AEGP_GetInSpecOptionsHandle and zero in
//! FlattenOptions and DrawSparseFrame. Reopening kept all three frames.
mod install;

use bae_aex_host::ipc::Runner;
use install::{RUNNER, install};
use std::path::Path;

#[test]
fn the_reader_opens_two_files_and_keeps_working_after_a_bad_file() {
    let dir = tempfile::tempdir().unwrap();
    let plugin = install(dir.path(), "aeio_reader", true);
    let mut runner = Runner::start_for(Path::new(RUNNER), &plugin).unwrap();
    let formats = runner.file_formats(&plugin).unwrap();
    let reader = &formats[0];
    let one = dir.path().join("三帧.b3f");
    let two = dir.path().join("another.b3f");
    std::fs::write(&one, b"BAE3red!grn!blu!").unwrap();
    std::fs::write(&two, b"BAE3").unwrap();
    let (a, info) = runner.open_file(reader, &one).expect("open AEIO input");
    assert_eq!(info.size, [65, 33]);
    assert_eq!(info.depth, 32);
    assert_eq!(info.fps, 24 << 16);
    assert_eq!(info.duration, (3, 24));
    assert_eq!(
        info.alpha.unwrap().kind,
        after_effects_sys::AEIO_Alpha_STRAIGHT as u8
    );
    assert!(runner.open_file(reader, &two).is_err());
    std::fs::write(&two, b"BAE3red!grn!blu!").unwrap();
    let (b, second) = runner.open_file(reader, &two).unwrap();
    assert_ne!(a, b);
    assert_eq!(second, info);
    runner.close_file(a).unwrap();
    assert!(runner.close_file(a).is_err());
    runner.close_file(b).unwrap();
}
