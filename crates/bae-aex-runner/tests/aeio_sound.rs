//! BAE Pulse on AE 26.2.1 / arm64, IO In v8: all four get/set pairs
//! returned zero with 48000, 2, 2, 2. GetSound used quality 1, start 0/1,
//! duration 4195004/33554432, first 0, count 6001 and an interrupt table.
//! The lossless movie held exactly 6000 signed little-endian stereo pairs.
mod install;

use bae_aex_host::ipc::{FILE_SOUND_BLOCK, Runner};
use install::{RUNNER, install_entry};
use std::path::Path;

#[test]
fn pulse_crosses_frame_boundaries_in_one_mapping() {
    let dir = tempfile::tempdir().unwrap();
    let plugin = install_entry(dir.path(), "aeio_reader", Some("AudioMain"));
    let mut runner = Runner::start_for(Path::new(RUNNER), &plugin).unwrap();
    let reader = runner.file_formats(&plugin).unwrap().remove(0);
    assert_eq!(reader.signature, i32::from_be_bytes(*b"B3au"));
    let path = dir.path().join("pulse.b3a");
    std::fs::write(&path, b"BAE3............").unwrap();
    let (id, info) = runner.open_file(&reader, &path).unwrap();
    assert!(info.stereo_pcm);
    let whole = runner.read_file_sound(id, 0, 6000).unwrap();
    assert_eq!(whole.len(), 24000);
    let address = whole.as_ptr();
    let next = runner.read_file_sound(id, 1998, 4).unwrap();
    assert_eq!(next.as_ptr(), address);
    let values: Vec<_> = next
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(i16::from_ne_bytes)
        .collect();
    assert_eq!(values, [-4096, 0, 0, 4096, 8192, 0, 0, -8192]);
    assert!(runner.read_file_sound(id, 0, FILE_SOUND_BLOCK + 1).is_err());
    assert!(runner.read_file_sound(id, u32::MAX, 1).is_err());
    assert!(runner.read_file_sound(id, 0, 0).is_err());
    assert_eq!(runner.read_file_sound(id, 0, 1).unwrap().len(), 4);
    runner.close_file(id).unwrap();
    assert!(runner.read_file_sound(id, 0, 1).is_err());
}
