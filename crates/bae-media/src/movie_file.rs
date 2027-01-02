//! The file of a movie being written. A movie is of no use until its encoder
//! closed it, so:
//!
//! - one that could not be closed (a full disk) is removed, but not when the
//!   system's encoder stopped answering or a nonempty result cannot be
//!   verified: what it wrote may be hours of work;
//! - a file that is there already is replaced by the finished movie only: it
//!   is written next to it first.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::export::{EncodeOutput, EncodeSettings, Encoder, VideoCodec};
use crate::{AlphaMode, AudioBuffer, CpuFrame, MediaError, PixelFormat};

/// The encoder `create` makes for the movie `settings`.
pub(crate) fn encoder(
    settings: &EncodeSettings,
    create: impl FnOnce(&EncodeSettings) -> Result<Box<dyn Encoder>, MediaError>,
) -> Result<Box<dyn Encoder>, MediaError> {
    let path = &settings.path;
    let mut written = settings.clone();
    written.bit_rate = settings.effective_bit_rate();
    if path.is_file() {
        // Known now, not after hours of rendering: a movie open in a player
        // (Windows) or a read-only file cannot be replaced.
        std::fs::OpenOptions::new()
            .write(true)
            .open(path)
            .map_err(|e| MediaError::write(path, e))?;
        written.path = name_beside(path);
    }
    match create(&written) {
        Ok(inner) => Ok(Box::new(MovieFile {
            settings: EncodeSettings {
                // What the encoder took.
                bit_rate: written.bit_rate,
                constant_bit_rate: inner.settings().constant_bit_rate,
                audio: inner.settings().audio.clone(),
                frame_rate: inner.settings().frame_rate,
                ..settings.clone()
            },
            written: written.path,
            inner,
        })),
        Err(error) => {
            // Nothing was there, or it is untouched.
            let _ = std::fs::remove_file(&written.path);
            Err(explained(renamed(error, &written.path, path), settings))
        }
    }
}

/// A name in the folder of `path` that is free: `shot (rendering).mov`,
/// `shot (rendering 2).mov` …
fn name_beside(path: &Path) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let extension = path.extension().unwrap_or_default().to_string_lossy();
    (1..)
        .map(|n| match n {
            1 => format!("{stem} (rendering).{extension}"),
            n => format!("{stem} (rendering {n}).{extension}"),
        })
        .map(|name| path.with_file_name(name))
        .find(|p| !p.exists())
        .expect("a free name")
}

/// `error` about the file at `from`, told about `to`.
pub(crate) fn renamed(error: MediaError, from: &Path, to: &Path) -> MediaError {
    match error {
        MediaError::Write { path, source } if path == from => MediaError::write(to, source),
        MediaError::Io { path, source } if path == from => MediaError::io(to, source),
        error => error,
    }
}

/// `error` of a system encoder, which only says that the operation failed,
/// when the frames are larger than every such encoder takes: that is why.
fn explained(error: MediaError, settings: &EncodeSettings) -> MediaError {
    let (width, height) = (settings.width, settings.height);
    let codec = match settings.codec {
        VideoCodec::H264 => "H.264",
        VideoCodec::Hevc => "HEVC",
        _ => return error,
    };
    match error {
        MediaError::Platform { framework, message } if width.max(height) > 4096 => {
            tracing::warn!("{codec} at {width}×{height}: {framework}: {message}");
            MediaError::EncodeSize {
                codec,
                width,
                height,
            }
        }
        error => error,
    }
}

/// Check only headers after the encoder closes the file, before it can
/// replace an existing movie. A successful finish can still leave zero bytes.
fn verify(path: &Path, settings: &EncodeSettings, frames: u64) -> Result<(), MediaError> {
    use std::io::Read;
    let io = |error| MediaError::write(path, error);
    let meta = std::fs::symlink_metadata(path).map_err(io)?;
    let valid = frames > 0
        && meta.is_file()
        && meta.len() > 0
        && match settings.codec {
            VideoCodec::Animation | VideoCodec::ProRes(_) | VideoCodec::H264 | VideoCodec::Hevc => {
                let mut file = std::fs::File::open(path).map_err(io)?;
                crate::mp4::written_video(&mut file, meta.len()).is_some()
            }
            VideoCodec::Avi => {
                // Our OpenDML writer puts video first. Check strh's scale, rate and length.
                let mut head = [0; 144];
                std::fs::File::open(path)
                    .and_then(|mut f| f.read_exact(&mut head))
                    .map_err(io)?;
                &head[..4] == b"RIFF"
                    && &head[8..12] == b"AVI "
                    && &head[108..112] == b"vids"
                    && [128, 132, 140].iter().all(|&i| head[i..i + 4] != [0; 4])
            }
            VideoCodec::Gif { plays, .. } => {
                // First image and its delay, after the optional loop extension.
                let mut head = [0; 41];
                std::fs::File::open(path)
                    .and_then(|mut f| f.read_exact(&mut head))
                    .map_err(io)?;
                let at = if plays == 1 { 13 } else { 32 };
                &head[..6] == b"GIF89a"
                    && head[at..at + 3] == [0x21, 0xf9, 4]
                    && head[at + 4..at + 6] != [0; 2]
                    && head[at + 8] == 0x2c
            }
            _ => true,
        };
    if valid {
        return Ok(());
    }
    if matches!(settings.codec, VideoCodec::H264 | VideoCodec::Hevc) && settings.bit_rate.is_some()
    {
        return Err(MediaError::RejectedBitRate);
    }
    Err(io(ErrorKind::InvalidData.into()))
}

struct MovieFile {
    settings: EncodeSettings,
    /// Where `inner` writes: the movie's own path, or next to it.
    written: PathBuf,
    inner: Box<dyn Encoder>,
}

impl MovieFile {
    fn told<T>(&self, result: Result<T, MediaError>) -> Result<T, MediaError> {
        result.map_err(|e| {
            explained(
                renamed(e, &self.written, &self.settings.path),
                &self.settings,
            )
        })
    }
}

impl Encoder for MovieFile {
    fn settings(&self) -> &EncodeSettings {
        &self.settings
    }

    fn push_frame(&mut self, frame: &CpuFrame) -> Result<(), MediaError> {
        let result = self.inner.push_frame(frame);
        self.told(result)
    }

    fn push_frame_owned(&mut self, frame: CpuFrame) -> Result<(), MediaError> {
        let result = self.inner.push_frame_owned(frame);
        self.told(result)
    }

    fn push_mapped_rows(
        &mut self,
        format: PixelFormat,
        alpha: AlphaMode,
        size: [u32; 2],
        stride: usize,
        bytes: &[u8],
    ) -> Result<bool, MediaError> {
        let result = self
            .inner
            .push_mapped_rows(format, alpha, size, stride, bytes);
        self.told(result)
    }

    fn push_audio(&mut self, audio: &AudioBuffer) -> Result<(), MediaError> {
        let result = self.inner.push_audio(audio);
        self.told(result)
    }

    fn end_audio(&mut self) -> Result<(), MediaError> {
        let result = self.inner.end_audio();
        self.told(result)
    }

    fn frames_written(&self) -> u64 {
        self.inner.frames_written()
    }

    fn bytes_written(&self) -> u64 {
        self.inner.bytes_written()
    }

    fn input_format(&self) -> Option<(PixelFormat, AlphaMode)> {
        self.inner.input_format()
    }

    fn finish(self: Box<Self>) -> Result<EncodeOutput, MediaError> {
        let Self {
            settings,
            written,
            inner,
        } = *self;
        let path = settings.path.clone();
        let result = inner.finish().and_then(|output| {
            if settings.codec == VideoCodec::Installed {
                // A plugin can return success even when it didn't produce
                // a movie. Don't replace a good destination with a stub.
                let metadata = std::fs::symlink_metadata(&written)
                    .map_err(|error| MediaError::write(&written, error))?;
                if output.frames == 0 || !metadata.is_file() || metadata.len() == 0 {
                    return Err(MediaError::write(&written, ErrorKind::InvalidData.into()));
                }
            }
            Ok(output)
        });
        let mut output = match result {
            Ok(output) => output,
            // Hours of rendering may be in it: it stays where it is.
            Err(error @ MediaError::Unanswered { .. }) => return Err(error),
            Err(error) => {
                let _ = std::fs::remove_file(&written);
                return Err(explained(renamed(error, &written, &path), &settings));
            }
        };
        if let Err(error) = verify(&written, &settings, output.frames) {
            // A header we cannot read is not proof the movie is unusable.
            match std::fs::symlink_metadata(&written) {
                Ok(meta) if meta.is_file() && meta.len() == 0 => {
                    let _ = std::fs::remove_file(&written);
                }
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                _ => return Err(MediaError::UnverifiedMovie { path: written }),
            }
            return Err(renamed(error, &written, &path));
        }
        if written != path {
            if let Err(error) = std::fs::rename(&written, &path) {
                // The rendered movie stays where it is.
                return Err(MediaError::write(
                    &path,
                    std::io::Error::new(
                        match error.kind() {
                            // Windows: the old movie was opened meanwhile.
                            ErrorKind::PermissionDenied if cfg!(windows) => ErrorKind::ResourceBusy,
                            kind => kind,
                        },
                        format!("{error}; the movie is in {}", written.display()),
                    ),
                ));
            }
            for file in &mut output.files {
                if *file == written {
                    file.clone_from(&path);
                }
            }
        }
        Ok(output)
    }

    fn set_cancel(&mut self, cancel: std::sync::Arc<std::sync::atomic::AtomicBool>) {
        self.inner.set_cancel(cancel);
    }

    fn abort(self: Box<Self>) {
        self.inner.abort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bae_model::FrameRate;

    /// Writes one byte a frame; closing fails when `full`.
    struct Fake {
        settings: EncodeSettings,
        frames: u64,
        full: bool,
    }

    impl Encoder for Fake {
        fn settings(&self) -> &EncodeSettings {
            &self.settings
        }

        fn push_frame(&mut self, _: &CpuFrame) -> Result<(), MediaError> {
            self.frames += 1;
            std::fs::write(&self.settings.path, vec![7; self.frames as usize]).unwrap();
            Ok(())
        }

        fn frames_written(&self) -> u64 {
            self.frames
        }

        fn finish(self: Box<Self>) -> Result<EncodeOutput, MediaError> {
            if self.full {
                return Err(MediaError::write(
                    &self.settings.path,
                    ErrorKind::StorageFull.into(),
                ));
            }
            Ok(EncodeOutput {
                files: vec![self.settings.path.clone()],
                frames: self.frames,
                stats: Default::default(),
            })
        }

        fn abort(self: Box<Self>) {
            let _ = std::fs::remove_file(&self.settings.path);
        }
    }

    struct Writer(&'static str);

    impl crate::EncoderFormat for Writer {
        fn id(&self) -> &str {
            self.0
        }

        fn supports(&self, settings: &EncodeSettings) -> bool {
            settings.path.extension().is_some_and(|ext| ext == "mov")
        }

        fn create(&self, settings: &EncodeSettings) -> Result<Box<dyn Encoder>, MediaError> {
            assert_eq!(self.0, "test/second");
            let choice = settings.writer.as_ref().unwrap();
            assert_eq!(choice.options[..2], [255, 0]);
            std::fs::write(&settings.path, &choice.options).unwrap();
            Ok(Box::new(Fake {
                settings: settings.clone(),
                frames: 1,
                full: choice.options[2] == 1,
            }))
        }
    }

    impl crate::export::MovieWriter for Writer {
        fn name(&self) -> &str {
            "Shared name"
        }
        fn extension(&self) -> &str {
            "mov"
        }
    }

    #[test]
    fn installed_movie_writer_uses_the_saved_id_and_protects_the_previous_movie() {
        use crate::MediaEncoders;
        use crate::export::WriterSettings;
        use std::sync::Arc;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shot.mov");
        std::fs::write(&path, b"old movie").unwrap();
        let old = || {
            assert_eq!(std::fs::read(&path).unwrap(), b"old movie");
            assert_eq!(names(dir.path()), ["shot.mov"]);
        };
        let set = MediaEncoders::builtin();
        let mut settings =
            EncodeSettings::new(&path, VideoCodec::Animation, 1, 1, FrameRate::FPS_24);
        let original = serde_json::to_value(&settings).unwrap();
        assert!(original.get("writer").is_none());
        assert_eq!(
            serde_json::from_value::<EncodeSettings>(original).unwrap(),
            settings
        );
        settings.codec = VideoCodec::Installed;
        assert!(set.create(&settings).is_err());
        settings.writer = Some(Box::new(WriterSettings {
            id: "test/second".into(),
            options: vec![255, 0, 1],
            ..Default::default()
        }));
        assert!(set.create(&settings).is_err());
        MediaEncoders::install_writers(vec![
            Arc::new(Writer("test/first")),
            Arc::new(Writer("test/second")),
            Arc::new(Writer("collision")),
            Arc::new(Writer("collision")),
        ]);
        assert_eq!(MediaEncoders::writers().len(), 2);
        let stored = serde_json::to_vec(&settings).unwrap();
        let mut restored: EncodeSettings = serde_json::from_slice(&stored).unwrap();
        assert_eq!(restored, settings);
        settings.codec = VideoCodec::Animation;
        assert!(set.create(&settings).is_err());
        settings.writer = None;
        set.create(&settings).unwrap().abort();
        settings.codec = VideoCodec::Installed;
        settings.writer = restored.writer.clone();
        for id in ["missing", "collision"] {
            settings.writer.as_mut().unwrap().id = id.into();
            assert!(set.create(&settings).is_err());
        }
        assert!(MediaEncoders::from_formats([]).create(&restored).is_err());
        settings = restored.clone();
        settings.path.set_extension("bad");
        assert!(set.create(&settings).is_err());
        old();
        assert!(set.create(&restored).unwrap().finish().is_err());
        old();
        set.create(&restored).unwrap().abort();
        old();
        restored.writer.as_mut().unwrap().options[2] = 2;
        let out = set.create(&restored).unwrap().finish().unwrap();
        assert_eq!(out.files, std::slice::from_ref(&path));
        assert_eq!(std::fs::read(path).unwrap(), [255, 0, 2]);
        assert_eq!(names(dir.path()), ["shot.mov"]);
    }

    fn start(path: &Path, full: bool) -> Box<dyn Encoder> {
        let settings = EncodeSettings::new(path, VideoCodec::Animation, 1, 1, FrameRate::FPS_30);
        let mut encoder = encoder(&settings, |s| {
            Ok(Box::new(Fake {
                settings: s.clone(),
                frames: 0,
                full,
            }))
        })
        .unwrap();
        assert_eq!(encoder.settings().path, path);
        let frame = CpuFrame {
            width: 1,
            height: 1,
            format: PixelFormat::Rgba8,
            data: vec![0; 4],
            alpha: AlphaMode::Straight,
            color: Default::default(),
            pixel_aspect: crate::PixelAspect::SQUARE,
        };
        for frames in 1..=3 {
            encoder.push_frame(&frame).unwrap();
            assert_eq!(encoder.bytes_written(), frames);
        }
        encoder
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    // Only the portable Animation writer creates a sample. Never start a
    // hardware encoder to exercise a safety limit or an invalid result.
    fn sample_movie(path: &Path) -> EncodeOutput {
        use crate::export::EncoderFormat;
        let settings = EncodeSettings::new(path, VideoCodec::Animation, 128, 96, FrameRate::FPS_30);
        let mut writer = encoder(&settings, |s| {
            crate::mov_animation::AnimationFormat.create(s)
        })
        .unwrap();
        let frame = CpuFrame {
            width: 128,
            height: 96,
            format: PixelFormat::Rgba8,
            data: vec![128; 128 * 96 * 4],
            alpha: AlphaMode::Opaque,
            color: Default::default(),
            pixel_aspect: crate::PixelAspect::SQUARE,
        };
        writer.push_frame(&frame).unwrap();
        writer.finish().unwrap()
    }

    #[test]
    fn movie_bit_rate_limits_reach_the_writer_and_its_report() {
        let dir = tempfile::tempdir().unwrap();
        for codec in [VideoCodec::H264, VideoCodec::Hevc] {
            let path = dir.path().join("unused.mp4");
            let mut s = EncodeSettings::new(path, codec, 128, 96, FrameRate::FPS_60);
            s.bit_rate = Some(800_000_000);
            let expected = Some(if cfg!(target_os = "macos") {
                200_000_000
            } else {
                240_000_000
            });
            let writer = encoder(&s, |settings| {
                assert_eq!(settings.bit_rate, expected);
                Ok(Box::new(Fake {
                    settings: settings.clone(),
                    frames: 0,
                    full: false,
                }))
            })
            .unwrap();
            assert_eq!(writer.settings().bit_rate, expected);
            assert_eq!(s.bit_rate, Some(800_000_000));
            writer.abort();
        }
    }

    #[test]
    fn an_empty_or_broken_movie_never_replaces_the_original() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shot.mov");
        sample_movie(&path);
        let old = std::fs::read(&path).unwrap();
        let mut no_video = old.clone();
        let at = old.windows(4).position(|w| w == b"vide").unwrap();
        no_video[at..at + 4].copy_from_slice(b"soun");
        let mut no_time = old.clone();
        let at = old.windows(4).position(|w| w == b"mdhd").unwrap() + 4;
        no_time[at + 16..at + 20].fill(0);
        for codec in [
            VideoCodec::H264,
            VideoCodec::Hevc,
            VideoCodec::Animation,
            VideoCodec::ProRes(crate::ProResProfile::Standard),
        ] {
            let mut settings = EncodeSettings::new(&path, codec, 128, 96, FrameRate::FPS_60);
            let rated = matches!(codec, VideoCodec::H264 | VideoCodec::Hevc);
            settings.bit_rate = rated.then_some(8_000_000);
            for data in [&[][..], &old[..20], &no_video, &no_time] {
                let writer = encoder(&settings, |s| {
                    std::fs::write(&s.path, data).unwrap();
                    Ok(Box::new(Fake {
                        settings: s.clone(),
                        frames: 180,
                        full: false,
                    }))
                })
                .unwrap();
                let result = writer.finish();
                assert!(result.is_err(), "{codec:?} published a broken movie");
                let message = result.unwrap_err().to_string();
                assert_eq!(std::fs::read(&path).unwrap(), old);
                if data.is_empty() {
                    assert_eq!(message.contains("bit rate"), rated);
                } else {
                    let kept = dir.path().join("shot (rendering).mov");
                    assert!(message.contains(&kept.display().to_string()), "{message}");
                    assert_eq!(std::fs::read(&kept).unwrap(), data);
                    std::fs::remove_file(kept).unwrap();
                }
                assert_eq!(names(dir.path()), ["shot.mov"]);
            }
        }
    }

    #[test]
    fn installed_movie_writer_cannot_publish_empty_success() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shot.mov");
        std::fs::write(&path, b"old movie").unwrap();
        let settings = EncodeSettings::new(&path, VideoCodec::Installed, 1, 1, FrameRate::FPS_24);
        for (frames, data) in [(0, b"header".as_slice()), (1, b""), (1, b"missing")] {
            let movie = encoder(&settings, |s| {
                assert_ne!(s.path, path);
                if data != b"missing" {
                    std::fs::write(&s.path, data).unwrap();
                }
                Ok(Box::new(Fake {
                    settings: s.clone(),
                    frames,
                    full: false,
                }))
            })
            .unwrap();
            let result = movie.finish();
            assert_eq!(
                std::fs::read(&path).unwrap(),
                b"old movie",
                "bad movie replaced destination"
            );
            assert!(matches!(result, Err(MediaError::Write { path: p, .. }) if p == path));
            assert_eq!(names(dir.path()), ["shot.mov"]);
        }
    }

    #[test]
    fn a_movie_that_cannot_be_closed_is_removed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shot.mov");
        let error = start(&path, true).finish().unwrap_err();
        assert!(matches!(error, MediaError::Write { path: p, .. } if p == path));
        assert!(names(dir.path()).is_empty());
    }

    #[test]
    fn an_older_movie_stays_until_the_new_one_is_complete() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shot.mov");
        std::fs::write(&path, b"the old one").unwrap();
        let old = || std::fs::read(&path).unwrap() == b"the old one";
        // A failed and an aborted render leave it alone.
        let error = start(&path, true).finish().unwrap_err();
        assert!(matches!(error, MediaError::Write { path: p, .. } if p == path));
        assert!(old());
        let encoder = start(&path, false);
        assert_eq!(names(dir.path()), ["shot (rendering).mov", "shot.mov"]);
        encoder.abort();
        assert!(old());
        assert_eq!(names(dir.path()), ["shot.mov"]);
        let output = sample_movie(&path);
        assert_eq!(output.files, std::slice::from_ref(&path));
        assert_eq!(crate::mp4::picture_size(&path), Some([128, 96]));
        assert_eq!(names(dir.path()), ["shot.mov"]);
    }

    #[test]
    fn a_failed_encoder_is_explained_by_a_size_no_encoder_takes() {
        let failed = || MediaError::Platform {
            framework: "AVAssetWriter",
            message: "The operation could not be completed".into(),
        };
        let told = |codec, width, height| {
            let settings = EncodeSettings::new("a.mov", codec, width, height, FrameRate::FPS_30);
            explained(failed(), &settings).to_string()
        };
        assert!(
            told(VideoCodec::H264, 8192, 8192)
                .starts_with("H.264 could not be encoded at 8192×8192")
        );
        assert!(told(VideoCodec::Hevc, 2000, 9000).starts_with("HEVC could not"));
        assert!(told(VideoCodec::H264, 1920, 1080).contains("operation could not"));
        assert!(told(VideoCodec::Animation, 9000, 9000).contains("operation could not"));
        let settings =
            EncodeSettings::new("a.mov", VideoCodec::H264, 9000, 9000, FrameRate::FPS_30);
        let full = MediaError::write(Path::new("a.mov"), ErrorKind::StorageFull.into());
        assert!(matches!(
            explained(full, &settings),
            MediaError::Write { .. }
        ));
    }

    #[test]
    fn what_an_encoder_without_an_answer_wrote_is_kept() {
        struct Silent(EncodeSettings);
        impl Encoder for Silent {
            fn settings(&self) -> &EncodeSettings {
                &self.0
            }
            fn push_frame(&mut self, _: &CpuFrame) -> Result<(), MediaError> {
                Ok(())
            }
            fn frames_written(&self) -> u64 {
                0
            }
            fn finish(self: Box<Self>) -> Result<EncodeOutput, MediaError> {
                let path = self.0.path;
                std::fs::write(&path, b"hours of frames").unwrap();
                Err(MediaError::Unanswered { path })
            }
            fn abort(self: Box<Self>) {}
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shot.mov");
        for (old, written) in [(false, "shot.mov"), (true, "shot (rendering).mov")] {
            if old {
                std::fs::write(&path, b"the old one").unwrap();
            }
            let settings =
                EncodeSettings::new(&path, VideoCodec::Animation, 1, 1, FrameRate::FPS_30);
            let movie = encoder(&settings, |s| Ok(Box::new(Silent(s.clone())))).unwrap();
            let error = movie.finish().unwrap_err();
            let file = dir.path().join(written);
            assert!(error.to_string().contains(written), "{error}");
            assert!(matches!(error, MediaError::Unanswered { path } if path == file));
            assert_eq!(std::fs::read(&file).unwrap(), b"hours of frames");
        }
        assert_eq!(std::fs::read(&path).unwrap(), b"the old one");
    }

    #[test]
    fn frames_larger_than_h264_has_are_refused() {
        let checked = |codec, width, height| {
            EncodeSettings::new("a.mov", codec, width, height, FrameRate::FPS_30).validate()
        };
        for (width, height) in [(8192, 4352), (4352, 8192), (7680, 4320), (1080, 16_000)] {
            assert!(checked(VideoCodec::H264, width, height).is_ok());
        }
        for (width, height) in [(8192, 8192), (9000, 4000), (8192, 4354)] {
            assert!(matches!(
                checked(VideoCodec::H264, width, height),
                Err(MediaError::EncodeSize { codec: "H.264", .. })
            ));
            assert!(checked(VideoCodec::Hevc, width, height).is_ok());
        }
    }

    #[test]
    fn a_read_only_file_is_refused_before_rendering() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shot.mov");
        std::fs::write(&path, b"x").unwrap();
        let mut permissions = std::fs::metadata(&path).unwrap().permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&path, permissions.clone()).unwrap();
        let settings = EncodeSettings::new(&path, VideoCodec::Animation, 1, 1, FrameRate::FPS_30);
        let result = encoder(&settings, |_| unreachable!("not started"));
        assert!(matches!(
            result.err(),
            Some(MediaError::Write { source, .. }) if source.kind() == ErrorKind::PermissionDenied
        ));
        #[cfg(windows)]
        {
            // Read-only files cannot be deleted with the folder on Windows.
            #[allow(clippy::permissions_set_readonly_false)]
            permissions.set_readonly(false);
            std::fs::set_permissions(&path, permissions).unwrap();
        }
    }
}
