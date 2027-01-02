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
fn the_file_process_can_negotiate_the_published_register_suite() {
    let dir = tempfile::tempdir().unwrap();
    let plugin = install::install_entry(dir.path(), "aeio_reader", Some("LegacyMain"));
    let mut normal = Runner::start_for(Path::new(RUNNER), &plugin).unwrap();
    assert!(normal.file_formats(&plugin).is_err());
    drop(normal);
    let mut file = Runner::start_for(Path::new(RUNNER), &plugin).unwrap();
    let formats = file.discover_formats(&plugin, true).unwrap();
    assert_eq!(formats.len(), 1);
    let input = dir.path().join("legacy.b3f");
    std::fs::write(&input, b"BAE3red!grn!blu!").unwrap();
    assert!(formats[0].register6);
    assert!(file.verify_file(&formats[0], &input).unwrap());
    // Start another process with the same registration as the scanner.
    drop(file);
    let mut reopened = Runner::start_for(Path::new(RUNNER), &plugin).unwrap();
    let again = reopened
        .discover_formats(&plugin, formats[0].register6)
        .unwrap();
    assert_eq!(again, formats);
    let (id, info) = reopened.open_file(&again[0], &input).unwrap();
    for (i, color) in [b"red", b"grn", b"blu"].into_iter().enumerate() {
        let at = bae_aex_host::ipc::FileTime {
            start: (i as i32, 24),
            duration: (1, 24),
        };
        let frame = reopened.read_file_frame(id, info, at).unwrap();
        assert_eq!(&frame[1..4], color);
    }
    reopened.close_file(id).unwrap();
}

#[test]
fn a_reader_can_verify_its_input_before_the_first_frame_and_on_reopen() {
    use bae_aex_host::ipc::FileTime;
    let dir = tempfile::tempdir().unwrap();
    let plugin = install(dir.path(), "aeio_reader", true);
    let mut runner = Runner::start_for(Path::new(RUNNER), &plugin).unwrap();
    let formats = runner.file_formats(&plugin).unwrap();
    assert_eq!(
        formats[0].auxiliary,
        [(
            "b3x".to_owned(),
            i32::from_be_bytes(*b"B3ax"),
            i32::from_be_bytes(*b"BAET")
        )]
    );
    let path = dir.path().join("take.0001.b3f");
    // The first colour selects the readback checks in the sample reader.
    std::fs::write(&path, b"BAE3infogrn!blu!").unwrap();
    for i in [0, 2] {
        let (id, info) = runner.open_file(&formats[0], &path).expect("verify input");
        assert_eq!(info.aspect, Some([4, 3]));
        assert_eq!(info.fields, Some([1, 0]));
        assert_eq!(info.native_start, Some((37, 24)));
        assert_eq!(info.drop_frame, Some(true));
        assert_eq!((info.size, info.depth, info.fps), ([65, 33], 32, 24 << 16));
        let at = FileTime {
            start: (i, 24),
            duration: (1, 24),
        };
        let pixels = runner.read_file_frame(id, info, at).unwrap();
        let expected = if i == 0 { b"inf" } else { b"blu" };
        assert_eq!(&pixels[1..4], expected);
        runner.close_file(id).unwrap();
    }
}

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

#[test]
fn the_reader_can_supply_rgb_and_non_rgb_color_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let plugin = install(dir.path(), "aeio_reader", true);
    let mut runner = Runner::start_for(Path::new(RUNNER), &plugin).unwrap();
    let formats = runner.file_formats(&plugin).unwrap();
    for tag in ["icc!", "non!", "cic1", "cic2"] {
        let path = dir.path().join(format!("{tag}.b3f"));
        std::fs::write(&path, format!("BAE3{tag}grn!blu!")).unwrap();
        let (id, _, color) = runner
            .open_file_with_color(&formats[0], &path)
            .expect("accept color");
        match tag {
            "icc!" | "non!" => {
                assert_eq!(&color.icc[36..40], b"acsp");
                assert_eq!(
                    color.description.as_deref(),
                    (tag == "non!").then_some("CMYK")
                );
            }
            "cic1" => assert_eq!(color.codes, Some([1, 13, 0, 1])),
            _ => {
                assert_eq!(color.codes, Some([9, 16, 9, 0]));
                assert_eq!(color.model, Some([10, 0, 0]));
            }
        }
        runner.close_file(id).unwrap();
    }
}
