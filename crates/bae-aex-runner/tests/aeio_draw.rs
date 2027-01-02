//! The reader writes ARGB straight into a reusable, padded mapping.
mod install;

use bae_aex_host::ipc::{Depth, FileInfo, FileTime, Runner, WORLD_SLACK};
use install::{RUNNER, install};
use std::path::Path;

#[test]
fn reject_impossible_frame_sizes_before_mapping() {
    for size in [[0, 1], [1, -1], [i32::MAX, 1], [65536, 65536]] {
        let info = FileInfo {
            size,
            ..Default::default()
        };
        assert_eq!(info.argb_bytes(), None);
    }
}

#[test]
fn read_three_frames_out_of_order_in_one_mapping() {
    check_frames([255, 0, 0, 128]);
}

#[test]
fn reading_back_the_input_spec_preserves_every_pixel_of_three_frames() {
    check_frames(*b"info");
}

fn check_frames(first: [u8; 4]) {
    let dir = tempfile::tempdir().unwrap();
    let plugin = install(dir.path(), "aeio_reader", true);
    let mut runner = Runner::start_for(Path::new(RUNNER), &plugin).unwrap();
    let readers = runner.file_formats(&plugin).unwrap();
    let path = dir.path().join("three.b3f");
    let colours = [first, [0, 255, 0, 64], [0, 0, 255, 192]];
    let mut bytes = *b"BAE3............";
    bytes[4..].copy_from_slice(colours.as_flattened());
    std::fs::write(&path, bytes).unwrap();
    let (id, info) = runner.open_file(&readers[0], &path).unwrap();
    let stride = Depth::Eight.row_bytes(65);
    let len = stride * 33;
    assert!(stride > 65 * 4);
    let memory = runner.frame_memory(len + WORLD_SLACK).unwrap();
    let at = |time| FileTime {
        start: (time, 24),
        duration: (1024, 24576),
    };
    for i in [0, 2, 1] {
        let frame = runner.read_file_frame(id, info, at(i)).unwrap();
        assert_eq!(frame.as_ptr(), memory.ptr.cast_const());
        assert_eq!(frame.len(), len);
        let [r, g, b, a] = colours[i as usize];
        for row in frame.chunks_exact(stride) {
            for (x, &pixel) in row[..65 * 4].as_chunks::<4>().0.iter().enumerate() {
                assert_eq!(pixel, [if x < 32 { 255 } else { a }, r, g, b]);
            }
        }
    }
    let other = FileInfo {
        size: [64, 33],
        ..info
    };
    assert!(runner.read_file_frame(id, other, at(0)).is_err());
    assert!(runner.read_file_frame(id, info, at(3)).is_err());
    runner.give_frame_memory_back().unwrap();
    let frame = runner.read_file_frame(id, info, at(1)).unwrap();
    assert_eq!(&frame[56 * 4..57 * 4], &[64, 0, 255, 0]);
    assert_ne!(
        runner.frame_memory(len + WORLD_SLACK).unwrap().id,
        memory.id
    );
    runner.close_file(id).unwrap();
    assert!(runner.read_file_frame(id, info, at(0)).is_err());
}
