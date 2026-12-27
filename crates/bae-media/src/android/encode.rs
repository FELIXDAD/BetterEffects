//! H.264 and HEVC movies written by the phone's encoder (MediaCodec) into an
//! MP4 file (MediaMuxer), with AAC sound.

use std::ffi::CStr;
use std::fs::File;
use std::path::Path;
use std::time::{Duration, Instant};

use super::ffi::{BufferInfo, CONFIG, Codec, END, Format, Muxer, Output};
use super::platform;
use crate::audio::AudioBuffer;
use crate::export::{
    EncodeOutput, EncodeSettings, EncodeStats, Encoder, EncoderFormat, VideoCodec,
    check_frame_size, convert_frame_cow,
};
use crate::frame::{CpuFrame, PixelFormat};
use crate::meta::{AlphaMode, MatrixCoefficients};
use crate::source::MediaError;
use crate::yuv;

const NO_ENCODER: &str =
    "This phone cannot write the movie in this format and size. Choose H.264, or a smaller size.";

pub(crate) struct MovieFormat;

impl EncoderFormat for MovieFormat {
    fn id(&self) -> &str {
        "mediacodec"
    }

    fn supports(&self, settings: &EncodeSettings) -> bool {
        matches!(settings.codec, VideoCodec::H264 | VideoCodec::Hevc)
            && settings.bit_depth == 8
            && !settings.has_alpha()
            && settings
                .path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("mp4"))
    }

    fn create(&self, settings: &EncodeSettings) -> Result<Box<dyn Encoder>, MediaError> {
        Ok(Box::new(Movie::new(settings)?))
    }
}

/// An encoder and its track in the file.
struct Track {
    codec: Codec,
    /// Its number in the file, once the encoder said how it writes.
    number: Option<usize>,
    /// What came before the file could be begun: it needs all its tracks first.
    waiting: Vec<(BufferInfo, Vec<u8>)>,
    ended: bool,
}

struct Movie {
    settings: EncodeSettings,
    muxer: Muxer,
    begun: bool,
    picture: Track,
    sound: Option<Track>,
    /// Sample frames of sound sent.
    heard: u64,
    /// Sound that did not fill a buffer yet.
    samples: Vec<u8>,
    frames: u64,
    stats: EncodeStats,
}

impl Movie {
    fn new(settings: &EncodeSettings) -> Result<Self, MediaError> {
        let path = &settings.path;
        if let Some(folder) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(folder).map_err(|e| MediaError::write(folder, e))?;
        }
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)
            .map_err(|e| MediaError::write(path, e))?;
        let none = |code: i32| {
            tracing::warn!(code, codec = ?settings.codec, "no encoder");
            MediaError::NoEncoder(NO_ENCODER)
        };
        let mime = match settings.codec {
            VideoCodec::Hevc => c"video/hevc",
            _ => c"video/avc",
        };
        let picture = Codec::encoder(mime, &picture_format(settings, mime)).map_err(none)?;
        let sound = match &settings.audio {
            Some(audio) => {
                let mime = c"audio/mp4a-latm";
                let format = Format::new();
                format.set_text(c"mime", mime);
                format.set_int(c"sample-rate", audio.sample_rate as i32);
                format.set_int(c"channel-count", i32::from(audio.channels));
                format.set_int(c"bitrate", 192_000);
                // AACObjectLC
                format.set_int(c"aac-profile", 2);
                Some(Codec::encoder(mime, &format).map_err(platform)?)
            }
            None => None,
        };
        let track = |codec| Track {
            codec,
            number: None,
            waiting: Vec::new(),
            ended: false,
        };
        Ok(Self {
            settings: settings.clone(),
            muxer: Muxer::new(file).map_err(platform)?,
            begun: false,
            picture: track(picture),
            sound: sound.map(track),
            heard: 0,
            samples: Vec::new(),
            frames: 0,
            stats: EncodeStats {
                threads: 1,
                ..Default::default()
            },
        })
    }

    /// Takes what the encoders have ready and writes it.
    fn drain(&mut self) -> Result<(), MediaError> {
        let path = &self.settings.path;
        let mut tracks = [Some(&mut self.picture), self.sound.as_mut()];
        for track in tracks.iter_mut().flatten() {
            loop {
                match track.codec.output(0).map_err(platform)? {
                    Output::Later => break,
                    Output::NewFormat => {
                        let format = track.codec.format().ok_or_else(|| platform(-1))?;
                        track.number = Some(self.muxer.add(&format).map_err(platform)?);
                    }
                    Output::Buffer(index, info) => {
                        let sample = track.codec.bytes(index, &info).unwrap_or_default();
                        // (What the decoder needs first is in the format as well.)
                        if info.flags & CONFIG == 0 && !sample.is_empty() {
                            match (self.begun, track.number) {
                                (true, Some(number)) => self
                                    .muxer
                                    .write(number, sample, &info)
                                    .map_err(|code| failed(path, code))?,
                                _ => track.waiting.push((info, sample.to_vec())),
                            }
                        }
                        track.ended |= info.flags & END != 0;
                        track.codec.release(index);
                        if track.ended {
                            break;
                        }
                    }
                }
            }
        }
        if !self.begun && tracks.iter().flatten().all(|t| t.number.is_some()) {
            self.muxer.start().map_err(|code| failed(path, code))?;
            self.begun = true;
            for track in tracks.iter_mut().flatten() {
                let number = track.number.expect("all have one");
                for (info, sample) in track.waiting.drain(..) {
                    self.muxer
                        .write(number, &sample, &info)
                        .map_err(|code| failed(path, code))?;
                }
            }
        }
        Ok(())
    }

    /// An empty input buffer of the picture's or the sound's encoder: what it
    /// has ready is taken until there is one.
    fn room(&mut self, sound: bool) -> Result<usize, MediaError> {
        let began = Instant::now();
        loop {
            let track = match (&self.sound, sound) {
                (Some(track), true) => track,
                _ => &self.picture,
            };
            if let Some(index) = track.codec.room(2_000).map_err(platform)? {
                return Ok(index);
            }
            self.drain()?;
            if began.elapsed() > Duration::from_secs(20) {
                return Err(MediaError::Unanswered {
                    path: self.settings.path.clone(),
                });
            }
        }
    }

    /// Sends the sound that has come, all of it when it `ends`.
    fn send_sound(&mut self, ends: bool) -> Result<(), MediaError> {
        const BLOCK: usize = 8192;
        let Some(audio) = &self.settings.audio else {
            return Ok(());
        };
        let (rate, frame) = (
            u64::from(audio.sample_rate),
            2 * usize::from(audio.channels),
        );
        while self.samples.len() >= BLOCK || ends && !self.samples.is_empty() {
            let index = self.room(true)?;
            let Some(track) = &mut self.sound else {
                return Ok(());
            };
            let buffer = track.codec.input(index).ok_or_else(|| platform(-1))?;
            let size = self.samples.len().min(BLOCK).min(buffer.len()) / frame * frame;
            buffer[..size].copy_from_slice(&self.samples[..size]);
            let time = self.heard * 1_000_000 / rate;
            track.codec.queue(index, size, time, 0).map_err(platform)?;
            self.samples.drain(..size);
            self.heard += (size / frame) as u64;
            self.drain()?;
        }
        Ok(())
    }

    /// Tells an encoder that nothing more comes.
    fn end(&mut self, sound: bool) -> Result<(), MediaError> {
        let index = self.room(sound)?;
        let track = match (&mut self.sound, sound) {
            (Some(track), true) => track,
            _ => &mut self.picture,
        };
        track.codec.queue(index, 0, 0, END).map_err(platform)
    }

    fn send_picture(&mut self, bytes: &[u8], stride: usize) -> Result<(), MediaError> {
        let start = Instant::now();
        let index = self.room(false)?;
        let size = [self.settings.width, self.settings.height];
        let matrix = self.settings.color.movie_matrix();
        let codec = &mut self.picture.codec;
        let layout = Layout::of(codec, size);
        let buffer = codec.input(index).ok_or_else(|| platform(-1))?;
        layout
            .fill(buffer, bytes, stride, size, matrix)
            .ok_or_else(|| MediaError::Unsupported("the encoder's buffers are too small".into()))?;
        let rate = self.settings.frame_rate;
        let time = self.frames * 1_000_000 * u64::from(rate.den) / u64::from(rate.num);
        codec
            .queue(index, layout.length(size), time, 0)
            .map_err(platform)?;
        self.frames += 1;
        let result = self.drain();
        self.stats.encode += start.elapsed();
        result
    }
}

/// An error of the muxer's: it only says that it could not write.
fn failed(path: &Path, code: i32) -> MediaError {
    tracing::warn!(code, "MediaMuxer");
    MediaError::write(
        path,
        std::io::Error::other("the movie could not be written"),
    )
}

fn picture_format(settings: &EncodeSettings, mime: &CStr) -> Format {
    let format = Format::new();
    format.set_text(c"mime", mime);
    format.set_int(c"width", settings.width as i32);
    format.set_int(c"height", settings.height as i32);
    // COLOR_FormatYUV420SemiPlanar
    format.set_int(c"color-format", 21);
    let rate = settings.frame_rate.as_f64();
    format.set_int(c"frame-rate", rate.round().max(1.0) as i32);
    let bits = settings.bit_rate.unwrap_or(16_000_000);
    format.set_int(c"bitrate", i32::try_from(bits).unwrap_or(i32::MAX));
    // BITRATE_MODE_CBR, BITRATE_MODE_VBR
    let mode = if settings.constant_bit_rate { 2 } else { 1 };
    format.set_int(c"bitrate-mode", mode);
    let distance = settings.effective_keyframe_interval().unwrap_or(60);
    format.set_float(c"i-frame-interval", (f64::from(distance) / rate) as f32);
    // Not in real time: it may take what the picture needs.
    format.set_int(c"priority", 1);
    let (standard, transfer) = match settings.color.movie_matrix() {
        MatrixCoefficients::Bt601 => (4, 3),
        MatrixCoefficients::Bt2020Ncl | MatrixCoefficients::Bt2020Cl => (6, 3),
        _ => (1, 3),
    };
    format.set_int(c"color-standard", standard);
    format.set_int(c"color-transfer", transfer);
    // COLOR_RANGE_LIMITED
    format.set_int(c"color-range", 2);
    format
}

/// How the encoder wants a picture in its buffer.
struct Layout {
    /// Cb and Cr each in a plane of its own.
    planar: bool,
    stride: usize,
    rows: usize,
}

impl Layout {
    fn of(codec: &Codec, [width, height]: [u32; 2]) -> Self {
        let format = codec.input_format();
        let number = |name| {
            let value = format.as_ref().and_then(|f| f.int(name))?;
            usize::try_from(value).ok()
        };
        Self {
            planar: matches!(number(c"color-format"), Some(19 | 20)),
            stride: number(c"stride").unwrap_or(0).max(width as usize),
            rows: number(c"slice-height").unwrap_or(0).max(height as usize),
        }
    }

    fn length(&self, [_, height]: [u32; 2]) -> usize {
        self.stride * self.rows + self.stride * (height as usize / 2)
    }

    /// Makes the picture's Y'CbCr of BGRA rows `stride` bytes apart. `None`: it
    /// does not fit.
    fn fill(
        &self,
        buffer: &mut [u8],
        bgra: &[u8],
        stride: usize,
        size: [u32; 2],
        matrix: MatrixCoefficients,
    ) -> Option<()> {
        let [width, height] = size.map(|v| v as usize);
        let (luma, chroma) = buffer.split_at_mut_checked(self.stride * self.rows)?;
        let chroma = chroma.get_mut(..self.stride * (height / 2))?;
        if !self.planar {
            let out = yuv::Nv12 {
                luma,
                luma_stride: self.stride,
                chroma,
                chroma_stride: self.stride,
            };
            yuv::nv12_from_bgra(bgra, stride, size, matrix, out);
            return Some(());
        }
        let mut pairs = vec![0; width * (height / 2)];
        let out = yuv::Nv12 {
            luma,
            luma_stride: self.stride,
            chroma: &mut pairs,
            chroma_stride: width,
        };
        yuv::nv12_from_bgra(bgra, stride, size, matrix, out);
        let half = self.stride / 2;
        let (cb, cr) = chroma.split_at_mut(half * (self.rows / 2));
        for (y, row) in pairs.chunks_exact(width).enumerate() {
            let (cb, cr) = (cb.get_mut(y * half..)?, cr.get_mut(y * half..)?);
            for ((pair, b), r) in row.as_chunks::<2>().0.iter().zip(cb).zip(cr) {
                [*b, *r] = *pair;
            }
        }
        Some(())
    }
}

impl Encoder for Movie {
    fn settings(&self) -> &EncodeSettings {
        &self.settings
    }

    fn input_format(&self) -> Option<(PixelFormat, AlphaMode)> {
        Some((PixelFormat::Bgra8, AlphaMode::Opaque))
    }

    fn push_frame(&mut self, frame: &CpuFrame) -> Result<(), MediaError> {
        check_frame_size(&self.settings, frame)?;
        let frame = convert_frame_cow(frame, PixelFormat::Bgra8, AlphaMode::Opaque);
        self.send_picture(&frame.data, frame.width as usize * 4)
    }

    fn push_audio(&mut self, audio: &AudioBuffer) -> Result<(), MediaError> {
        let Some(settings) = &self.settings.audio else {
            return Err(MediaError::Unsupported(
                "audio pushed to an encoder without an audio track".into(),
            ));
        };
        settings.validate_input(audio)?;
        let samples = audio.samples.iter();
        self.samples.extend(
            samples.flat_map(|s| ((s.clamp(-1.0, 1.0) * 32_767.0).round() as i16).to_le_bytes()),
        );
        self.send_sound(false)
    }

    fn end_audio(&mut self) -> Result<(), MediaError> {
        self.send_sound(true)
    }

    fn frames_written(&self) -> u64 {
        self.frames
    }

    fn finish(mut self: Box<Self>) -> Result<EncodeOutput, MediaError> {
        let start = Instant::now();
        self.send_sound(true)?;
        self.end(false)?;
        if self.sound.is_some() {
            self.end(true)?;
        }
        while !self.picture.ended || self.sound.as_ref().is_some_and(|s| !s.ended) {
            self.drain()?;
            if start.elapsed() > Duration::from_secs(60) {
                return Err(MediaError::Unanswered {
                    path: self.settings.path.clone(),
                });
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        self.muxer
            .stop()
            .map_err(|code| failed(&self.settings.path, code))?;
        self.stats.write += start.elapsed();
        self.stats.bytes = self.bytes_written();
        Ok(EncodeOutput {
            files: vec![self.settings.path.clone()],
            frames: self.frames,
            stats: self.stats,
        })
    }

    fn abort(self: Box<Self>) {
        let path = self.settings.path.clone();
        drop(self);
        let _ = std::fs::remove_file(path);
    }
}
