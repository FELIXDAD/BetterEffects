//! Installed RGB movie writers. Only a render starts a private runner.
//! MediaEncoders owns staging, cleanup and replacement of a previous file.
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bae_aex_host::ipc::{MovieEncoder, Runner, RunnerError};
use bae_aex_host::stay::FileFormat;
use bae_media::export::{MovieWriter, convert_frame_cow};
use bae_media::pcm::Pcm;
use bae_media::{
    AlphaMode, CpuFrame, EncodeOutput, EncodeSettings, Encoder, EncoderFormat, MediaEncoders,
    MediaError, PixelFormat, VideoCodec,
};

const FLUSH: &str = "The {name} plug-in failed to finish the output sequence (AEIO_Flush). Any previous file has been kept.";
const FAILED: &str = "The {name} plug-in could not write the movie. {reason}";
const SOUND: &str =
    "The {name} plug-in requested an unsupported audio format. The previous file has been kept.";
const ALPHA: &str =
    "The {name} plug-in does not support this RGB + Alpha output. Choose RGB or another codec.";
pub(super) fn publish(exe: &Path, found: &[(PathBuf, FileFormat)]) {
    let mut writers = Vec::new();
    for (plugin, format) in found {
        if format.movie.is_none() || format.creates.is_none() {
            continue;
        }
        // Keep local paths out of portable templates. Ambiguous IDs are
        // suppressed by install_writers, never redirected to another file.
        let id = format!(
            "aeio/{:08x}/{}/{}",
            format.signature, format.index, format.name
        );
        writers.push(Arc::new(Writer {
            id,
            exe: exe.into(),
            plugin: plugin.clone(),
            format: format.clone(),
        }) as Arc<dyn MovieWriter>);
    }
    if !writers.is_empty() {
        bae_i18n::register_base([
            (
                FLUSH,
                "“{name}”插件刷新输出序列失败（AEIO_Flush）。已有的文件会保留。",
            ),
            (FAILED, "“{name}”插件未能写出影片。{reason}"),
            (
                SOUND,
                "“{name}”插件要求的声音格式暂不支持。已有的文件会保留。",
            ),
            (
                ALPHA,
                "“{name}”插件不支持当前的 RGB + Alpha 输出。请选择 RGB 或改用其他编码器。",
            ),
        ]);
        MediaEncoders::install_writers(writers);
    }
}

#[cfg(test)]
mod tests;

struct Writer {
    id: String,
    exe: PathBuf,
    plugin: PathBuf,
    format: FileFormat,
}

// A single request for either editor or encoder. Native labels, timing
// and sample encodings are interpreted in aeio/settings.rs in the runner.
fn setup(mode: &str, s: &EncodeSettings) -> Result<serde_json::Value, RunnerError> {
    use bae_model::base64_bytes::encode;
    use serde_json::json;
    let path = s
        .path
        .to_str()
        .ok_or_else(|| RunnerError::Failed("invalid file name".into()))?;
    let w = s.writer.as_ref().expect("checked installed writer");
    let codes = s.color.coded.then(|| {
        [
            s.color.primaries.to_cicp(),
            s.color.transfer.to_cicp(),
            s.color.matrix.to_cicp(),
            u8::from(s.color.range == bae_media::ColorRange::Full),
        ]
    });
    Ok(json!([
        mode,
        path,
        [s.width, s.height],
        [s.frame_rate.num, s.frame_rate.den],
        s.start_number,
        s.frames,
        [s.pixel_aspect.num, s.pixel_aspect.den],
        w.poster.0,
        w.drop_frame,
        s.alpha,
        codes,
        encode(s.color.icc_profile.as_deref().unwrap_or_default()),
        encode(&w.options),
        s.audio
            .as_ref()
            .map(|a| json!([a.sample_rate, a.channels, a.codec]))
    ]))
}

impl MovieWriter for Writer {
    fn carries_alpha(&self) -> bool {
        self.format.movie.is_some_and(|m| m.depths)
    }

    fn carries_audio(&self) -> bool {
        self.format.movie.is_some_and(|m| m.audio)
    }
    fn has_options(&self) -> bool {
        self.format.movie.is_some_and(|m| m.dialog)
    }

    fn edit_options(&self, s: &EncodeSettings) -> Result<Option<Vec<u8>>, MediaError> {
        if !self.has_options() || !self.supports(s) {
            return Err(MediaError::Unsupported(self.id.clone()));
        }
        let edit = || {
            let mut runner = Runner::start_for_user(&self.exe, &self.plugin)?;
            runner.check_format(&self.plugin, &self.format)?;
            runner.movie_options(&self.format, setup("options", s)?)
        };
        edit().map_err(|e| failed(self.name(), e))
    }

    fn name(&self) -> &str {
        &self.format.name
    }
    fn extension(&self) -> &str {
        self.format.creates.as_deref().unwrap_or_default()
    }
}

fn failed(name: &str, e: RunnerError) -> MediaError {
    if matches!(e, RunnerError::Cancelled) {
        return MediaError::Canceled;
    }
    let message = if matches!(&e, RunnerError::Failed(s) if s.starts_with("AEIO_Flush failed (")) {
        tracing::warn!("{name}: {e}");
        bae_i18n::tr(FLUSH).to_owned()
    } else if matches!(&e,RunnerError::Failed(s) if s=="AEIO writer does not support requested 32-bit alpha")
    {
        bae_i18n::tr(ALPHA).to_owned()
    } else if matches!(&e,RunnerError::Failed(s) if s=="unsupported AEIO audio layout"||s=="AEIO writer changed the PCM layout")
    {
        bae_i18n::tr(SOUND).to_owned()
    } else {
        bae_i18n::tr(FAILED).replace("{reason}", &e.to_string())
    };
    MediaError::Writer(message.replace("{name}", name))
}

impl EncoderFormat for Writer {
    fn id(&self) -> &str {
        &self.id
    }

    fn supports(&self, s: &EncodeSettings) -> bool {
        s.codec == VideoCodec::Installed
            && s.bit_depth == 8
            && (!s.has_alpha() || self.carries_alpha())
            && s.audio.as_ref().is_none_or(|a| {
                self.carries_audio()
                    && matches!(a.channels, 1 | 2)
                    && (8000..=192000).contains(&a.sample_rate)
                    && Pcm::from_codec(&a.codec).is_some_and(|p| p != Pcm::Int24)
            })
            && s.writer.as_ref().is_some_and(|choice| choice.id == self.id)
            && self
                .format
                .movie
                .and_then(|m| m.argb_bytes([s.width, s.height]))
                .is_some()
    }

    fn create(&self, s: &EncodeSettings) -> Result<Box<dyn Encoder>, MediaError> {
        if !self.supports(s) {
            return Err(MediaError::Unsupported(self.id.clone()));
        }
        let start = || {
            let mut runner = Runner::start_for(&self.exe, &self.plugin)?;
            runner.watch_cpu(bae_platform::process::cpu_time);
            runner.check_format(&self.plugin, &self.format)?;
            runner.begin_movie(
                &self.format,
                [s.width, s.height],
                s.frame_rate,
                s.audio.is_some(),
                setup("write", s)?,
            )
        };
        let movie = start().map_err(|e| failed(self.name(), e))?;
        let mut settings = s.clone();
        settings.frame_rate = movie.clock;
        if let (Some(a), Some((rate, channels, codec))) = (&mut settings.audio, movie.layout()) {
            a.sample_rate = *rate;
            a.channels = *channels;
            a.codec.clone_from(codec);
        }
        Ok(Box::new(Encoding {
            movie,
            settings,
            name: self.name().into(),
            frames: 0,
        }))
    }
}

struct Encoding {
    movie: MovieEncoder,
    settings: EncodeSettings,
    name: String,
    frames: u64,
}

impl Encoding {
    // Depth describes the file. AE still passes the actual matte in the
    // ARGB world of a 24-bit RGB output, with black-premultiplied color.
    fn transfer_alpha(&self) -> AlphaMode {
        match self.settings.alpha {
            AlphaMode::Straight => AlphaMode::Straight,
            _ => AlphaMode::Premultiplied,
        }
    }

    fn append(&mut self, size: [u32; 2], stride: usize, rows: &[u8]) -> Result<(), MediaError> {
        if size != [self.settings.width, self.settings.height] {
            return Err(MediaError::Unsupported("AEIO frame size changed".into()));
        }
        self.movie
            .append(stride, rows)
            .map_err(|e| failed(&self.name, e))?;
        self.frames += 1;
        Ok(())
    }
}

impl Encoder for Encoding {
    fn settings(&self) -> &EncodeSettings {
        &self.settings
    }
    fn frames_written(&self) -> u64 {
        self.frames
    }
    fn input_format(&self) -> Option<(PixelFormat, AlphaMode)> {
        Some((PixelFormat::Rgba8, self.transfer_alpha()))
    }
    fn push_mapped_rows(
        &mut self,
        format: PixelFormat,
        alpha: AlphaMode,
        size: [u32; 2],
        stride: usize,
        bytes: &[u8],
    ) -> Result<bool, MediaError> {
        if format != PixelFormat::Rgba8
            || (alpha != self.transfer_alpha()
                && !(alpha == AlphaMode::Opaque && self.settings.alpha == AlphaMode::Opaque))
        {
            return Ok(false);
        }
        self.append(size, stride, bytes)?;
        Ok(true)
    }
    fn push_frame(&mut self, frame: &CpuFrame) -> Result<(), MediaError> {
        let rows = convert_frame_cow(frame, PixelFormat::Rgba8, self.transfer_alpha());
        self.append(
            [rows.width, rows.height],
            rows.bytes_per_row() as usize,
            &rows.data,
        )
    }
    fn push_audio(&mut self, audio: &bae_media::AudioBuffer) -> Result<(), MediaError> {
        let channels = usize::from(audio.channels);
        let Some(a) = self.settings.audio.as_ref().filter(|a| {
            a.sample_rate == audio.sample_rate
                && a.channels == audio.channels
                && audio.samples.len().is_multiple_of(channels)
        }) else {
            return Err(MediaError::Unsupported("AEIO audio layout changed".into()));
        };
        for part in audio.samples.chunks(a.sample_rate as usize * channels) {
            self.movie.sound(part).map_err(|e| failed(&self.name, e))?;
        }
        Ok(())
    }

    fn finish(self: Box<Self>) -> Result<EncodeOutput, MediaError> {
        self.movie.finish().map_err(|e| failed(&self.name, e))?;
        Ok(EncodeOutput {
            files: vec![self.settings.path],
            frames: self.frames,
            ..Default::default()
        })
    }

    fn set_cancel(&mut self, cancel: Arc<std::sync::atomic::AtomicBool>) {
        self.movie.set_cancel(cancel);
    }

    fn abort(self: Box<Self>) {
        // Closing the runner ends an interrupted stream. On Windows the
        // handle must be closed before its staging file can be removed.
        drop(self.movie);
        let _ = std::fs::remove_file(self.settings.path);
    }
}
