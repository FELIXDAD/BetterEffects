use super::*;
use bae_media::FrameRate;
use bae_media::export::WriterSettings;
use bae_render::export::ExportFormat;
use std::fs;
use std::time::Instant;

#[test]
#[ignore = "needs BAE_AEX_RUNNER, BAE_AEX_TEST_WRITER and a fresh BAE_EXAMINER folder"]
fn queue_writer_roundtrips_b3ow_and_preserves_a_previous_movie_on_failure() {
    let get = |key| PathBuf::from(std::env::var_os(key).unwrap());
    let exe = get("BAE_AEX_RUNNER");
    let plugin = get("BAE_AEX_TEST_WRITER");
    let folder = get("BAE_EXAMINER");
    let old = b"previous export";
    let header = b"BAE3cell\x01\0\0\0\0\0\0\0";
    let set = MediaEncoders::builtin();
    let mut runner = Runner::start_for(&exe, &plugin).unwrap();
    let module = runner.file_formats(&plugin).unwrap().remove(0);
    drop(runner);
    publish(&exe, &[(plugin, module)]);
    let format = ExportFormat::writers()
        .find(|f| f.extension() == "b3o")
        .expect("no B3ow in render queue");
    let ExportFormat::Installed(key) = format else {
        panic!()
    };
    assert_eq!(key.writer().name(), "BAE Cells");
    let mut settings = EncodeSettings::new(
        folder.join("cells.b3o"),
        VideoCodec::Installed,
        64,
        34,
        FrameRate::FPS_24,
    );
    settings.writer = Some(Box::new(WriterSettings {
        id: key.writer().id().into(),
        options: header.to_vec(),
    }));
    let log = || fs::read_to_string(folder.join("answers.tsv")).unwrap();
    for case in ["cells", "failed", "default", "aborted", "omitted"] {
        let stem = match case {
            "omitted" | "aborted" => "cells",
            _ => case,
        };
        let path = folder.join(format!("{stem}.b3o"));
        settings.path.clone_from(&path);
        fs::File::create_new(&path).unwrap();
        fs::write(&path, old).unwrap();
        if case == "omitted" {
            fs::File::create_new(folder.join("no-flush")).unwrap();
        }
        let offset = log().len();
        let start = Instant::now();
        let mut writer = set.create(&settings).unwrap();
        let open = start.elapsed();
        let mut expected = header.to_vec();
        let mut times = Vec::new();
        for (frame, channel) in [0, 2, 1].into_iter().enumerate() {
            let mut pixel = [0u8, 0, 0, 255];
            pixel[channel] = 255;
            let mut row = pixel.repeat(64);
            row.resize(320, 0xee);
            let rows = row.repeat(34);
            let t = Instant::now();
            assert!(
                writer
                    .push_mapped_rows(PixelFormat::Rgba8, AlphaMode::Opaque, [64, 34], 320, &rows)
                    .unwrap()
            );
            times.push(t.elapsed());
            assert_eq!(fs::read(&path).unwrap(), old);
            for n in [frame as i32, 64, 34] {
                expected.extend(n.to_le_bytes());
            }
            expected.extend([255, pixel[0], pixel[1], pixel[2]].repeat(64 * 34));
        }
        assert_eq!(writer.frames_written(), 3);
        match case {
            "aborted" => writer.abort(),
            "failed" => {
                let err = writer.finish().unwrap_err().to_string();
                assert!(
                    err.contains("AEIO_Flush") && err.contains("BAE Cells"),
                    "{err}"
                );
            }
            _ => {
                let done = writer.finish().unwrap();
                assert_eq!(done.frames, 3);
                assert_eq!(done.files, std::slice::from_ref(&path));
            }
        }
        let actual = fs::read(&path).unwrap();
        if matches!(case, "failed" | "aborted") {
            assert_eq!(actual, old);
        } else {
            assert_eq!(actual.len(), 26164);
            assert!(actual == expected, "unexpected {case} header or pixels");
        }
        assert!(!folder.join(format!("{stem} (rendering).b3o")).exists());
        let record = log();
        let callbacks: Vec<_> = record[offset..]
            .lines()
            .filter_map(|line| line.strip_prefix("AEIO\t")?.split('\t').next())
            .collect();
        let count = |name| callbacks.iter().filter(|&&n| n == name).count();
        assert_eq!(count("EndAdding"), 1, "{callbacks:?}");
        assert_eq!(
            count("WriteLabels"),
            usize::from(case != "failed"),
            "{callbacks:?}"
        );
        assert_eq!(count("DisposeOutputOptions"), 2, "{callbacks:?}");
        assert_eq!(
            count("Flush"),
            usize::from(case != "omitted"),
            "{callbacks:?}"
        );
        if case == "cells" {
            let from = callbacks
                .iter()
                .position(|&n| n == "SetOutputFile")
                .unwrap();
            assert_eq!(
                &callbacks[from..],
                [
                    "SetOutputFile",
                    "OutputInfoChanged",
                    "GetFlatOutputOptions",
                    "InitOutputSpec",
                    "StartAdding",
                    "StartAdding",
                    "Sequence",
                    "GetSizes",
                    "GetDepths",
                    "AddFrame",
                    "GetSizes",
                    "GetOutputInfo",
                    "GetSizes",
                    "GetSizes",
                    "GetDepths",
                    "AddFrame",
                    "GetSizes",
                    "GetOutputInfo",
                    "GetSizes",
                    "GetSizes",
                    "GetDepths",
                    "AddFrame",
                    "GetSizes",
                    "GetOutputInfo",
                    "GetSizes",
                    "GetOutputInfo",
                    "GetSizes",
                    "EndAdding",
                    "Flush",
                    "WriteLabels",
                    "DisposeOutputOptions",
                    "DisposeOutputOptions"
                ]
            );
        }
        eprintln!(
            "B3ow {case} open={open:?} frames={times:?} bytes={} {callbacks:?}",
            actual.len()
        );
        fs::remove_file(path).unwrap();
    }
}
