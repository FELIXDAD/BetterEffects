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
        options: Vec::new(),
        ..Default::default()
    }));
    assert!(key.writer().has_options());
    let chosen = key.writer().edit_options(&settings).unwrap().unwrap();
    assert_eq!(chosen, header);
    settings.writer.as_mut().unwrap().options = chosen;
    let again = key.writer().edit_options(&settings).unwrap().unwrap();
    assert_eq!(again[8], 0);
    assert_eq!(settings.writer.as_ref().unwrap().options[8], 1);
    assert!(!settings.path.exists());
    let before = fs::read_to_string(folder.join("answers.tsv")).unwrap();
    assert!(before.contains("no sample"));
    assert!(!before.contains("StartAdding"));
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
    fs::remove_file(folder.join("no-flush")).unwrap();
    assert!(format.carries_audio() && format.only_pcm());
    check_movie_sound(&set, &settings, header);
    assert!(format.carries_alpha());
    check_movie_alpha(&set, &settings, header, &folder);
    check_movie_stop(&set, &settings, &folder);
}

fn check_movie_alpha(set: &MediaEncoders, settings: &EncodeSettings, header: &[u8], folder: &Path) {
    let mut s = settings.clone();
    for (mode, red, kind) in [
        (AlphaMode::Straight, 255, 0),
        (AlphaMode::Premultiplied, 128, 1),
    ] {
        let record = folder.join("answers.tsv");
        let offset = fs::read(&record).unwrap().len();
        s.alpha = mode;
        let mut writer = set.create(&s).unwrap();
        assert_eq!(writer.input_format(), Some((PixelFormat::Rgba8, mode)));
        let pixels = [red, 0, 0, 128].repeat(64 * 34);
        assert!(
            writer
                .push_mapped_rows(PixelFormat::Rgba8, mode, [64, 34], 256, &pixels)
                .unwrap()
        );
        writer.finish().unwrap();
        let data = fs::read(&s.path).unwrap();
        assert_eq!(&data[..16], header);
        assert_eq!(&data[28..], [128, red, 0, 0].repeat(64 * 34));
        let log = fs::read_to_string(record).unwrap();
        assert!(log[offset..].contains("AEGP_GetOutSpecDepth\tOutputInfoChanged\t0\t(32,)"));
        assert!(log[offset..].contains(&format!(
            "flags: {kind}, red: 0, green: 0, blue: 0, alpha: {kind}"
        )));
        fs::remove_file(&s.path).unwrap();
    }
    let marker = folder.join("rgb-only");
    fs::File::create_new(&marker).unwrap();
    fs::File::create_new(&s.path).unwrap();
    fs::write(&s.path, b"original").unwrap();
    assert!(set.create(&s).is_err());
    assert_eq!(fs::read(&s.path).unwrap(), b"original");
    fs::remove_file(marker).unwrap();
    fs::remove_file(&s.path).unwrap();
}

fn check_movie_sound(set: &MediaEncoders, settings: &EncodeSettings, header: &[u8]) {
    use bae_media::{AudioBuffer, export::AudioEncodeSettings};
    let mut s = settings.clone();
    s.audio = Some(AudioEncodeSettings {
        sample_rate: 48000,
        channels: 2,
        codec: "pcm_s16le".into(),
    });
    let buffer = |channels, samples| AudioBuffer {
        sample_rate: 48000,
        channels,
        samples,
    };
    let samples = buffer(2, [0.25, -0.5].repeat(48001));
    let frame = |e: &mut dyn Encoder| {
        assert!(
            e.push_mapped_rows(
                PixelFormat::Rgba8,
                AlphaMode::Opaque,
                [64, 34],
                256,
                &[1, 2, 3, 255].repeat(64 * 34)
            )
            .unwrap()
        )
    };
    let mut e = set.create(&s).unwrap();
    e.push_audio(&samples).unwrap();
    frame(&mut *e);
    e.push_audio(&buffer(2, vec![-1., 1.])).unwrap();
    e.finish().unwrap();
    let mut expected = header.to_vec();
    for (first, count) in [(0u32, 48000u32), (48000, 1)] {
        expected.extend(first.to_le_bytes());
        expected.extend(count.to_le_bytes());
        expected.extend([0, 32, 0, 192].repeat(count as usize));
    }
    for n in [0_i32, 64, 34] {
        expected.extend(n.to_le_bytes());
    }
    expected.extend([255, 1, 2, 3].repeat(64 * 34));
    expected.extend(48001u32.to_le_bytes());
    expected.extend(1u32.to_le_bytes());
    expected.extend([0, 128, 255, 127]);
    assert!(fs::read(&s.path).unwrap() == expected);
    // B3ow only accepts stereo. A rejection must not publish the video prefix.
    s.audio.as_mut().unwrap().channels = 1;
    let mut e = set.create(&s).unwrap();
    frame(&mut *e);
    assert!(e.push_audio(&buffer(1, vec![0.])).is_err());
    e.abort();
    assert!(fs::read(&s.path).unwrap() == expected);
    fs::remove_file(s.path).unwrap();
}

#[test]
#[ignore = "needs BAE_AEX_RUNNER, BAE_AEX_TEST_WRITER and a fresh BAE_EXAMINER folder"]
fn raw_service_restricts_editors_and_roundtrips_opaque_options() {
    let get = |key| PathBuf::from(std::env::var_os(key).unwrap());
    let exe = get("BAE_AEX_RUNNER");
    let plugin = get("BAE_AEX_TEST_WRITER");
    let folder = get("BAE_EXAMINER");
    let mut silent = Runner::start_for(&exe, &plugin).unwrap();
    let module = silent.file_formats(&plugin).unwrap().remove(0);
    let mut s = EncodeSettings::new(
        folder.join("cells.b3o"),
        VideoCodec::Installed,
        64,
        34,
        FrameRate::FPS_24,
    );
    s.writer = Some(Box::default());
    let options = setup("options", &s).unwrap();
    assert!(
        matches!(silent.movie_options(&module,options.clone()),Err(RunnerError::Failed(e)) if e.contains("user action"))
    );
    // An operation passed to a non-UI entry cannot bypass that restriction.
    assert!(
        matches!(silent.import_file(&module,options),Err(RunnerError::Failed(e)) if e.contains("user action"))
    );
    drop(silent);
    let mut editor = Runner::start_for_user(&exe, &plugin).unwrap();
    editor.check_format(&plugin, &module).unwrap();
    let first = editor
        .movie_options(&module, setup("options", &s).unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(first, b"BAE3cell\x01\0\0\0\0\0\0\0");
    s.writer.as_mut().unwrap().options = first;
    let again = editor
        .movie_options(&module, setup("options", &s).unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(again[8], 0);
    assert_eq!(s.writer.as_ref().unwrap().options[8], 1);
    assert!(!s.path.exists());
    assert!(
        !fs::read_to_string(folder.join("answers.tsv"))
            .unwrap()
            .contains("StartAdding")
    );
}

fn measured_writer() -> (PathBuf, MediaEncoders, EncodeSettings) {
    let get = |key| PathBuf::from(std::env::var_os(key).unwrap());
    let folder = get("BAE_EXAMINER");
    let exe = get("BAE_AEX_RUNNER");
    let plugin = get("BAE_AEX_TEST_WRITER");
    let mut runner = Runner::start_for(&exe, &plugin).unwrap();
    let module = runner.file_formats(&plugin).unwrap().remove(0);
    drop(runner);
    publish(&exe, &[(plugin, module)]);
    let set = MediaEncoders::builtin();
    let ExportFormat::Installed(key) = ExportFormat::writers()
        .find(|f| f.extension() == "b3o")
        .unwrap()
    else {
        panic!()
    };
    let mut s = EncodeSettings::new(
        folder.join("cells.b3o"),
        VideoCodec::Installed,
        64,
        34,
        FrameRate::FPS_24,
    );
    s.writer = Some(Box::new(WriterSettings {
        id: key.writer().id().into(),
        options: Vec::new(),
        ..Default::default()
    }));
    (folder, set, s)
}

/// AE 26.2.1, the writer's OutputInfoChanged callback for a 64 by 34 movie.
/// Keep the measured inputs and the order separate from the 4:3 ICC case.
#[test]
#[ignore = "uses the isolated B3ow options comparison kit"]
fn square_pixel_output_matches_each_observed_option_in_order() {
    let (folder, set, mut settings) = measured_writer();
    fs::write(folder.join("audio-test-mode"), "timing").unwrap();
    fs::write(folder.join("measure-setters"), b"").unwrap();
    settings.start_number = 37;
    settings.frame_rate = FrameRate::FPS_23_976;
    settings.frames = Some(3);
    settings.audio = Some(bae_media::export::AudioEncodeSettings {
        sample_rate: 48000,
        channels: 2,
        codec: "pcm_s16le".into(),
    });
    let writer = set.create(&settings).unwrap();
    let log = fs::read_to_string(folder.join("answers.tsv")).unwrap();
    let mut calls = log
        .lines()
        .filter_map(|row| row.strip_prefix("AEGP IO Out Suite\t"));
    for (name, value) in [
        ("HSF", "A_Ratio { num: 1, den: 1 }"),
        (
            "InterlaceLabel",
            "FIEL_Label { signature: 1179206988, version: 1, type_: 0, order: 0, reserved: 0 }",
        ),
        ("NativeFPS", "1571293"),
        ("Depth", "24"),
        (
            "AlphaLabel",
            "AEIO_AlphaLabel { version: 0, flags: 1, red: 0, green: 0, blue: 0, alpha: 1 }",
        ),
        ("SoundRate", "48000.0"),
        ("SoundEncoding", "2"),
        ("SoundSampleSize", "2"),
        ("SoundChannels", "2"),
    ] {
        let expected =
            format!("AEGP_SetOutSpec{name}\tOutputInfoChanged\t0\t{value} read=0 {value}");
        let got = calls.find(|row| {
            row.starts_with("AEGP_SetOutSpec") && row.contains("\tOutputInfoChanged\t")
        });
        assert_eq!(got, Some(expected.as_str()), "{log}");
    }
    for expected in [
        "AEGP_GetOutSpecDuration\tchanged\t0\t0/0",
        "AEGP_SetOutSpecDuration\tchanged\t0\t1001/24000",
        "AEGP_GetOutSpecDuration\tafter setter\t0\tA_Time { value: 1001, scale: 24000 }",
    ] {
        assert_eq!(calls.next(), Some(expected), "{log}");
    }
    drop(writer);
}

#[test]
#[ignore = "uses the isolated B3ow comparison kit"]
fn b3ow_keeps_the_first_frame_and_exact_rate_for_both_movie_specs() {
    let (folder, set, mut s) = measured_writer();
    fs::write(folder.join("audio-test-mode"), "timing").unwrap();
    fs::write(folder.join("measure-setters"), b"").unwrap();
    s.color = bae_media::ColorInfo::from_cicp(1, 13, 0, true);
    s.color.icc_profile = Some(
        bae_model::icc::rgb_profile(
            "Test",
            [[0.4, 0.2, 0.1], [0.3, 0.7, 0.1], [0.2, 0.1, 0.7]],
            &[],
        )
        .into(),
    );
    s.start_number = 37;
    s.pixel_aspect = bae_media::PixelAspect { num: 4, den: 3 };
    s.frame_rate = FrameRate::FPS_23_976;
    s.frames = Some(1);
    s.audio = Some(bae_media::export::AudioEncodeSettings {
        sample_rate: 48000,
        channels: 2,
        codec: "pcm_s16le".into(),
    });
    let mut writer = set.create(&s).unwrap();
    writer
        .push_audio(&bae_media::AudioBuffer {
            sample_rate: 48000,
            channels: 2,
            samples: vec![0.25; 2002 * 2],
        })
        .unwrap();
    let (_, alpha) = writer.input_format().unwrap();
    assert!(
        writer
            .push_mapped_rows(
                PixelFormat::Rgba8,
                alpha,
                [64, 34],
                256,
                &[127, 0, 0, 255].repeat(64 * 34)
            )
            .unwrap()
    );
    writer.finish().unwrap();
    let log = fs::read_to_string(folder.join("answers.tsv")).unwrap();
    assert!(
        log.contains(
            "aspect=4/3 drop=0 missing=0 pull=0 poster=0/600 fields=(1179206988, 1, 0, 0, 0)"
        ),
        "{log}"
    );
    assert!(
        log.lines()
            .any(|l| l.contains("PictureReadback") && l.ends_with("\tmatch")),
        "{log}"
    );
    assert!(
        log.contains("icc=1 rgb=1 cicp=1/13/0/1 valid=1 errors=0,0,0,0,0"),
        "{log}"
    );
    for setting in [
        "HSF",
        "InterlaceLabel",
        "NativeFPS",
        "Depth",
        "AlphaLabel",
        "SoundRate",
        "SoundEncoding",
        "SoundSampleSize",
        "SoundChannels",
    ] {
        let marker = format!("AEGP_SetOutSpec{setting}\tOutputInfoChanged\t0\t");
        assert!(
            log.lines().any(|line| line
                .split_once(&marker)
                .and_then(|(_, data)| data.split_once(" read=0 "))
                .is_some_and(|(before, after)| before == after)),
            "{marker}: {log}"
        );
    }
    // AE 26.2.1, Cells: the writer has no corresponding live queue handles.
    assert!(
        log.lines()
            .any(|line| line.contains("\tConfirmedOutput\t") && line.ends_with("\tmissing=1")),
        "{log}"
    );
    for (stage, still, start) in [
        ("init", 1, "0/0"),
        ("changed", 1, "0/0"),
        ("start", 0, "37000/23976"),
    ] {
        let expected = format!(
            "stage={stage} still={still} first=38 start={start} step=0/0 errors=[0, 0, 0, 0]"
        );
        assert!(log.contains(&expected), "{log}");
    }
    assert!(log.contains("start=0/2997 count=2002 "), "{log}");
    assert!(
        log.lines()
            .any(|line| line.contains("\tOutRevisions\t") && line.ends_with("\tmatch")),
        "{log}"
    );
    assert!(
        log.contains("v8 start=37000/23976 step=0/0 errors=[0, 0]"),
        "{log}"
    );
    assert!(
        log.contains("AEGP_GetOutSpecDuration\tchanged\t0\t0/0"),
        "{log}"
    );
    assert!(
        log.contains("AEGP_SetOutSpecDuration\tchanged\t0\t1001/24000"),
        "{log}"
    );
    assert!(
        log.contains(
            "AEGP_GetOutSpecDuration\tafter setter\t0\tA_Time { value: 1001, scale: 24000 }"
        ),
        "{log}"
    );
    for stage in ["start", "first", "end", "flush"] {
        assert!(
            log.contains(&format!("AEGP_GetOutSpecDuration\t{stage}\t0\t1001/24000")),
            "{log}"
        );
    }
    for v in [7, 8, 9] {
        assert!(log.contains(&format!("v{v} path=true/1 option=")), "{log}");
    }
    assert!(
        log.lines()
            .any(|line| line.contains("\tAddFrame\t") && line.contains("0/1 64x34")),
        "{log}"
    );
}

#[test]
#[ignore = "uses the isolated B3ow comparison kit"]
fn b3ow_measured_rgb_and_alpha_keep_the_same_coverage() {
    let (folder, set, mut s) = measured_writer();
    let marker = folder.join("audio-test-mode");
    fs::File::create_new(&marker).unwrap();
    fs::write(&marker, "normal").unwrap();
    let record = folder.join("answers.tsv");
    for (mode, depth, red, kind) in [
        (AlphaMode::Opaque, 24, 128, 1),
        (AlphaMode::Straight, 32, 255, 0),
        (AlphaMode::Premultiplied, 32, 128, 1),
    ] {
        let offset = fs::read(&record).unwrap_or_default().len();
        s.alpha = mode;
        s.frames = Some(27);
        let mut writer = set.create(&s).unwrap();
        let transfer = if kind == 1 {
            AlphaMode::Premultiplied
        } else {
            AlphaMode::Straight
        };
        assert_eq!(writer.input_format(), Some((PixelFormat::Rgba8, transfer)));
        let pixels = [red, 0, 0, 128].repeat(64 * 34);
        let mut expected = b"BAE3cell\0\0\0\0\0\0\0\0".to_vec();
        for index in 0i32..27 {
            assert!(
                writer
                    .push_mapped_rows(PixelFormat::Rgba8, transfer, [64, 34], 256, &pixels)
                    .unwrap()
            );
            for n in [index, 64, 34] {
                expected.extend(n.to_le_bytes());
            }
            expected.extend([128, red, 0, 0].repeat(64 * 34));
        }
        writer.finish().unwrap();
        let bytes = fs::read(&s.path).unwrap();
        assert_eq!(bytes.len(), 235348);
        assert!(bytes == expected, "unexpected {mode:?} output");
        let log = fs::read_to_string(&record).unwrap();
        assert!(log[offset..].contains(&format!(
            "depth={depth} alpha=AEIO_AlphaLabel {{ version: 0, flags: {kind}, red: 0, green: 0, blue: 0, alpha: {kind} }} errors=0,0"
        )));
        eprintln!("B3ow depth={depth} {mode:?} 27 frames 58752 pixels ARGB=128,{red},0,0");
        fs::remove_file(&s.path).unwrap();
    }
    fs::remove_file(marker).unwrap();
}

#[test]
#[ignore = "uses the isolated B3ow audio comparison kit"]
fn b3ow_accepts_the_layout_selected_by_either_output_callback() {
    let (folder, set, mut s) = measured_writer();
    let marker = folder.join("audio-test-mode");
    fs::File::create_new(&marker).unwrap();
    for (mode, rate, channels, codec) in [
        ("init", 44100, 1, "pcm_s16le"),
        ("changed", 44100, 1, "pcm_s16le"),
        ("normal", 48000, 2, "pcm_s16le"),
        ("float", 48000, 2, "pcm_f32le"),
        ("invalid", 48000, 2, ""),
    ] {
        fs::write(&marker, mode).unwrap();
        s.audio = Some(bae_media::export::AudioEncodeSettings {
            sample_rate: 48000,
            channels: 2,
            codec: "pcm_s16le".into(),
        });
        let log = || fs::read_to_string(folder.join("answers.tsv")).unwrap_or_default();
        let mark = log().len();
        if mode == "invalid" {
            fs::File::create_new(&s.path).unwrap();
            fs::write(&s.path, b"old").unwrap();
            assert!(set.create(&s).is_err());
            assert_eq!(fs::read(&s.path).unwrap(), b"old");
        } else {
            let mut writer = set.create(&s).unwrap();
            let a = writer.settings().audio.as_ref().unwrap();
            assert_eq!(
                (a.sample_rate, a.channels, a.codec.as_str()),
                (rate, channels, codec)
            );
            let tail = if rate == 44100 { 5513 } else { 6000 };
            let mut block = bae_media::AudioBuffer {
                sample_rate: rate,
                channels,
                samples: vec![0.0; (rate + tail) as usize * channels as usize],
            };
            block.samples[0] = 0.25;
            writer.push_audio(&block).unwrap();
            let (_, alpha) = writer.input_format().unwrap();
            assert!(
                writer
                    .push_mapped_rows(
                        PixelFormat::Rgba8,
                        alpha,
                        [64, 34],
                        256,
                        &[128, 0, 0, 128].repeat(64 * 34)
                    )
                    .unwrap()
            );
            writer.finish().unwrap();
            let trace = log();
            let trace = &trace[mark..];
            let one = trace.find(&format!("start=0/24 count={rate} ")).unwrap();
            let two = trace.find(&format!("start=1/1 count={tail} ")).unwrap();
            assert!(one < two && two < trace.find("\tAddFrame\t").unwrap());
            let data = if mode == "float" {
                "first=[0, 0, 128, 62,"
            } else {
                "first=[0, 32,"
            };
            assert!(trace.contains(data));
            eprintln!("B3ow {mode} {codec} {channels}ch {rate}+{tail} before video");
        }
        fs::remove_file(&s.path).unwrap();
    }
    fs::remove_file(marker).unwrap();
}

fn check_movie_stop(set: &MediaEncoders, settings: &EncodeSettings, folder: &Path) {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;
    let old = b"original";
    let rows = [11, 33, 99, 255].repeat(64 * 34);
    let frame = |e: &mut dyn Encoder| {
        e.push_mapped_rows(PixelFormat::Rgba8, AlphaMode::Opaque, [64, 34], 256, &rows)
    };
    let delays = ["frame-ms", "finish-ms"];
    // A slow frame and a slow finish must both succeed without Stop.
    for name in delays {
        fs::File::create_new(folder.join(name)).unwrap();
        fs::write(folder.join(name), "150").unwrap();
    }
    let mut e = set.create(settings).unwrap();
    let t = Instant::now();
    assert!(frame(&mut *e).unwrap());
    assert!(t.elapsed() >= Duration::from_millis(125));
    let end = Instant::now();
    e.finish().unwrap();
    assert!(end.elapsed() >= Duration::from_millis(125));
    assert_eq!(
        fs::metadata(&settings.path).unwrap().len(),
        16 + 12 + 64 * 34 * 4
    );
    for name in delays {
        fs::remove_file(folder.join(name)).unwrap();
    }
    fs::write(&settings.path, old).unwrap();
    for stage in delays {
        fs::write(folder.join(stage), "1800").unwrap();
        let log = folder.join("answers.tsv");
        let offset = fs::metadata(&log).unwrap().len() as usize;
        let mut e = set.create(settings).unwrap();
        let flag = Arc::new(AtomicBool::new(false));
        e.set_cancel(flag.clone());
        let mark = std::thread::spawn(move || {
            let since = Instant::now();
            let marker = format!("\t{stage}");
            while !fs::read_to_string(&log).unwrap()[offset..].contains(&marker) {
                assert!(since.elapsed() < Duration::from_secs(8));
                std::thread::sleep(Duration::from_millis(5));
            }
            let t = Instant::now();
            flag.store(true, Ordering::Relaxed);
            t
        });
        let result = if stage == "finish-ms" {
            assert!(frame(&mut *e).unwrap());
            e.finish().map(drop)
        } else {
            let result = frame(&mut *e);
            e.abort();
            result.map(drop)
        };
        let elapsed = mark.join().unwrap().elapsed();
        eprintln!("B3ow stop {stage} {elapsed:?}");
        assert!(matches!(result, Err(MediaError::Canceled)), "{result:?}");
        assert!(elapsed < Duration::from_secs(1));
        assert_eq!(fs::read(&settings.path).unwrap(), old);
        assert!(!folder.join("cells (rendering).b3o").exists());
        fs::remove_file(folder.join(stage)).unwrap();
    }
    fs::remove_file(&settings.path).unwrap();

    let mut cancel = settings.clone();
    cancel.path = folder.join("cancel.b3o");
    let offset = fs::metadata(folder.join("answers.tsv")).unwrap().len() as usize;
    let mut e = set.create(&cancel).unwrap();
    let flag = Arc::new(AtomicBool::new(false));
    e.set_cancel(flag.clone());
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let since = Instant::now();
            while !fs::read_to_string(folder.join("answers.tsv")).unwrap()[offset..]
                .contains("StopWindow")
            {
                assert!(since.elapsed() < Duration::from_secs(8));
                std::thread::sleep(Duration::from_millis(5));
            }
            flag.store(true, Ordering::Relaxed);
        });
        assert!(matches!(frame(&mut *e), Err(MediaError::Canceled)));
        e.abort();
    });
    let log = fs::read_to_string(folder.join("answers.tsv")).unwrap();
    let tail = &log[offset..];
    let mut lines = tail.lines();
    for name in [
        "Interrupted",
        "GetOutputInfo",
        "GetSizes",
        "EndAdding",
        "Flush",
        "WriteLabels",
        "DisposeOutputOptions",
    ] {
        assert!(
            lines.any(|l| l.starts_with(&format!("AEIO\t{name}\t"))),
            "{tail}"
        );
    }
    assert!(
        tail.lines()
            .any(|l| l.contains("Interrupted") && l.ends_with("\t517"))
    );
    assert!(!cancel.path.exists());
}

/// The unmodified three-frame render on AE 26.2.1, separate from the
/// setter test, which deliberately changes the duration and profile.
#[test]
#[ignore = "uses the isolated B3ow comparison kit"]
fn cells_three_frames_match_the_observed_writer_clock_and_first_sound_block() {
    let (folder, set, mut s) = measured_writer();
    fs::write(folder.join("audio-test-mode"), "timing").unwrap();
    s.color = bae_media::ColorInfo::from_cicp(1, 1, 0, true);
    s.start_number = 37;
    s.frame_rate = FrameRate::FPS_23_976;
    s.frames = Some(3);
    s.audio = Some(bae_media::export::AudioEncodeSettings {
        sample_rate: 48000,
        channels: 2,
        codec: "pcm_s16le".into(),
    });
    let mut writer = set.create(&s).unwrap();
    assert_eq!(writer.settings().frame_rate, FrameRate::new(23976, 1000));
    writer
        .push_audio(&bae_media::AudioBuffer {
            sample_rate: 48000,
            channels: 2,
            samples: [0.25, 0.125].repeat(6007),
        })
        .unwrap();
    writer.end_audio().unwrap();
    let (_, alpha) = writer.input_format().unwrap();
    let pixels = [0, 0, 255, 255].repeat(64 * 34);
    for _ in 0..3 {
        assert!(
            writer
                .push_mapped_rows(PixelFormat::Rgba8, alpha, [64, 34], 256, &pixels)
                .unwrap()
        );
    }
    writer.finish().unwrap();
    let log = fs::read_to_string(folder.join("answers.tsv")).unwrap();
    for stage in ["start", "first", "end", "flush"] {
        assert!(
            log.contains(&format!("AEGP_GetOutSpecDuration\t{stage}\t0\t3000/23976")),
            "{log}"
        );
    }
    for version in [7, 8, 9] {
        assert!(
            log.lines()
                .any(|l| l.contains(&format!("v{version} path=true/1 option="))
                    && l.contains("64x34 fps=1571293 depth=24")
                    && l.contains("duration=3000/23976 still=0 first=38 audio=48000/2/2/2")),
            "{log}"
        );
    }
    assert!(
        log.contains("icc=0 rgb=0 cicp=1/1/0/1 valid=1 errors=0,0,0,-1,-1"),
        "{log}"
    );
    assert!(
        log.contains("v8 start=37000/23976 step=0/0 errors=[0, 0]"),
        "{log}"
    );
    let mut entries = log.lines();
    assert!(entries.any(|l| l.contains("start=0/2997 count=6007 layout=Some((2, 2)) first=[0, 32, 0, 16,")), "{log}");
    for i in 0..3 {
        assert!(
            entries.any(|l| l.contains("\tAddFrame\t") && l.contains(&format!("{i}/1 64x34"))),
            "{log}"
        );
    }
}
