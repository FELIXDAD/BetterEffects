//! Linux movie decoding, encoding and trimming through the system `ffmpeg` and
//! `ffprobe` executables (zero static FFmpeg linkage, ABI-independent across
//! Linux distributions).
//!
//! * [`FfmpegFormat`] probes movies with `ffprobe` and streams decoded RGBA
//!   frames from a persistent `ffmpeg` pipe so sequential playback / rendering
//!   avoids per-frame process startup, seeking only on random jumps.
//! * [`FfmpegWriterFormat`] encodes H.264, HEVC and ProRes movies via `ffmpeg`
//!   stdin (`rawvideo` RGBA8 / RGBA16), muxing optional AAC / PCM audio cleanly
//!   without dual-pipe deadlock.
//! * [`FfmpegTrimmer`] performs GOP passthrough (`-c copy`) or re-encoded
//!   clip trimming for `.baez` project packaging.

use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::OnceLock;
use std::time::Instant;

use crate::audio::AudioBuffer;
use crate::export::{
    EncodeOutput, EncodeSettings, EncodeStats, Encoder, EncoderFormat, ProResProfile, VideoCodec,
    convert_frame_cow,
};
use crate::frame::{CpuFrame, FrameRequest, PixelFormat};
use crate::meta::{
    AlphaMode, AudioInfo, ColorInfo, ColorPrimaries, ColorRange, MatrixCoefficients, MediaInfo,
    MediaKind, PixelAspect, SampleType, TransferFunction, VideoInfo,
};
use crate::source::{MediaError, MediaFormat, MediaSource, check_index};
use crate::time::{FrameRate, Timecode};
use crate::trim::{TrimMode, TrimRequest, TrimResult, Trimmer, plan_trim};

fn ffmpeg_bin() -> String {
    std::env::var("BAE_FFMPEG")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "ffmpeg".into())
}

fn ffprobe_bin() -> String {
    std::env::var("BAE_FFPROBE")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "ffprobe".into())
}

fn has_tool(bin: &str) -> bool {
    Command::new(bin)
        .arg("-version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Whether `ffmpeg` is available on the system.
pub fn ffmpeg_available() -> bool {
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    *AVAILABLE.get_or_init(|| has_tool(&ffmpeg_bin()))
}

/// Whether `ffprobe` is available on the system.
pub fn ffprobe_available() -> bool {
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    *AVAILABLE.get_or_init(|| has_tool(&ffprobe_bin()))
}

// ---- decoder ---------------------------------------------------------------

const MOVIE_EXTENSIONS: &[&str] = &[
    "mp4", "mov", "m4v", "mkv", "webm", "avi", "ts", "mts", "m2ts", "flv", "wmv", "mxf", "ogv",
];

/// Linux movie format backed by system `ffprobe` + `ffmpeg`.
pub struct FfmpegFormat;

impl MediaFormat for FfmpegFormat {
    fn id(&self) -> &str {
        "linux-ffmpeg"
    }

    fn extensions(&self) -> &[&str] {
        MOVIE_EXTENSIONS
    }

    fn sniff(&self, header: &[u8]) -> bool {
        if header.len() >= 8
            && matches!(
                &header[4..8],
                b"ftyp" | b"moov" | b"mdat" | b"wide" | b"free"
            )
        {
            return true;
        }
        // Matroska / WebM EBML header.
        if header.len() >= 4 && header[..4] == [0x1a, 0x45, 0xdf, 0xa3] {
            return true;
        }
        // AVI: RIFF....AVI
        if header.len() >= 12 && &header[..4] == b"RIFF" && &header[8..12] == b"AVI " {
            return true;
        }
        // FLV.
        if header.len() >= 4 && &header[..3] == b"FLV" && header[3] == 1 {
            return true;
        }
        // ASF / WMV.
        if header.len() >= 16
            && header[..16]
                == [
                    0x30, 0x26, 0xb2, 0x75, 0x8e, 0x66, 0xcf, 0x11, 0xa6, 0xd9, 0x00, 0xaa, 0x00,
                    0x62, 0xce, 0x6c,
                ]
        {
            return true;
        }
        false
    }

    fn is_image(&self) -> bool {
        false
    }

    fn accepts(&self, _path: &Path) -> bool {
        ffmpeg_available() && ffprobe_available()
    }

    fn open(&self, path: &Path) -> Result<Box<dyn MediaSource>, MediaError> {
        if !ffmpeg_available() || !ffprobe_available() {
            return Err(MediaError::Unsupported(
                "ffmpeg and ffprobe are required to read movies on Linux (install ffmpeg)".into(),
            ));
        }
        let info = probe_movie(path)?;
        Ok(Box::new(FfmpegSource {
            info,
            stream: None,
            last_frame: None,
            sync_cache: None,
        }))
    }
}

struct ActiveStream {
    child: Child,
    stdout: BufReader<ChildStdout>,
    next_frame: i64,
    width: u32,
    height: u32,
}

impl Drop for ActiveStream {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Stateful streaming video decoder using a persistent `ffmpeg` pipe.
struct FfmpegSource {
    info: MediaInfo,
    stream: Option<ActiveStream>,
    last_frame: Option<(i64, CpuFrame)>,
    sync_cache: Option<Vec<i64>>,
}

impl FfmpegSource {
    fn open_stream(&mut self, start_frame: i64) -> Result<(), MediaError> {
        self.stream = None;
        let video = self.info.video.as_ref().ok_or_else(|| {
            MediaError::decode(&self.info.path, "source contains no video stream")
        })?;
        let rate = video.frame_rate.unwrap_or(FrameRate::FPS_30);
        let target_sec = start_frame as f64 / rate.as_f64();

        let mut cmd = Command::new(ffmpeg_bin());
        cmd.args(["-v", "error", "-nostdin"]);
        // Fast coarse seek before -i, then frame-accurate trim after -i when seeking forward.
        if start_frame > 0 {
            let coarse = (target_sec - 2.0).max(0.0);
            let fine = (target_sec - coarse).max(0.0);
            if coarse > 0.0 {
                cmd.args(["-ss", &format!("{coarse:.6}")]);
            }
            cmd.arg("-i").arg(&self.info.path);
            if fine > 0.0 {
                cmd.args(["-ss", &format!("{fine:.6}")]);
            }
        } else {
            cmd.arg("-i").arg(&self.info.path);
        }
        cmd.args([
            "-map", "0:v:0", "-an", "-sn", "-dn", "-vsync", "0", "-f", "rawvideo", "-pix_fmt",
            "rgba", "pipe:1",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

        let mut child = cmd
            .spawn()
            .map_err(|e| MediaError::io(&self.info.path, e))?;
        let stdout = child.stdout.take().ok_or_else(|| {
            MediaError::decode(&self.info.path, "failed to open ffmpeg stdout pipe")
        })?;
        let frame_bytes = (video.width as usize) * (video.height as usize) * 4;
        self.stream = Some(ActiveStream {
            child,
            stdout: BufReader::with_capacity(frame_bytes.min(16 * 1024 * 1024), stdout),
            next_frame: start_frame,
            width: video.width,
            height: video.height,
        });
        Ok(())
    }

    fn read_next_frame(&mut self) -> Result<CpuFrame, MediaError> {
        let video = self.info.video.as_ref().ok_or_else(|| {
            MediaError::decode(&self.info.path, "source contains no video stream")
        })?;
        let stream = self
            .stream
            .as_mut()
            .ok_or_else(|| MediaError::decode(&self.info.path, "decoder stream not open"))?;
        let len = (stream.width as usize) * (stream.height as usize) * 4;
        let mut data = vec![0u8; len];
        if let Err(e) = stream.stdout.read_exact(&mut data) {
            self.stream = None;
            return Err(MediaError::decode(
                &self.info.path,
                format!("unexpected end of ffmpeg video stream: {e}"),
            ));
        }
        stream.next_frame += 1;
        Ok(CpuFrame {
            width: stream.width,
            height: stream.height,
            format: PixelFormat::Rgba8,
            data,
            alpha: video.alpha,
            color: video.color.clone(),
            pixel_aspect: video.pixel_aspect,
        })
    }
}

impl MediaSource for FfmpegSource {
    fn info(&self) -> &MediaInfo {
        &self.info
    }

    fn decode_cpu(&mut self, request: &FrameRequest) -> Result<CpuFrame, MediaError> {
        check_index(&self.info, request.index)?;
        if let Some((idx, frame)) = &self.last_frame
            && *idx == request.index
        {
            return Ok(frame.clone());
        }

        const MAX_SKIP_FORWARD: i64 = 12;
        let need_reopen = match &self.stream {
            Some(s) => {
                request.index < s.next_frame || request.index - s.next_frame > MAX_SKIP_FORWARD
            }
            None => true,
        };
        if need_reopen {
            self.open_stream(request.index)?;
        }

        let skip = self
            .stream
            .as_ref()
            .map_or(0, |s| (request.index - s.next_frame).max(0));
        for _ in 0..skip {
            let _ = self.read_next_frame()?;
        }

        let frame = self.read_next_frame()?;
        self.last_frame = Some((request.index, frame.clone()));
        Ok(frame)
    }

    fn sync_frames(&mut self) -> Option<Vec<i64>> {
        if let Some(cached) = &self.sync_cache {
            return Some(cached.clone());
        }
        let rate = self.info.video.as_ref()?.frame_rate?;
        let out = Command::new(ffprobe_bin())
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-skip_frame",
                "nokey",
                "-show_entries",
                "frame=best_effort_timestamp_time",
                "-of",
                "json",
            ])
            .arg(&self.info.path)
            .stdin(Stdio::null())
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let val: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
        let frames = val.get("frames")?.as_array()?;
        let mut indices: Vec<i64> = frames
            .iter()
            .filter_map(|f| {
                let sec: f64 = f
                    .get("best_effort_timestamp_time")?
                    .as_str()?
                    .parse()
                    .ok()?;
                Some((sec * rate.as_f64()).round().max(0.0) as i64)
            })
            .collect();
        indices.sort_unstable();
        indices.dedup();
        if indices.is_empty() {
            return None;
        }
        self.sync_cache = Some(indices.clone());
        Some(indices)
    }
}

fn parse_timecode(s: &str) -> Option<Timecode> {
    let drop_frame = s.contains(';');
    let parts: Vec<u8> = s
        .split([':', ';'])
        .map(|p| p.trim().parse::<u8>().ok())
        .collect::<Option<Vec<_>>>()?;
    if parts.len() != 4 {
        return None;
    }
    Some(Timecode {
        hours: parts[0],
        minutes: parts[1],
        seconds: parts[2],
        frames: parts[3],
        drop_frame,
    })
}

fn parse_ratio(s: &str) -> Option<(u32, u32)> {
    let (a, b) = s.split_once('/').or_else(|| s.split_once(':'))?;
    let num: u32 = a.trim().parse().ok()?;
    let den: u32 = b.trim().parse().ok()?;
    (num > 0 && den > 0).then_some((num, den))
}

fn map_primaries(name: Option<&str>) -> ColorPrimaries {
    match name {
        Some("bt709") => ColorPrimaries::Bt709,
        Some("bt470m") => ColorPrimaries::Bt470M,
        Some("bt470bg") => ColorPrimaries::Bt601Pal,
        Some("smpte170m" | "smpte240m") => ColorPrimaries::Bt601Ntsc,
        Some("film") => ColorPrimaries::Film,
        Some("bt2020") => ColorPrimaries::Bt2020,
        Some("smpte428") => ColorPrimaries::Xyz,
        Some("smpte431") => ColorPrimaries::DciP3,
        Some("smpte432") => ColorPrimaries::DisplayP3,
        _ => ColorPrimaries::Unspecified,
    }
}

fn map_transfer(name: Option<&str>) -> TransferFunction {
    match name {
        Some("bt709" | "smpte170m" | "bt2020-10" | "bt2020-12") => TransferFunction::Bt709,
        Some("iec61966-2-1") => TransferFunction::Srgb,
        Some("linear") => TransferFunction::Linear,
        Some("smpte2084") => TransferFunction::Pq,
        Some("arib-std-b67") => TransferFunction::Hlg,
        Some("gamma22") => TransferFunction::Gamma(2.2),
        Some("gamma28") => TransferFunction::Gamma(2.8),
        _ => TransferFunction::Unspecified,
    }
}

fn map_matrix(name: Option<&str>) -> MatrixCoefficients {
    match name {
        Some("gbr") => MatrixCoefficients::Identity,
        Some("bt709") => MatrixCoefficients::Bt709,
        Some("bt470bg" | "smpte170m") => MatrixCoefficients::Bt601,
        Some("bt2020nc") => MatrixCoefficients::Bt2020Ncl,
        Some("bt2020c") => MatrixCoefficients::Bt2020Cl,
        _ => MatrixCoefficients::Unspecified,
    }
}

fn pix_fmt_has_alpha(pix_fmt: &str) -> bool {
    pix_fmt.starts_with("yuva")
        || pix_fmt.starts_with("rgba")
        || pix_fmt.starts_with("bgra")
        || pix_fmt.starts_with("argb")
        || pix_fmt.starts_with("abgr")
        || pix_fmt.starts_with("gbrap")
        || pix_fmt.starts_with("ya")
}

fn pix_fmt_bit_depth(pix_fmt: &str) -> u8 {
    if pix_fmt.contains("16") {
        16
    } else if pix_fmt.contains("12") {
        12
    } else if pix_fmt.contains("10") {
        10
    } else {
        8
    }
}

fn probe_movie(path: &Path) -> Result<MediaInfo, MediaError> {
    let output = Command::new(ffprobe_bin())
        .args([
            "-v",
            "error",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
        ])
        .arg(path)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| MediaError::io(path, e))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(MediaError::decode(
            path,
            format!("ffprobe failed: {}", stderr.trim()),
        ));
    }
    let root: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| MediaError::decode(path, format!("invalid ffprobe json: {e}")))?;
    let streams = root
        .get("streams")
        .and_then(|s| s.as_array())
        .ok_or_else(|| MediaError::decode(path, "ffprobe returned no streams"))?;
    let format_duration: Option<f64> = root
        .get("format")
        .and_then(|f| f.get("duration"))
        .and_then(|d| d.as_str())
        .and_then(|s| s.parse().ok());

    let mut video_info = None;
    let mut audio_infos = Vec::new();
    let mut timecode = None;

    for stream in streams {
        let kind = stream
            .get("codec_type")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        match kind {
            "video" if video_info.is_none() => {
                // Skip attached album-art pictures.
                let is_attached_pic = stream
                    .get("disposition")
                    .and_then(|d| d.get("attached_pic"))
                    .and_then(|v| v.as_i64())
                    == Some(1);
                if is_attached_pic {
                    continue;
                }
                let width = stream
                    .get("width")
                    .and_then(|v| v.as_u64())
                    .and_then(|v| u32::try_from(v).ok())
                    .ok_or_else(|| MediaError::decode(path, "missing video width"))?;
                let height = stream
                    .get("height")
                    .and_then(|v| v.as_u64())
                    .and_then(|v| u32::try_from(v).ok())
                    .ok_or_else(|| MediaError::decode(path, "missing video height"))?;
                let fps = stream
                    .get("avg_frame_rate")
                    .and_then(|v| v.as_str())
                    .and_then(parse_ratio)
                    .or_else(|| {
                        stream
                            .get("r_frame_rate")
                            .and_then(|v| v.as_str())
                            .and_then(parse_ratio)
                    })
                    .map(|(n, d)| FrameRate::new(n, d))
                    .unwrap_or(FrameRate::FPS_30);

                let stream_dur: Option<f64> = stream
                    .get("duration")
                    .and_then(|v| v.as_str())
                    .and_then(|s| s.parse().ok())
                    .or(format_duration);
                let frame_count = stream
                    .get("nb_frames")
                    .and_then(|v| v.as_str())
                    .and_then(|s| s.parse::<u64>().ok())
                    .filter(|&n| n > 0)
                    .or_else(|| stream_dur.map(|d| (d * fps.as_f64()).round().max(1.0) as u64))
                    .or(Some(1));

                let pixel_aspect = stream
                    .get("sample_aspect_ratio")
                    .and_then(|v| v.as_str())
                    .and_then(parse_ratio)
                    .map(|(n, d)| PixelAspect::new(n, d))
                    .unwrap_or(PixelAspect::SQUARE);

                let pix_fmt = stream
                    .get("pix_fmt")
                    .and_then(|v| v.as_str())
                    .unwrap_or("yuv420p");
                let alpha = if pix_fmt_has_alpha(pix_fmt) {
                    AlphaMode::Straight
                } else {
                    AlphaMode::Opaque
                };
                let primaries =
                    map_primaries(stream.get("color_primaries").and_then(|v| v.as_str()));
                let transfer = map_transfer(stream.get("color_transfer").and_then(|v| v.as_str()));
                let matrix = map_matrix(stream.get("color_space").and_then(|v| v.as_str()));
                let range = match stream.get("color_range").and_then(|v| v.as_str()) {
                    Some("pc" | "jpeg") => ColorRange::Full,
                    _ => ColorRange::Limited,
                };
                let coded = primaries != ColorPrimaries::Unspecified
                    || transfer != TransferFunction::Unspecified
                    || matrix != MatrixCoefficients::Unspecified;
                let color = ColorInfo {
                    primaries,
                    transfer,
                    matrix,
                    range,
                    coded,
                    icc_profile: None,
                };

                if let Some(tc_str) = stream
                    .get("tags")
                    .and_then(|t| t.get("timecode"))
                    .and_then(|v| v.as_str())
                {
                    timecode = parse_timecode(tc_str);
                }

                let codec = stream
                    .get("codec_name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown")
                    .to_owned();

                video_info = Some(VideoInfo {
                    width,
                    height,
                    pixel_aspect,
                    frame_rate: Some(fps),
                    frame_count,
                    bit_depth: pix_fmt_bit_depth(pix_fmt),
                    sample_type: SampleType::UInt,
                    color,
                    alpha,
                    alpha_unlabeled: false,
                    matte: [0; 3],
                    codec,
                });
            }
            "audio" => {
                let sample_rate = stream
                    .get("sample_rate")
                    .and_then(|v| v.as_str())
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(48_000);
                let channels = stream
                    .get("channels")
                    .and_then(|v| v.as_u64())
                    .and_then(|v| u16::try_from(v).ok())
                    .unwrap_or(2);
                let stream_dur: Option<f64> = stream
                    .get("duration")
                    .and_then(|v| v.as_str())
                    .and_then(|s| s.parse().ok())
                    .or(format_duration);
                let frame_count =
                    stream_dur.map(|d| (d * f64::from(sample_rate)).round().max(0.0) as u64);
                let codec = stream
                    .get("codec_name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("aac")
                    .to_owned();
                audio_infos.push(AudioInfo {
                    sample_rate,
                    channels,
                    frame_count,
                    codec,
                });
            }
            _ => {}
        }
    }

    if video_info.is_none() {
        return Err(MediaError::decode(path, "no video stream found in movie"));
    }

    if timecode.is_none()
        && let Some(tc_str) = root
            .get("format")
            .and_then(|f| f.get("tags"))
            .and_then(|t| t.get("timecode"))
            .and_then(|v| v.as_str())
    {
        timecode = parse_timecode(tc_str);
    }

    Ok(MediaInfo {
        path: path.to_owned(),
        kind: MediaKind::Movie,
        format: "linux-ffmpeg".into(),
        video: video_info,
        audio: audio_infos,
        timecode,
        sequence: None,
    })
}

// ---- encoder ---------------------------------------------------------------

/// Linux movie encoder format backed by system `ffmpeg`.
pub struct FfmpegWriterFormat;

impl EncoderFormat for FfmpegWriterFormat {
    fn id(&self) -> &str {
        "linux-ffmpeg"
    }

    fn supports(&self, settings: &EncodeSettings) -> bool {
        ffmpeg_available()
            && matches!(
                settings.codec,
                VideoCodec::H264 | VideoCodec::Hevc | VideoCodec::ProRes(_)
            )
    }

    fn create(&self, settings: &EncodeSettings) -> Result<Box<dyn Encoder>, MediaError> {
        FfmpegEncoder::new(settings).map(|e| Box::new(e) as Box<dyn Encoder>)
    }
}

struct AudioTemp {
    path: PathBuf,
    writer: BufWriter<File>,
}

struct FfmpegEncoder {
    settings: EncodeSettings,
    input_fmt: PixelFormat,
    input_alpha: AlphaMode,
    video_output_path: PathBuf,
    audio_temp: Option<AudioTemp>,
    child: Option<Child>,
    stdin: Option<BufWriter<ChildStdin>>,
    frames_written: u64,
    stats: EncodeStats,
}

fn color_primaries_flag(p: ColorPrimaries) -> Option<&'static str> {
    match p {
        ColorPrimaries::Bt709 => Some("bt709"),
        ColorPrimaries::Bt470M => Some("bt470m"),
        ColorPrimaries::Bt601Pal => Some("bt470bg"),
        ColorPrimaries::Bt601Ntsc => Some("smpte170m"),
        ColorPrimaries::Film => Some("film"),
        ColorPrimaries::Bt2020 => Some("bt2020"),
        ColorPrimaries::DciP3 => Some("smpte431"),
        ColorPrimaries::DisplayP3 => Some("smpte432"),
        _ => None,
    }
}

fn color_transfer_flag(t: TransferFunction) -> Option<&'static str> {
    match t {
        TransferFunction::Bt709 => Some("bt709"),
        TransferFunction::Srgb => Some("iec61966-2-1"),
        TransferFunction::Linear => Some("linear"),
        TransferFunction::Pq => Some("smpte2084"),
        TransferFunction::Hlg => Some("arib-std-b67"),
        _ => None,
    }
}

fn color_matrix_flag(m: MatrixCoefficients) -> Option<&'static str> {
    match m {
        MatrixCoefficients::Identity => Some("gbr"),
        MatrixCoefficients::Bt709 => Some("bt709"),
        MatrixCoefficients::Bt601 => Some("smpte170m"),
        MatrixCoefficients::Bt2020Ncl => Some("bt2020nc"),
        MatrixCoefficients::Bt2020Cl => Some("bt2020c"),
        MatrixCoefficients::Unspecified => None,
    }
}

fn temp_sibling(path: &Path, tag: &str, ext: &str) -> PathBuf {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("bae_export");
    let pid = std::process::id();
    path.with_file_name(format!(".{stem}.{tag}.{pid}.{ext}"))
}

impl FfmpegEncoder {
    fn new(settings: &EncodeSettings) -> Result<Self, MediaError> {
        if let Some(parent) = settings.path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| MediaError::write(parent, e))?;
        }

        let use_16bit = matches!(settings.codec, VideoCodec::ProRes(_))
            || (settings.codec == VideoCodec::Hevc && settings.bit_depth > 8);
        let input_fmt = if use_16bit {
            PixelFormat::Rgba16
        } else {
            PixelFormat::Rgba8
        };
        let input_alpha = if settings.has_alpha() {
            settings.alpha
        } else {
            AlphaMode::Opaque
        };
        let raw_pix_fmt = if use_16bit { "rgba64le" } else { "rgba" };

        let ext = settings
            .path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("mp4");
        let (video_output_path, audio_temp) = if settings.audio.is_some() {
            let v_path = temp_sibling(&settings.path, "video", ext);
            let a_path = temp_sibling(&settings.path, "audio", "f32");
            let file = File::create(&a_path).map_err(|e| MediaError::write(&a_path, e))?;
            (
                v_path,
                Some(AudioTemp {
                    path: a_path,
                    writer: BufWriter::with_capacity(256 * 1024, file),
                }),
            )
        } else {
            (settings.path.clone(), None)
        };

        let mut cmd = Command::new(ffmpeg_bin());
        cmd.args([
            "-v",
            "error",
            "-y",
            "-f",
            "rawvideo",
            "-pix_fmt",
            raw_pix_fmt,
        ])
        .args(["-s", &format!("{}x{}", settings.width, settings.height)])
        .args([
            "-r",
            &format!("{}/{}", settings.frame_rate.num, settings.frame_rate.den),
        ])
        .args(["-i", "pipe:0", "-an"]);

        match settings.codec {
            VideoCodec::H264 => {
                cmd.args(["-c:v", "libx264", "-pix_fmt", "yuv420p"]);
                if let Some(br) = settings.bit_rate {
                    cmd.args(["-b:v", &br.to_string()]);
                } else {
                    let crf = settings
                        .quality
                        .map(|q| (28.0 - q.clamp(0.0, 1.0) * 14.0).round() as u32)
                        .unwrap_or(18);
                    cmd.args(["-crf", &crf.to_string()]);
                }
                cmd.args(["-preset", "medium"]);
            }
            VideoCodec::Hevc => {
                let out_pix = if settings.bit_depth > 8 {
                    "yuv420p10le"
                } else {
                    "yuv420p"
                };
                cmd.args(["-c:v", "libx265", "-pix_fmt", out_pix, "-tag:v", "hvc1"]);
                if let Some(br) = settings.bit_rate {
                    cmd.args(["-b:v", &br.to_string()]);
                } else {
                    let crf = settings
                        .quality
                        .map(|q| (30.0 - q.clamp(0.0, 1.0) * 14.0).round() as u32)
                        .unwrap_or(20);
                    cmd.args(["-crf", &crf.to_string()]);
                }
            }
            VideoCodec::ProRes(profile) => {
                let (prof_num, out_pix) = match profile {
                    ProResProfile::Proxy => ("0", "yuv422p10le"),
                    ProResProfile::Lt => ("1", "yuv422p10le"),
                    ProResProfile::Standard => ("2", "yuv422p10le"),
                    ProResProfile::Hq => ("3", "yuv422p10le"),
                    ProResProfile::P4444 => (
                        "4",
                        if settings.has_alpha() {
                            "yuva444p10le"
                        } else {
                            "yuv444p10le"
                        },
                    ),
                    ProResProfile::P4444Xq => (
                        "5",
                        if settings.has_alpha() {
                            "yuva444p10le"
                        } else {
                            "yuv444p10le"
                        },
                    ),
                };
                cmd.args([
                    "-c:v",
                    "prores_ks",
                    "-profile:v",
                    prof_num,
                    "-pix_fmt",
                    out_pix,
                ]);
            }
            other => {
                return Err(MediaError::Unsupported(format!(
                    "linux-ffmpeg encoder does not handle {other:?}"
                )));
            }
        }

        if let Some(gop) = settings.effective_keyframe_interval() {
            cmd.args(["-g", &gop.to_string()]);
        }
        if !settings.pixel_aspect.is_square() {
            cmd.args([
                "-sar",
                &format!(
                    "{}:{}",
                    settings.pixel_aspect.num, settings.pixel_aspect.den
                ),
            ]);
        }
        if let Some(tc) = settings.start_timecode {
            cmd.args(["-timecode", &tc.to_string()]);
        }
        if let Some(p) = color_primaries_flag(settings.color.primaries) {
            cmd.args(["-color_primaries", p]);
        }
        if let Some(t) = color_transfer_flag(settings.color.transfer) {
            cmd.args(["-color_trc", t]);
        }
        if let Some(m) = color_matrix_flag(settings.color.matrix) {
            cmd.args(["-colorspace", m]);
        }
        if settings.color.coded {
            cmd.args([
                "-color_range",
                match settings.color.range {
                    ColorRange::Full => "pc",
                    ColorRange::Limited => "tv",
                },
            ]);
        }
        if ext.eq_ignore_ascii_case("mp4") && settings.audio.is_none() {
            cmd.args(["-movflags", "+faststart"]);
        }

        cmd.arg(&video_output_path)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());

        let mut child = cmd
            .spawn()
            .map_err(|e| MediaError::write(&settings.path, e))?;
        let stdin = child.stdin.take().ok_or_else(|| MediaError::Platform {
            framework: "ffmpeg",
            message: "failed to open ffmpeg stdin pipe".into(),
        })?;

        Ok(Self {
            settings: settings.clone(),
            input_fmt,
            input_alpha,
            video_output_path,
            audio_temp,
            child: Some(child),
            stdin: Some(BufWriter::with_capacity(4 * 1024 * 1024, stdin)),
            frames_written: 0,
            stats: EncodeStats {
                threads: 1,
                ..Default::default()
            },
        })
    }

    fn cleanup_temps(&mut self) {
        if let Some(audio) = self.audio_temp.take() {
            drop(audio.writer);
            let _ = std::fs::remove_file(&audio.path);
            let _ = std::fs::remove_file(&self.video_output_path);
        }
    }
}

impl Encoder for FfmpegEncoder {
    fn settings(&self) -> &EncodeSettings {
        &self.settings
    }

    fn input_format(&self) -> Option<(PixelFormat, AlphaMode)> {
        Some((self.input_fmt, self.input_alpha))
    }

    fn push_frame(&mut self, frame: &CpuFrame) -> Result<(), MediaError> {
        if frame.width != self.settings.width || frame.height != self.settings.height {
            return Err(MediaError::Unsupported(format!(
                "frame size {}×{} does not match encoder {}×{}",
                frame.width, frame.height, self.settings.width, self.settings.height
            )));
        }
        let t0 = Instant::now();
        let converted = convert_frame_cow(frame, self.input_fmt, self.input_alpha);
        let stdin = self.stdin.as_mut().ok_or_else(|| MediaError::Platform {
            framework: "ffmpeg",
            message: "encoder already closed".into(),
        })?;
        stdin
            .write_all(&converted.data)
            .map_err(|e| MediaError::write(&self.settings.path, e))?;
        self.frames_written += 1;
        self.stats.encode += t0.elapsed();
        Ok(())
    }

    fn push_mapped_rows(
        &mut self,
        format: PixelFormat,
        alpha: AlphaMode,
        size: [u32; 2],
        stride: usize,
        bytes: &[u8],
    ) -> Result<bool, MediaError> {
        if format != self.input_fmt
            || size != [self.settings.width, self.settings.height]
            || (self.input_alpha != AlphaMode::Opaque && alpha != self.input_alpha)
        {
            return Ok(false);
        }
        let row_bytes = (size[0] * format.bytes_per_pixel()) as usize;
        if stride < row_bytes || bytes.len() < stride * (size[1] as usize - 1) + row_bytes {
            return Ok(false);
        }
        let t0 = Instant::now();
        let stdin = self.stdin.as_mut().ok_or_else(|| MediaError::Platform {
            framework: "ffmpeg",
            message: "encoder already closed".into(),
        })?;
        if stride == row_bytes {
            stdin
                .write_all(&bytes[..row_bytes * size[1] as usize])
                .map_err(|e| MediaError::write(&self.settings.path, e))?;
        } else {
            for y in 0..size[1] as usize {
                let start = y * stride;
                stdin
                    .write_all(&bytes[start..start + row_bytes])
                    .map_err(|e| MediaError::write(&self.settings.path, e))?;
            }
        }
        self.frames_written += 1;
        self.stats.encode += t0.elapsed();
        Ok(true)
    }

    fn push_audio(&mut self, audio: &AudioBuffer) -> Result<(), MediaError> {
        let Some(cfg) = &self.settings.audio else {
            return Err(MediaError::Unsupported(
                "audio pushed to an encoder without an audio track".into(),
            ));
        };
        cfg.validate_input(audio)?;
        let Some(temp) = self.audio_temp.as_mut() else {
            return Ok(());
        };
        for &sample in &audio.samples {
            temp.writer
                .write_all(&sample.to_le_bytes())
                .map_err(|e| MediaError::write(&temp.path, e))?;
        }
        Ok(())
    }

    fn end_audio(&mut self) -> Result<(), MediaError> {
        if let Some(temp) = self.audio_temp.as_mut() {
            temp.writer
                .flush()
                .map_err(|e| MediaError::write(&temp.path, e))?;
        }
        Ok(())
    }

    fn frames_written(&self) -> u64 {
        self.frames_written
    }

    fn finish(mut self: Box<Self>) -> Result<EncodeOutput, MediaError> {
        let t0 = Instant::now();
        if let Some(mut stdin) = self.stdin.take() {
            let _ = stdin.flush();
            drop(stdin);
        }
        if let Some(child) = self.child.take() {
            let output = child
                .wait_with_output()
                .map_err(|e| MediaError::write(&self.settings.path, e))?;
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                self.cleanup_temps();
                return Err(MediaError::Platform {
                    framework: "ffmpeg",
                    message: stderr.trim().to_owned(),
                });
            }
        }

        if let (Some(audio_cfg), Some(mut audio_temp)) =
            (self.settings.audio.clone(), self.audio_temp.take())
        {
            audio_temp
                .writer
                .flush()
                .map_err(|e| MediaError::write(&audio_temp.path, e))?;
            drop(audio_temp.writer);

            let mut mux = Command::new(ffmpeg_bin());
            mux.args(["-v", "error", "-y"])
                .arg("-i")
                .arg(&self.video_output_path)
                .args([
                    "-f",
                    "f32le",
                    "-ar",
                    &audio_cfg.sample_rate.to_string(),
                    "-ac",
                    &audio_cfg.channels.to_string(),
                    "-i",
                ])
                .arg(&audio_temp.path)
                .args(["-c:v", "copy", "-c:a", &audio_cfg.codec]);
            if audio_cfg.codec == "aac" {
                mux.args(["-b:a", "192k"]);
            }
            mux.args(["-shortest"]);
            if self
                .settings
                .path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("mp4"))
            {
                mux.args(["-movflags", "+faststart"]);
            }
            let out = mux
                .arg(&self.settings.path)
                .stdin(Stdio::null())
                .output()
                .map_err(|e| MediaError::write(&self.settings.path, e))?;

            let _ = std::fs::remove_file(&audio_temp.path);
            let _ = std::fs::remove_file(&self.video_output_path);

            if !out.status.success() {
                let stderr = String::from_utf8_lossy(&out.stderr);
                return Err(MediaError::Platform {
                    framework: "ffmpeg",
                    message: format!("audio mux failed: {}", stderr.trim()),
                });
            }
        }

        self.stats.write += t0.elapsed();
        self.stats.bytes = std::fs::metadata(&self.settings.path).map_or(0, |m| m.len());
        Ok(EncodeOutput {
            files: vec![self.settings.path.clone()],
            frames: self.frames_written,
            stats: self.stats,
        })
    }

    fn abort(mut self: Box<Self>) {
        drop(self.stdin.take());
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.cleanup_temps();
        let _ = std::fs::remove_file(&self.settings.path);
    }
}

// ---- trimmer ---------------------------------------------------------------

/// Linux movie trimmer backed by system `ffmpeg`.
pub struct FfmpegTrimmer;

impl Trimmer for FfmpegTrimmer {
    fn id(&self) -> &str {
        "linux-ffmpeg"
    }

    fn supports(&self, info: &MediaInfo) -> bool {
        ffmpeg_available() && ffprobe_available() && info.kind == MediaKind::Movie
    }

    fn trim(&self, request: &TrimRequest) -> Result<TrimResult, MediaError> {
        let mut source = FfmpegFormat.open(&request.source)?;
        let info = source.info().clone();
        let sync = if request.mode == TrimMode::Reencode {
            None
        } else {
            source.sync_frames()
        };
        let plan = plan_trim(&info, sync.as_deref(), request)?;
        let video = info
            .video
            .as_ref()
            .ok_or_else(|| MediaError::Unsupported("trimming a source without video".into()))?;
        let rate = video.frame_rate.ok_or_else(|| {
            MediaError::Unsupported("trimming a source without frame rate".into())
        })?;
        let start_sec = plan.first_frame as f64 / rate.as_f64();
        let dur_sec = plan.frame_count() as f64 / rate.as_f64();

        if let Some(parent) = request.output.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| MediaError::write(parent, e))?;
        }

        let mut cmd = Command::new(ffmpeg_bin());
        cmd.args(["-v", "error", "-y"])
            .args(["-ss", &format!("{start_sec:.6}")])
            .arg("-i")
            .arg(&request.source)
            .args(["-t", &format!("{dur_sec:.6}")]);
        if plan.passthrough {
            cmd.args(["-c", "copy"]);
        } else {
            cmd.args([
                "-c:v", "libx264", "-crf", "16", "-pix_fmt", "yuv420p", "-c:a", "aac",
            ]);
        }
        let out = cmd
            .arg(&request.output)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| MediaError::write(&request.output, e))?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            return Err(MediaError::Platform {
                framework: "ffmpeg",
                message: format!("trim failed: {}", stderr.trim()),
            });
        }
        Ok(TrimResult {
            files: vec![request.output.clone()],
            source_range: plan.source_range(rate),
            first_frame: plan.first_frame,
            frame_count: plan.frame_count(),
            passthrough: plan.passthrough,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::AudioEncodeSettings;
    use crate::meta::ColorInfo;

    #[test]
    fn roundtrip_h264_mp4_with_audio_and_trim() {
        if !ffmpeg_available() || !ffprobe_available() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let mp4 = dir.path().join("test.mp4");
        let rate = FrameRate::FPS_24;
        let mut settings = EncodeSettings::new(mp4.clone(), VideoCodec::H264, 160, 96, rate);
        settings.audio = Some(AudioEncodeSettings::aac_stereo());

        let mut enc = FfmpegWriterFormat.create(&settings).unwrap();
        for i in 0..12u8 {
            let mut data = vec![0u8; 160 * 96 * 4];
            for px in data.chunks_exact_mut(4) {
                px[0] = i * 20;
                px[1] = 128;
                px[2] = 255 - i * 20;
                px[3] = 255;
            }
            let frame = CpuFrame {
                width: 160,
                height: 96,
                format: PixelFormat::Rgba8,
                data,
                alpha: AlphaMode::Opaque,
                color: ColorInfo::srgb(),
                pixel_aspect: PixelAspect::SQUARE,
            };
            enc.push_frame(&frame).unwrap();
        }
        // 0.5 s of 440 Hz stereo sine wave at 48 kHz.
        let sample_count = 24_000usize;
        let mut samples = Vec::with_capacity(sample_count * 2);
        for n in 0..sample_count {
            let v = (2.0 * std::f32::consts::PI * 440.0 * n as f32 / 48_000.0).sin() * 0.25;
            samples.push(v);
            samples.push(v);
        }
        enc.push_audio(&AudioBuffer {
            sample_rate: 48_000,
            channels: 2,
            samples,
        })
        .unwrap();
        enc.end_audio().unwrap();
        let out = enc.finish().unwrap();
        assert_eq!(out.frames, 12);
        assert!(out.stats.bytes > 0);
        assert!(mp4.is_file());

        // Probe and decode back.
        let mut src = FfmpegFormat.open(&mp4).unwrap();
        let info = src.info().clone();
        assert_eq!(info.kind, MediaKind::Movie);
        let v = info.video.as_ref().unwrap();
        assert_eq!((v.width, v.height), (160, 96));
        assert_eq!(v.frame_count, Some(12));
        assert!(!info.audio.is_empty());

        let f0 = src.decode_cpu(&FrameRequest::new(0)).unwrap();
        let f6 = src.decode_cpu(&FrameRequest::new(6)).unwrap();
        assert_eq!((f0.width, f0.height), (160, 96));
        assert_eq!((f6.width, f6.height), (160, 96));
        // Frame 0 is blue-heavy; frame 6 is balanced/redder.
        let p0 = f0.pixel(80, 48);
        let p6 = f6.pixel(80, 48);
        assert!(p0[2] > p0[0] + 50, "expected blue frame 0, got {p0:?}");
        assert!(
            p6[0] > p0[0] + 40,
            "expected redder frame 6, got {p6:?} vs {p0:?}"
        );

        // Trim frames 2..8.
        let trimmed = dir.path().join("trimmed.mp4");
        let trim_res = FfmpegTrimmer
            .trim(&TrimRequest {
                source: mp4,
                output: trimmed.clone(),
                range: crate::TimeRange::new(rate.frame_to_time(2), rate.frame_to_time(8)),
                handles: crate::Time::ZERO,
                mode: TrimMode::Reencode,
                reencode_codec: None,
            })
            .unwrap();
        assert!(trimmed.is_file());
        assert_eq!(trim_res.frame_count, 6);
    }
}
