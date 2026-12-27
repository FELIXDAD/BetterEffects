//! Movies and sound on Android, read by the system: MediaExtractor takes the
//! file apart, MediaCodec decodes, in the phone's decoder chip where it has one.
//! The pictures stay Y'CbCr and become colours on the GPU, by the pass that does
//! it for the other systems' decoders ([`MediaGpu::upload_planes`]).

pub(crate) mod encode;
mod ffi;
pub(crate) mod sound;

use std::ffi::CString;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::frame::{CpuFrame, FrameRequest, GpuFrame};
use crate::gpu::MediaGpu;
use crate::library::READ_AHEAD_SKIP;
use crate::meta::{
    AlphaMode, AudioInfo, ColorInfo, ColorRange, MatrixCoefficients, MediaInfo, MediaKind,
    PixelAspect, SampleType, VideoInfo,
};
use crate::orientation::Display;
use crate::source::{MediaError, MediaFormat, MediaSource, check_index, sniff_iso_bmff};
use crate::time::FrameRate;
use crate::yuv::{self, YuvLayout, YuvTransform};
use ffi::{BufferInfo, Codec, Extractor, Format, Output};

/// How long a decoder may take for a picture before it is given up.
const ANSWERS_WITHIN: Duration = Duration::from_secs(10);

fn platform(code: i32) -> MediaError {
    MediaError::Platform {
        framework: "MediaCodec",
        message: format!("error {code}"),
    }
}

// ---- a track and its decoder ------------------------------------------------

/// One track of a file and the decoder it goes through.
struct Track {
    extractor: Extractor,
    /// The file's description of the track, what the decoder is started with.
    format: Format,
    mime: CString,
    decoder: Option<Codec>,
    /// It has put something out: before that it forgets how to decode when it
    /// is flushed.
    began: bool,
    /// The decoder has the last sample.
    fed: bool,
}

/// A buffer of the decoder's.
struct Lent {
    index: usize,
    info: BufferInfo,
}

impl Track {
    /// The first track of `path` whose type begins with `kind`.
    fn open(path: &Path, kind: &str) -> Result<(Self, Vec<Format>), MediaError> {
        let file = std::fs::File::open(path).map_err(|e| MediaError::io(path, e))?;
        let extractor = Extractor::open(file)
            .map_err(|_| MediaError::UnsupportedFormat(path.display().to_string()))?;
        let mut tracks = extractor.tracks();
        let is = |f: &Format| mime_of(f).to_string_lossy().starts_with(kind);
        let at = tracks
            .iter()
            .position(is)
            .ok_or_else(|| MediaError::decode(path, format!("no {kind} track")))?;
        extractor.select(at).map_err(platform)?;
        let format = tracks.remove(at);
        let track = Self {
            extractor,
            mime: mime_of(&format),
            format,
            decoder: None,
            began: false,
            fed: false,
        };
        Ok((track, tracks))
    }

    fn start(&mut self) -> Result<&mut Codec, MediaError> {
        if self.decoder.is_none() {
            let codec = Codec::start(&self.mime, &self.format).map_err(|code| {
                tracing::warn!(code, mime = ?self.mime, "no decoder");
                MediaError::Unsupported(format!(
                    "{} on this phone",
                    self.mime.to_string_lossy().trim_start_matches("video/")
                ))
            })?;
            self.decoder = Some(codec);
            (self.began, self.fed) = (false, false);
        }
        Ok(self.decoder.as_mut().expect("just started"))
    }

    /// Goes on from the last keyframe before `time` (microseconds).
    fn seek(&mut self, time: i64) -> Result<(), MediaError> {
        self.extractor.seek(time).map_err(platform)?;
        match &self.decoder {
            Some(decoder) if self.began => decoder.flush().map_err(platform)?,
            _ => self.decoder = None,
        }
        self.fed = false;
        Ok(())
    }

    /// The next buffer the decoder puts out; `None` after the last. It gets as
    /// many samples as it takes, so it works ahead while BAE draws.
    fn next(&mut self, cancel: &AtomicBool) -> Result<Option<Lent>, MediaError> {
        self.start()?;
        let decoder = self.decoder.as_ref().expect("just started");
        let began = Instant::now();
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(MediaError::Canceled);
            }
            while !self.fed {
                match decoder.feed(&self.extractor).map_err(platform)? {
                    Some(end) => self.fed = end,
                    None => break,
                }
            }
            match decoder.output(5_000).map_err(platform)? {
                Output::Buffer(index, info) => {
                    self.began = true;
                    if info.size <= 0 {
                        self.release(Lent { index, info });
                        if info.flags & ffi::END != 0 {
                            return Ok(None);
                        }
                        return self.next(cancel);
                    }
                    return Ok(Some(Lent { index, info }));
                }
                Output::NewFormat => self.began = true,
                Output::Later if began.elapsed() < ANSWERS_WITHIN => {}
                Output::Later => {
                    return Err(MediaError::Platform {
                        framework: "MediaCodec",
                        message: "the decoder does not answer".into(),
                    });
                }
            }
        }
    }

    fn release(&mut self, lent: Lent) {
        if let Some(decoder) = &mut self.decoder {
            decoder.release(lent.index);
        }
    }
}

fn mime_of(format: &Format) -> CString {
    format.text(c"mime").unwrap_or_default()
}

// ---- movies -----------------------------------------------------------------

/// The movies Android reads.
#[derive(Debug)]
pub(crate) struct Movies;

impl MediaFormat for Movies {
    fn id(&self) -> &str {
        "mediacodec"
    }

    fn extensions(&self) -> &[&str] {
        &[
            "mp4", "mov", "m4v", "qt", "3gp", "mkv", "webm", "ts", "mts", "m2ts", "avi",
        ]
    }

    fn sniff(&self, header: &[u8]) -> bool {
        // (Matroska and WebM.)
        sniff_iso_bmff(header) || header.starts_with(&[0x1a, 0x45, 0xdf, 0xa3])
    }

    fn is_image(&self) -> bool {
        false
    }

    fn open(&self, path: &Path) -> Result<Box<dyn MediaSource>, MediaError> {
        Ok(Box::new(Source::open(path)?))
    }
}

struct Source {
    info: MediaInfo,
    display: Display,
    track: Track,
    rate: FrameRate,
    /// When frame 0 is shown, in microseconds of the file.
    start: i64,
    /// The frame that comes next when the decoder goes on.
    next: Option<i64>,
    cancel: Arc<AtomicBool>,
}

/// How a picture is laid out in the decoder's buffer.
struct Picture<'a> {
    bytes: &'a [u8],
    /// Bits of a sample; more than 8 are in the high bits of two bytes.
    bits: u8,
    /// Cb and Cr side by side, else each in a plane of its own.
    pairs: bool,
    /// Bytes from a row to the next, and rows of luma in the buffer.
    stride: usize,
    rows: usize,
    left: usize,
    top: usize,
}

impl<'a> Picture<'a> {
    fn of(format: &Format, bytes: &'a [u8], video: &VideoInfo) -> Result<Self, MediaError> {
        let number = |name| {
            let value = format.int(name).and_then(|v| usize::try_from(v).ok());
            value.filter(|v| *v > 0)
        };
        let (bits, pairs) = match format.int(c"color-format") {
            // COLOR_FormatYUV420Planar, …PackedPlanar
            Some(19 | 20) => (8, false),
            // …SemiPlanar, …PackedSemiPlanar, …Flexible (every decoder that says so has pairs)
            Some(21 | 39 | 0x7f42_0888) => (8, true),
            // COLOR_FormatYUVP010
            Some(54) => (10, true),
            other => {
                return Err(MediaError::Unsupported(format!(
                    "pictures of the layout {other:?} from the decoder"
                )));
            }
        };
        let (width, height) = (video.width as usize, video.height as usize);
        let sample = usize::from(bits > 8) + 1;
        let mut stride = number(c"stride").unwrap_or(width * sample);
        if stride < width * sample {
            // (In samples.)
            stride *= sample;
        }
        let [left, top, ..] = format.rect(c"crop").unwrap_or_default();
        Ok(Self {
            bytes,
            bits,
            pairs,
            stride,
            rows: number(c"slice-height").unwrap_or(height),
            left: usize::try_from(left).unwrap_or(0) * sample,
            top: usize::try_from(top).unwrap_or(0),
        })
    }

    /// The planes from the picture's first sample on, and their strides: luma,
    /// then the pairs, or Cb and Cr.
    fn planes(&self) -> Option<Vec<(&'a [u8], u32)>> {
        let luma = self.stride * self.rows;
        let half = |n: usize| n / 2;
        let mut planes = vec![(self.top * self.stride + self.left, self.stride)];
        if self.pairs {
            planes.push((luma + half(self.top) * self.stride + self.left, self.stride));
        } else {
            let stride = half(self.stride);
            let at = luma + half(self.top) * stride + half(self.left);
            planes.push((at, stride));
            planes.push((at + stride * half(self.rows), stride));
        }
        planes
            .into_iter()
            .map(|(at, stride)| Some((self.bytes.get(at..)?, stride as u32)))
            .collect()
    }

    /// Tightly packed, Cb and Cr in pairs ([`YuvLayout`]).
    fn packed(&self, width: usize, height: usize) -> Option<Vec<u8>> {
        let planes = self.planes()?;
        let sample = usize::from(self.bits > 8) + 1;
        let (cw, ch) = (width.div_ceil(2), height.div_ceil(2));
        let row = |plane: usize, y: usize, length: usize| {
            let (bytes, stride) = planes[plane];
            let at = y * stride as usize;
            bytes.get(at..at + length)
        };
        let mut out = Vec::with_capacity((width * height + 2 * cw * ch) * sample);
        for y in 0..height {
            out.extend_from_slice(row(0, y, width * sample)?);
        }
        for y in 0..ch {
            if self.pairs {
                out.extend_from_slice(row(1, y, 2 * cw * sample)?);
            } else {
                let pairs = row(1, y, cw)?.iter().zip(row(2, y, cw)?);
                out.extend(pairs.flat_map(|(b, r)| [*b, *r]));
            }
        }
        Some(out)
    }
}

impl Source {
    fn open(path: &Path) -> Result<Self, MediaError> {
        let (track, others) = Track::open(path, "video/")?;
        let moov = crate::mp4::read_moov(path);
        let duration = track.format.long(c"durationUs").filter(|d| *d > 0);

        // The times of the first pictures: when the first is shown, and how often
        // one comes where the file has no table that says so.
        let mut times = Vec::new();
        while let Some(time) = track.extractor.time() {
            times.push(time);
            if times.len() == 240 || !track.extractor.advance() {
                break;
            }
        }
        track.extractor.seek(0).map_err(platform)?;
        times.sort_unstable();
        let start = times.first().copied().unwrap_or(0);
        let spread = |first: i64, last: i64, count: usize, ticks: f64| {
            (count > 1 && last > first).then(|| (count - 1) as f64 * ticks / (last - first) as f64)
        };
        let table = moov.as_deref().and_then(|moov| {
            let shown = crate::mp4::video_samples(moov)?.map(|s| s.presentation);
            let (first, last, count) = shown.fold((i64::MAX, i64::MIN, 0_usize), |(a, b, n), t| {
                (a.min(t), b.max(t), n + 1)
            });
            Some((count, spread(first, last, count, 1e7)))
        });
        let fragments = moov
            .as_deref()
            .and_then(|moov| crate::mp4::fragments(path, moov));
        // In fragments the first picture waits for the sound's encoder: the others are
        // counted from there.
        let start = start + fragments.map_or(0, |f| f.wait(1_000_000));
        let fps = table
            .and_then(|(_, fps)| fps)
            .or_else(|| Some(fragments?.rate()))
            .or_else(|| spread(start, *times.last()?, times.len(), 1e6))
            .or_else(|| track.format.int(c"frame-rate").map(f64::from))
            .filter(|fps| (0.1..=1000.0).contains(fps))
            .unwrap_or(30.0);
        let rate = FrameRate::from_fps(fps);
        let samples = fragments.map(|f| f.samples);
        let count = table
            .map(|(count, _)| count as u64)
            .or(samples)
            .or_else(|| {
                let seconds = duration? as f64 / 1e6;
                Some((seconds * rate.as_f64()).round().max(1.0) as u64)
            });

        let size = |name| {
            let value = track.format.int(name).and_then(|v| u32::try_from(v).ok());
            value.filter(|v| *v > 0)
        };
        let (Some(width), Some(height)) = (size(c"width"), size(c"height")) else {
            return Err(MediaError::decode(path, "a picture without a size"));
        };
        let deep = has_ten_bits(&track);
        // COLOR_FormatYUVP010, …YUV420Flexible
        let layout = if deep { 54 } else { 0x7f42_0888 };
        track.format.set_int(c"color-format", layout);
        let video = VideoInfo {
            width,
            height,
            pixel_aspect: match (size(c"sar-width"), size(c"sar-height")) {
                (Some(num), Some(den)) => PixelAspect::new(num, den),
                _ => PixelAspect::SQUARE,
            },
            frame_rate: Some(rate),
            frame_count: count,
            bit_depth: if deep { 10 } else { 8 },
            sample_type: SampleType::UInt,
            color: color_of(&track.format),
            alpha: AlphaMode::Opaque,
            alpha_unlabeled: false,
            matte: [0; 3],
            codec: codec_name(&track.mime.to_string_lossy()).to_owned(),
        };
        let info = MediaInfo {
            path: path.to_owned(),
            kind: MediaKind::Movie,
            format: "mediacodec".into(),
            video: Some(video),
            audio: others.iter().filter_map(sound_info).collect(),
            timecode: None,
            sequence: None,
        };
        let orientation = moov.as_deref().and_then(crate::mp4::orientation);
        Ok(Self {
            display: Display::new(&info, orientation.unwrap_or_default()),
            info,
            track,
            rate,
            start,
            next: Some(0),
            cancel: Arc::default(),
        })
    }

    /// The decoder's buffer with frame `index`.
    fn find(&mut self, index: i64) -> Result<Lent, MediaError> {
        check_index(&self.info, index)?;
        // (Whoever asks now is not the one who was called off.)
        self.cancel.store(false, Ordering::Relaxed);
        let _timer = crate::timing::Timed::new(crate::timing::Stage::Decode);
        let frame = 1e6 / self.rate.as_f64();
        let next = self.next.take();
        if next.is_none_or(|next| !(0..=READ_AHEAD_SKIP).contains(&(index - next))) {
            // A little after the frame's time: one rounded to before it would begin
            // a whole group of pictures earlier.
            let time = self.start + ((index as f64 + 0.25) * frame) as i64;
            self.track.seek(time)?;
        }
        while let Some(lent) = self.track.next(&self.cancel)? {
            let at = ((lent.info.time - self.start) as f64 / frame).round() as i64;
            if at.max(0) >= index {
                self.next = Some(index + 1);
                return Ok(lent);
            }
            self.track.release(lent);
        }
        Err(MediaError::decode(&self.info.path, "end of video"))
    }

    /// Frame `index` as `with` wants it, which reads it in the decoder's buffer.
    fn picture<R>(
        &mut self,
        index: i64,
        with: impl FnOnce(&Picture<'_>, &VideoInfo, &Display) -> Result<R, MediaError>,
    ) -> Result<R, MediaError> {
        let lent = self.find(index)?;
        let decoder = self.track.decoder.as_ref().expect("it lent a buffer");
        let video = self.info.video.as_ref().expect("a movie has a picture");
        let result = (|| {
            let bytes = decoder.bytes(lent.index, &lent.info);
            let (Some(bytes), Some(format)) = (bytes, decoder.format()) else {
                return Err(MediaError::decode(&self.info.path, "no picture"));
            };
            with(&Picture::of(&format, bytes, video)?, video, &self.display)
        })();
        self.track.release(lent);
        result
    }
}

impl MediaSource for Source {
    fn info(&self) -> &MediaInfo {
        self.display.info(&self.info)
    }

    fn interrupt_handle(&self) -> Option<Arc<AtomicBool>> {
        Some(self.cancel.clone())
    }

    fn decode_cpu(&mut self, request: &FrameRequest) -> Result<CpuFrame, MediaError> {
        self.picture(request.index, |picture, video, display| {
            let (width, height) = (video.width, video.height);
            let layout = YuvLayout {
                width,
                height,
                bits: picture.bits,
                sub: yuv::HALF,
            };
            let transform = YuvTransform::new(&video.color, picture.bits, width, height);
            let (format, data) = picture
                .packed(width as usize, height as usize)
                .and_then(|data| yuv::to_rgb(&data, layout, width, height, &transform))
                .ok_or_else(|| MediaError::Unsupported("a picture that is too small".into()))?;
            Ok(display.orientation.frame(CpuFrame {
                width,
                height,
                format,
                data,
                alpha: AlphaMode::Opaque,
                color: ColorInfo {
                    matrix: MatrixCoefficients::Identity,
                    range: ColorRange::Full,
                    ..video.color.clone()
                },
                pixel_aspect: video.pixel_aspect,
            }))
        })
    }

    fn decode_gpu(
        &mut self,
        request: &FrameRequest,
        gpu: &MediaGpu,
    ) -> Result<GpuFrame, MediaError> {
        self.picture(request.index, |picture, video, display| {
            crate::timing::note_decoder("MediaCodec".into());
            let planes = picture
                .planes()
                .ok_or_else(|| MediaError::Unsupported("a picture that is too small".into()))?;
            let shift = if picture.bits > 8 {
                16 - picture.bits
            } else {
                0
            };
            gpu.upload_planes(
                &planes,
                video,
                picture.bits,
                shift,
                [2, 2],
                display.orientation,
                request,
            )
        })
    }
}

/// Whether the track has 10 bits a sample, from its profile
/// (`MediaCodecInfo.CodecProfileLevel`).
fn has_ten_bits(track: &Track) -> bool {
    let profile = track.format.int(c"profile");
    match track.mime.to_bytes() {
        // Main10, Main10HDR10, Main10HDR10Plus
        b"video/hevc" => matches!(profile, Some(0x2 | 0x1000 | 0x2000)),
        // Profile2, Profile2HDR, Profile2HDR10Plus
        b"video/x-vnd.on2.vp9" => matches!(profile, Some(0x4 | 0x1000 | 0x4000)),
        // ProfileMain10, …HDR10, …HDR10Plus
        b"video/av01" => matches!(profile, Some(0x2 | 0x1000 | 0x2000)),
        _ => false,
    }
}

/// The tags of the file (`MediaFormat.KEY_COLOR_*`).
fn color_of(format: &Format) -> ColorInfo {
    let (primaries, matrix) = match format.int(c"color-standard") {
        Some(1) => (1, 1),
        // BT601_PAL, BT601_NTSC, BT2020
        Some(2) => (5, 6),
        Some(4) => (6, 6),
        Some(6) => (9, 9),
        _ => (2, 2),
    };
    let transfer = match format.int(c"color-transfer") {
        // LINEAR, SDR_VIDEO, ST2084, HLG
        Some(1) => 8,
        Some(3) => 1,
        Some(6) => 16,
        Some(7) => 18,
        _ => 2,
    };
    let full = format.int(c"color-range") == Some(1);
    ColorInfo::from_cicp(primaries, transfer, matrix, full)
}

/// A track's type as the other systems' readers name its codec.
fn codec_name(mime: &str) -> &str {
    match mime {
        "video/avc" => "h264",
        "video/hevc" => "hevc",
        "video/av01" => "av1",
        "video/x-vnd.on2.vp8" => "vp8",
        "video/x-vnd.on2.vp9" => "vp9",
        "video/mp4v-es" => "mpeg4",
        "video/3gpp" => "h263",
        "video/mpeg2" => "mpeg2video",
        "audio/mp4a-latm" => "aac",
        "audio/mpeg" => "mp3",
        "audio/raw" => "pcm_s16le",
        other => other.split_once('/').map_or(other, |(_, name)| name),
    }
}

fn sound_info(format: &Format) -> Option<AudioInfo> {
    let mime = mime_of(format);
    let mime = mime.to_str().ok().filter(|m| m.starts_with("audio/"))?;
    let sample_rate = u32::try_from(format.int(c"sample-rate")?).ok()?;
    Some(AudioInfo {
        sample_rate,
        channels: u16::try_from(format.int(c"channel-count")?).ok()?,
        frame_count: format
            .long(c"durationUs")
            .map(|d| (d as f64 * f64::from(sample_rate) / 1e6).round() as u64),
        codec: codec_name(mime).to_owned(),
    })
}
