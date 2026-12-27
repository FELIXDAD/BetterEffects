//! Movies and sound on Android, read by the system: MediaExtractor takes the
//! file apart, MediaCodec decodes, in the phone's decoder chip where it has one.
//! The pictures stay Y'CbCr and become colours on the GPU, by the pass that does
//! it for the other systems' decoders ([`MediaGpu::upload_planes`]).

pub(crate) mod encode;
mod ffi;
pub(crate) mod sound;

use std::ffi::{CStr, CString};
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
    /// Where it goes on from: the last [`Self::seek`].
    from: i64,
    /// Android's own decoder is taken instead of the phone's, which failed.
    software: bool,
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
            from: 0,
            software: false,
        };
        Ok((track, tracks))
    }

    fn start(&mut self) -> Result<&mut Codec, MediaError> {
        if self.decoder.is_none() {
            let start = |name: Option<&'static CStr>| Codec::start(&self.mime, name, &self.format);
            let own = || {
                let names = own_decoders(&self.mime).iter().copied();
                names.fold(Err(-1), |codec, name| codec.or_else(|_| start(Some(name))))
            };
            let codec = match self.software {
                false => start(None).or_else(|_| own()),
                true => own(),
            };
            let codec = codec.map_err(|code| {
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
        (self.fed, self.from) = (false, time);
        Ok(())
    }

    /// The next buffer the decoder puts out; `None` after the last.
    fn next(&mut self, cancel: &AtomicBool) -> Result<Option<Lent>, MediaError> {
        let mut step = self.step(cancel);
        // Not every phone's decoder can do what it is chosen for (10 bits).
        if let Err(MediaError::Platform { message, .. }) = &step
            && !self.began
            && !self.software
        {
            tracing::warn!(mime = ?self.mime, "{message}; trying Android's own decoder");
            (self.software, self.decoder) = (true, None);
            self.seek(self.from)?;
            step = self.step(cancel);
        }
        if matches!(step, Err(MediaError::Platform { .. })) {
            // It is of no more use: the next picture gets another.
            self.decoder = None;
        }
        step.map_err(|error| match error {
            MediaError::Platform { .. } if !self.began => {
                let bits = if has_ten_bits(self) { " 10-bit" } else { "" };
                let kind = self.mime.to_string_lossy();
                let kind = codec_name(&kind).to_uppercase();
                MediaError::Unsupported(format!("{kind}{bits} on this phone"))
            }
            error => error,
        })
    }

    /// [`Self::next`] of this decoder. It gets as many samples as it takes, so it
    /// works ahead while BAE draws.
    fn step(&mut self, cancel: &AtomicBool) -> Result<Option<Lent>, MediaError> {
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
                        return self.step(cancel);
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

/// The decoders that come with Android itself, for the kinds of movies BAE reads.
fn own_decoders(mime: &CStr) -> &'static [&'static CStr] {
    match mime.to_bytes() {
        b"video/avc" => &[c"c2.android.avc.decoder"],
        b"video/hevc" => &[c"c2.android.hevc.decoder"],
        b"video/x-vnd.on2.vp8" => &[c"c2.android.vp8.decoder"],
        b"video/x-vnd.on2.vp9" => &[c"c2.android.vp9.decoder"],
        b"video/av01" => &[c"c2.android.av1-dav1d.decoder", c"c2.android.av1.decoder"],
        b"video/mp4v-es" => &[c"c2.android.mpeg4.decoder"],
        b"video/3gpp" => &[c"c2.android.h263.decoder"],
        _ => &[],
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

/// Where the samples of a plane are: the first of the picture, and the bytes from
/// one to the next and from row to row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Plane {
    at: usize,
    step: usize,
    stride: usize,
}

/// A picture in a buffer of the decoder's.
struct Picture<'a> {
    bytes: &'a [u8],
    /// Bits of a sample; more than 8 are in the high bits of two bytes.
    bits: u8,
    /// Y', Cb, Cr; the last two half as wide and high.
    planes: [Plane; 3],
}

impl<'a> Picture<'a> {
    fn of(format: &Format, bytes: &'a [u8], video: &VideoInfo) -> Result<Self, MediaError> {
        let described = format.bytes(c"image-data").and_then(described);
        let (bits, mut planes) = match described {
            Some(described) => described,
            None => usual(format, video)?,
        };
        let [left, top, ..] = format.rect(c"crop").unwrap_or_default();
        let [left, top] = [left, top].map(|v| usize::try_from(v).unwrap_or(0));
        for (i, plane) in planes.iter_mut().enumerate() {
            let half = usize::from(i > 0) + 1;
            plane.at += left / half * plane.step + top / half * plane.stride;
        }
        Ok(Self {
            bytes,
            bits,
            planes,
        })
    }

    /// Cb and Cr are side by side.
    fn has_pairs(&self) -> bool {
        let sample = usize::from(self.bits > 8) + 1;
        let [_, cb, cr] = self.planes;
        cb.step == 2 * sample
            && cr
                == Plane {
                    at: cb.at + sample,
                    ..cb
                }
    }

    /// The planes as they are in the buffer, and their strides: luma, then the
    /// pairs, or Cb and Cr. `None` where they are in another order.
    fn rows(&self) -> Option<Vec<(&'a [u8], u32)>> {
        let sample = usize::from(self.bits > 8) + 1;
        let [y, cb, cr] = self.planes;
        let planes = match self.has_pairs() {
            true => vec![y, cb],
            false if cb.step == sample && cr.step == sample => vec![y, cb, cr],
            false => return None,
        };
        planes
            .into_iter()
            .map(|p| Some((self.bytes.get(p.at..)?, p.stride as u32)))
            .collect()
    }

    /// Tightly packed, Cb and Cr in pairs ([`YuvLayout`]).
    fn packed(&self, width: usize, height: usize) -> Option<Vec<u8>> {
        let sample = usize::from(self.bits > 8) + 1;
        let (cw, ch) = (width.div_ceil(2), height.div_ceil(2));
        let [luma, cb, cr] = self.planes;
        let row = |plane: Plane, y: usize, samples: usize| {
            let at = plane.at + y * plane.stride;
            self.bytes.get(at..at + (samples - 1) * plane.step + sample)
        };
        let mut out = Vec::with_capacity((width * height + 2 * cw * ch) * sample);
        for y in 0..height {
            let row = row(luma, y, width)?;
            match luma.step == sample {
                true => out.extend_from_slice(row),
                false => out.extend(row.chunks(luma.step).flat_map(|s| &s[..sample])),
            }
        }
        for y in 0..ch {
            if self.has_pairs() {
                let at = cb.at + y * cb.stride;
                out.extend_from_slice(self.bytes.get(at..at + 2 * cw * sample)?);
                continue;
            }
            let [cb, cr] = [(cb, row(cb, y, cw)?), (cr, row(cr, y, cw)?)]
                .map(|(plane, row)| row.chunks(plane.step).map(|s| &s[..sample]));
            out.extend(cb.zip(cr).flat_map(|(cb, cr)| cb.iter().chain(cr)));
        }
        Some(out)
    }
}

/// The layout Android describes with a picture (`MediaImage2` in its
/// `VideoAPI.h`): `COLOR_FormatYUV420Flexible` alone does not say it.
fn described(image: &[u8]) -> Option<(u8, [Plane; 3])> {
    let numbers = image.as_chunks::<4>().0;
    let number = |i: usize| numbers.get(i).map(|b| u32::from_ne_bytes(*b) as usize);
    // YUV or YUVA; planes, width, height, bits, bits with those left empty.
    let (1 | 2, bits, room) = (number(0)?, number(4)?, number(5)?) else {
        return None;
    };
    let plane = |i: usize| {
        let at = 6 + 5 * i;
        // (An image that is upside down has a negative stride: too large here.)
        let plane = Plane {
            at: number(at)?,
            step: number(at + 1)?,
            stride: number(at + 2)?,
        };
        let half = if i > 0 { 2 } else { 1 };
        let fits = plane.step >= room / 8 && plane.step <= 16 && plane.stride < 1 << 20;
        (fits && [number(at + 3)?, number(at + 4)?] == [half; 2]).then_some(plane)
    };
    let bits = match (bits, room) {
        (8, 8) => 8,
        (10, 16) => 10,
        _ => return None,
    };
    Some((bits, [plane(0)?, plane(1)?, plane(2)?]))
}

/// The layout a color format has where the picture comes without a description.
fn usual(format: &Format, video: &VideoInfo) -> Result<(u8, [Plane; 3]), MediaError> {
    let number = |name| {
        let value = format.int(name).and_then(|v| usize::try_from(v).ok());
        value.filter(|v| *v > 0)
    };
    let (bits, pairs) = match format.int(c"color-format") {
        // COLOR_FormatYUV420Planar, …PackedPlanar, …Flexible
        Some(19 | 20 | 0x7f42_0888) => (8, false),
        // …SemiPlanar, …PackedSemiPlanar
        Some(21 | 39) => (8, true),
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
    let rows = number(c"slice-height").unwrap_or(height);
    let plane = |at, step, stride| Plane { at, step, stride };
    let luma = stride * rows;
    let [cb, cr] = match pairs {
        true => [0, sample].map(|at| plane(luma + at, 2 * sample, stride)),
        false => [0, stride / 2 * (rows / 2)].map(|at| plane(luma + at, sample, stride / 2)),
    };
    Ok((bits, [plane(0, sample, stride), cb, cr]))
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
        // (Decoders take these and give wrong pictures.)
        let chroma = moov.as_deref().and_then(|moov| {
            crate::mp4::avc_layout(moov).or_else(|| crate::mp4::hevc_layout(moov))
        });
        let avc = track.mime.to_bytes() == b"video/avc";
        if let Some((chroma, bits)) = chroma.filter(|&(c, b)| c > 1 || avc && b > 8) {
            let kind = ["4:0:0", "4:2:0", "4:2:2", "4:4:4"][usize::from(chroma & 3)];
            return Err(MediaError::Unsupported(format!(
                "{} {kind} {bits}-bit on Android",
                if avc { "H.264" } else { "HEVC" }
            )));
        }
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
            let (Some(bytes), Some(format)) = (bytes, decoder.format_of(lent.index)) else {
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
            let small = || MediaError::Unsupported("a picture that is too small".into());
            let [width, height] = [video.width, video.height].map(|v| v as usize);
            let packed;
            let planes = match picture.rows() {
                Some(planes) => planes,
                None => {
                    packed = picture.packed(width, height).ok_or_else(small)?;
                    let row = width * (usize::from(picture.bits > 8) + 1);
                    let (luma, pairs) = packed.split_at(row * height);
                    let pair = row.next_multiple_of(2 * (row / width));
                    vec![(luma, row as u32), (pairs, pair as u32)]
                }
            };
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

#[cfg(test)]
mod tests {
    use super::*;

    /// `MediaImage2`, with the planes' offsets, steps and strides.
    fn image(bits: u32, room: u32, planes: [[i32; 3]; 3]) -> Vec<u8> {
        let mut numbers = vec![1, 3, 192, 128, bits, room];
        for (i, plane) in planes.into_iter().enumerate() {
            let half = if i > 0 { 2 } else { 1 };
            numbers.extend(plane.map(i32::cast_unsigned));
            numbers.extend([half; 2]);
        }
        numbers.extend([0; 5]);
        numbers.into_iter().flat_map(u32::to_ne_bytes).collect()
    }

    #[test]
    fn a_layout_is_read_from_its_description() {
        let plane = |at, step, stride| Plane { at, step, stride };
        let separate = image(8, 8, [[0, 1, 192], [24_576, 1, 96], [30_720, 1, 96]]);
        let planes = [plane(0, 1, 192), plane(24_576, 1, 96), plane(30_720, 1, 96)];
        assert_eq!(described(&separate), Some((8, planes)));
        // Cr before Cb.
        let pairs = image(8, 8, [[0, 1, 256], [32_769, 2, 256], [32_768, 2, 256]]);
        let planes = [
            plane(0, 1, 256),
            plane(32_769, 2, 256),
            plane(32_768, 2, 256),
        ];
        assert_eq!(described(&pairs), Some((8, planes)));
        let deep = image(10, 16, [[0, 2, 384], [49_152, 4, 384], [49_154, 4, 384]]);
        assert_eq!(described(&deep).unwrap().0, 10);
        // Upside down, or not a picture of Y'CbCr.
        assert_eq!(described(&image(8, 8, [[0, 1, -192]; 3])), None);
        assert_eq!(described(&[0; 104]), None);
        assert_eq!(described(&[1, 0]), None);
    }

    /// Written by the phone's encoder and read by its decoder, a colour is what it was.
    #[test]
    fn an_exported_movie_keeps_its_colours() {
        use crate::{EncodeSettings, MediaEncoders, MediaFormats, OpenOptions, VideoCodec};
        let folder = tempfile::tempdir().unwrap();
        for (codec, width, height) in [
            (VideoCodec::H264, 1280, 720),
            (VideoCodec::H264, 640, 480),
            (VideoCodec::Hevc, 1280, 720),
        ] {
            for rgb in [[200, 60, 30], [30, 180, 60], [20, 40, 220], [240, 240, 240]] {
                let path = folder.path().join("colour.mp4");
                let settings = EncodeSettings::new(&path, codec, width, height, FrameRate::FPS_25);
                let encoder = MediaEncoders::builtin().create(&settings);
                let mut encoder = match (codec, encoder) {
                    // (Not every phone writes it.)
                    (VideoCodec::Hevc, Err(error)) => {
                        println!("no HEVC: {error}");
                        break;
                    }
                    (_, encoder) => encoder.unwrap(),
                };
                let [r, g, b] = rgb;
                let frame = CpuFrame {
                    width,
                    height,
                    format: crate::PixelFormat::Rgba8,
                    data: [r, g, b, 255].repeat((width * height) as usize),
                    alpha: AlphaMode::Opaque,
                    color: ColorInfo::srgb(),
                    pixel_aspect: PixelAspect::SQUARE,
                };
                for _ in 0..5 {
                    encoder.push_frame(&frame).unwrap();
                }
                encoder.finish().unwrap();
                let mut movie = MediaFormats::builtin()
                    .open(&path, &OpenOptions::default())
                    .unwrap();
                let video = movie.info().video.clone().unwrap();
                assert_eq!((video.width, video.height), (width, height));
                assert_eq!(video.frame_count, Some(5), "{codec:?}");
                assert_eq!(video.color.matrix, settings.color.matrix, "{codec:?}");
                let read = movie.decode_cpu(&FrameRequest::new(2)).unwrap();
                let read = read.pixel_f32(width / 2, height / 2);
                let read = [0, 1, 2].map(|i| (read[i] * 255.0).round());
                println!("{codec:?} {width}x{height}: {rgb:?} read as {read:?}");
                for (read, was) in read.into_iter().zip(rgb) {
                    let off = (read - f32::from(was)).abs();
                    assert!(off <= 4.0, "{codec:?} {width}×{height}: {rgb:?}, {read:?}");
                }
            }
        }
    }

    #[test]
    fn a_picture_is_packed_whatever_its_layout() {
        // 4 × 2: Y' 1 to 8, Cb 10 and 11, Cr 20 and 21.
        let packed = [1, 2, 3, 4, 5, 6, 7, 8, 10, 20, 11, 21];
        let plane = |at, step, stride| Plane { at, step, stride };
        for (bytes, planes, has_rows) in [
            (
                &[1, 2, 3, 4, 0, 5, 6, 7, 8, 0, 10, 11, 0, 20, 21][..],
                [plane(0, 1, 5), plane(10, 1, 3), plane(13, 1, 3)],
                true,
            ),
            (
                &[1, 2, 3, 4, 5, 6, 7, 8, 10, 20, 11, 21],
                [plane(0, 1, 4), plane(8, 2, 4), plane(9, 2, 4)],
                true,
            ),
            (
                &[1, 2, 3, 4, 5, 6, 7, 8, 20, 10, 21, 11],
                [plane(0, 1, 4), plane(9, 2, 4), plane(8, 2, 4)],
                false,
            ),
        ] {
            let picture = Picture {
                bytes,
                bits: 8,
                planes,
            };
            assert_eq!(picture.packed(4, 2).unwrap(), packed);
            assert_eq!(picture.rows().is_some(), has_rows);
        }
    }
}
