//! Movies written and cut on Linux, by the `ffmpeg` program of the
//! distribution (`BAE_FFMPEG` names another). It runs as a process of its own,
//! so any version of it works, and nothing of it is in BAE. Movies are read by
//! the decoder component, as on the other systems ([`crate::component`]).

use std::ffi::OsString;
use std::io::{self, BufWriter, PipeWriter, Read as _, Write as _};
use std::os::fd::AsRawFd as _;
use std::os::unix::process::CommandExt as _;
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{OnceLock, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use crate::audio::AudioBuffer;
use crate::export::{
    EncodeOutput, EncodeSettings, EncodeStats, Encoder, EncoderFormat, ProResProfile, VideoCodec,
    check_frame_size, convert_frame_cow,
};
use crate::frame::{CpuFrame, FrameRequest, PixelFormat};
use crate::meta::{AlphaMode, ColorPrimaries, MatrixCoefficients, MediaInfo, MediaKind};
use crate::source::{MediaError, MediaFormats, MediaSource, OpenOptions};
use crate::time::FrameRate;
use crate::trim::{PartSound, TrimMode, TrimPlan, TrimRequest, TrimResult, Trimmer, plan_trim};

const MISSING: &str = "Exporting H.264, HEVC and ProRes needs FFmpeg, which is not installed. Install it and render again. Ubuntu, Debian: sudo apt install ffmpeg. Fedora: sudo dnf install ffmpeg. Arch: sudo pacman -S ffmpeg.";
const LIMITED: &str = "The installed FFmpeg cannot write this format. Install a complete FFmpeg (on Fedora the one of RPM Fusion) and render again, or choose another format.";
const NO_ALPHA: &str =
    "HEVC movies written on Linux have no alpha channel. Choose ProRes 4444, or no alpha channel.";

fn ffmpeg() -> Command {
    let named = std::env::var_os("BAE_FFMPEG").filter(|v| !v.is_empty());
    let mut command = Command::new(named.unwrap_or_else(|| OsString::from("ffmpeg")));
    // Its messages are looked at.
    command
        .env("LC_ALL", "C")
        .args(["-hide_banner", "-v", "error", "-y"]);
    command
}

/// `ffmpeg` could not be started.
fn missing(error: io::Error) -> MediaError {
    tracing::warn!("ffmpeg: {error}");
    MediaError::NoEncoder(MISSING)
}

/// What is missing to write `codec`. Looked for again every few seconds where
/// there is no program: it may be installed meanwhile.
pub(crate) fn missing(codec: VideoCodec) -> Option<&'static str> {
    static LOOKED: Mutex<Option<Instant>> = Mutex::new(None);
    if Encoders::found().is_none() {
        let mut looked = LOOKED.lock();
        if looked.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) {
            return Some(MISSING);
        }
        *looked = Some(Instant::now());
    }
    match Encoders::get() {
        Ok(encoders) => encoders.of(codec).is_none().then_some(LIMITED),
        Err(_) => Some(MISSING),
    }
}

/// The encoders of that program BAE uses, by their names in it.
#[derive(Debug)]
struct Encoders {
    h264: Option<&'static str>,
    hevc: Option<&'static str>,
    prores: Option<&'static str>,
}

static FOUND: OnceLock<Encoders> = OnceLock::new();

impl Encoders {
    /// Asked until there is a program that answers: it may be installed while
    /// BAE runs.
    fn get() -> Result<&'static Self, MediaError> {
        if let Some(found) = Self::found() {
            return Ok(found);
        }
        let list = ffmpeg()
            .arg("-encoders")
            .stdin(Stdio::null())
            .output()
            .map_err(missing)?;
        let list = String::from_utf8_lossy(&list.stdout).into_owned();
        Ok(FOUND.get_or_init(|| Self::in_list(&list)))
    }

    fn found() -> Option<&'static Self> {
        FOUND.get()
    }

    /// `list`: lines like ` V....D libx264   libx264 H.264 / AVC (codec h264)`.
    fn in_list(list: &str) -> Self {
        let first = |names: &[&'static str]| {
            let has = |name: &&&str| {
                list.lines()
                    .any(|l| l.split_whitespace().nth(1) == Some(**name))
            };
            names.iter().find(has).copied()
        };
        Self {
            h264: first(&["libx264", "libopenh264"]),
            hevc: first(&["libx265"]),
            prores: first(&["prores_ks"]),
        }
    }

    fn of(&self, codec: VideoCodec) -> Option<&'static str> {
        match codec {
            VideoCodec::H264 => self.h264,
            VideoCodec::Hevc => self.hevc,
            VideoCodec::ProRes(_) => self.prores,
            _ => None,
        }
    }
}

/// A running `ffmpeg`. Dropped, it is ended.
struct Running {
    child: Child,
    /// What it says is read as it comes: it would stop at a full pipe.
    said: Option<JoinHandle<String>>,
}

impl Running {
    fn start(command: &mut Command) -> Result<Self, MediaError> {
        let mut child = command
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(missing)?;
        let mut errors = child.stderr.take().expect("piped");
        let said = std::thread::spawn(move || {
            let mut said = Vec::new();
            let _ = errors.read_to_end(&mut said);
            String::from_utf8_lossy(&said).into_owned()
        });
        Ok(Self {
            child,
            said: Some(said),
        })
    }

    /// Waits until it ends; what went wrong with the file `path` it writes.
    fn end(&mut self, path: &Path) -> Result<(), MediaError> {
        let status = self.child.wait().map_err(|e| MediaError::write(path, e))?;
        let said = self.said.take().and_then(|s| s.join().ok());
        let said = said.unwrap_or_default();
        if status.success() {
            return Ok(());
        }
        let kinds = [
            ("No space left on device", io::ErrorKind::StorageFull),
            ("Permission denied", io::ErrorKind::PermissionDenied),
            ("Read-only file system", io::ErrorKind::ReadOnlyFilesystem),
        ];
        if let Some((_, kind)) = kinds.iter().find(|(text, _)| said.contains(text)) {
            return Err(MediaError::write(path, (*kind).into()));
        }
        Err(MediaError::Platform {
            framework: "ffmpeg",
            message: match said.trim() {
                "" => status.to_string(),
                said => said.to_owned(),
            },
        })
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // (Both do nothing where it has ended.)
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// ---- encoder ---------------------------------------------------------------

/// H.264, HEVC and ProRes movies.
pub struct FfmpegWriterFormat;

impl EncoderFormat for FfmpegWriterFormat {
    fn id(&self) -> &str {
        "ffmpeg-program"
    }

    /// Also without the program: [`Self::create`] says what is missing, before
    /// the first frame.
    fn supports(&self, settings: &EncodeSettings) -> bool {
        matches!(
            settings.codec,
            VideoCodec::H264 | VideoCodec::Hevc | VideoCodec::ProRes(_)
        )
    }

    fn create(&self, settings: &EncodeSettings) -> Result<Box<dyn Encoder>, MediaError> {
        FfmpegEncoder::new(settings).map(|e| Box::new(e) as Box<dyn Encoder>)
    }
}

struct FfmpegEncoder {
    settings: EncodeSettings,
    input: (PixelFormat, AlphaMode),
    running: Running,
    pictures: Option<BufWriter<ChildStdin>>,
    /// The sound goes to `ffmpeg` on a thread: it takes picture and sound in
    /// the order it needs them.
    sound: Option<mpsc::Sender<Vec<u8>>>,
    frames: u64,
    stats: EncodeStats,
}

impl FfmpegEncoder {
    fn new(settings: &EncodeSettings) -> Result<Self, MediaError> {
        let encoder = Encoders::get()?
            .of(settings.codec)
            .ok_or(MediaError::NoEncoder(LIMITED))?;
        if settings.codec == VideoCodec::Hevc && settings.has_alpha() {
            return Err(MediaError::NoEncoder(NO_ALPHA));
        }
        if let Some(folder) = settings.path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(folder).map_err(|e| MediaError::write(folder, e))?;
        }
        let deep = matches!(settings.codec, VideoCodec::ProRes(_)) || settings.bit_depth > 8;
        let input = match deep {
            true => PixelFormat::Rgba16,
            false => PixelFormat::Rgba8,
        };
        let alpha = match settings.has_alpha() {
            true => settings.alpha,
            false => AlphaMode::Opaque,
        };
        let mut command = ffmpeg();
        arguments(&mut command, settings, input, encoder);
        command.stdin(Stdio::piped());
        let sound = match &settings.audio {
            Some(_) => Some(sound_pipe(&mut command)?),
            None => None,
        };
        let mut running = Running::start(&mut command)?;
        // (With it goes the end of the sound's pipe that is `ffmpeg`'s.)
        drop(command);
        let pictures = running.child.stdin.take().expect("piped");
        // A frame does not fit in the 64 KiB a pipe has.
        // SAFETY: the pipe's own descriptor; it stays as it is where that fails.
        unsafe { libc::fcntl(pictures.as_raw_fd(), libc::F_SETPIPE_SZ, 1 << 20) };
        Ok(Self {
            settings: EncodeSettings {
                constant_bit_rate: holds_the_rate(settings, encoder),
                ..settings.clone()
            },
            input: (input, alpha),
            running,
            pictures: Some(BufWriter::with_capacity(1 << 20, pictures)),
            sound,
            frames: 0,
            stats: EncodeStats {
                threads: 1,
                ..Default::default()
            },
        })
    }

    /// Sends a frame's rows.
    fn send<'a>(&mut self, rows: impl Iterator<Item = &'a [u8]>) -> Result<(), MediaError> {
        let start = Instant::now();
        let path = &self.settings.path;
        let sent = match &mut self.pictures {
            Some(pictures) => rows
                .into_iter()
                .try_for_each(|row| pictures.write_all(row))
                .and_then(|()| pictures.flush()),
            None => Err(io::ErrorKind::BrokenPipe.into()),
        };
        if let Err(error) = sent {
            // It ended: why is in what it said.
            self.pictures = None;
            self.sound = None;
            self.running.end(path)?;
            return Err(MediaError::write(path, error));
        }
        self.frames += 1;
        self.stats.encode += start.elapsed();
        Ok(())
    }
}

/// Gives `command` a pipe as descriptor 3, for the sound; what is sent to the
/// returned end is written there.
fn sound_pipe(command: &mut Command) -> Result<mpsc::Sender<Vec<u8>>, MediaError> {
    let failed = |e: io::Error| MediaError::Platform {
        framework: "ffmpeg",
        message: format!("no pipe for the sound: {e}"),
    };
    let (theirs, mut ours): (_, PipeWriter) = io::pipe().map_err(failed)?;
    // SAFETY: both calls may be made between fork and exec, on a descriptor the
    // closure owns.
    unsafe {
        command.pre_exec(move || {
            let from = theirs.as_raw_fd();
            // (The copy stays open in the program, the original does not.)
            let done = match from {
                3 => libc::fcntl(3, libc::F_SETFD, 0),
                _ => libc::dup2(from, 3),
            };
            match done {
                -1 => Err(io::Error::last_os_error()),
                _ => Ok(()),
            }
        });
    }
    let (sender, sounds) = mpsc::channel::<Vec<u8>>();
    std::thread::Builder::new()
        .name("bae-movie-sound".into())
        .spawn(move || {
            // (Where `ffmpeg` ended the frames say so.)
            for sound in sounds {
                if ours.write_all(&sound).is_err() {
                    break;
                }
            }
        })
        .map_err(failed)?;
    Ok(sender)
}

/// What `ffmpeg` is told for the movie `settings`: frames of the layout `input`
/// on its standard input, sound on descriptor 3.
fn arguments(command: &mut Command, settings: &EncodeSettings, input: PixelFormat, encoder: &str) {
    let FrameRate { num, den } = settings.frame_rate;
    let layout = match input {
        PixelFormat::Rgba16 => "rgba64le",
        _ => "rgba",
    };
    command
        .args(["-f", "rawvideo", "-pix_fmt", layout])
        .args(["-s", &format!("{}x{}", settings.width, settings.height)])
        .args(["-r", &format!("{num}/{den}"), "-i", "pipe:0"]);
    if let Some(sound) = &settings.audio {
        command
            .args(["-f", "f32le", "-ar", &sound.sample_rate.to_string()])
            .args(["-ac", &sound.channels.to_string(), "-i", "pipe:3"])
            .args(["-map", "0:v", "-map", "1:a", "-c:a", &sound.codec]);
        if sound.codec == "aac" {
            command.args(["-b:a", "192k"]);
        }
    }

    // The matrix has to be named: by itself it is BT.601 for every size, and
    // what `-colorspace` says is only written into the file.
    let matrix = settings.color.movie_matrix();
    let name = match matrix {
        MatrixCoefficients::Bt601 => "bt601",
        MatrixCoefficients::Bt2020Ncl | MatrixCoefficients::Bt2020Cl => "bt2020",
        _ => "bt709",
    };
    let mut filter = format!(
        "scale=in_range=pc:out_range=tv:out_color_matrix={name}\
         :flags=bicubic+full_chroma_inp+accurate_rnd"
    );
    if !settings.pixel_aspect.is_square() {
        let (num, den) = (settings.pixel_aspect.num, settings.pixel_aspect.den);
        filter += &format!(",setsar={num}/{den}");
    }
    // Code points (H.273); BT.709 where the output names none, as on the Mac.
    let or_709 = |code: u8| if code == 2 { 1 } else { code }.to_string();
    let primaries = match settings.color.primaries {
        ColorPrimaries::AcesAp0 | ColorPrimaries::AcesAp1 | ColorPrimaries::Custom(_) => 2,
        named => named.to_cicp(),
    };
    command
        .args(["-vf", &filter, "-c:v", encoder])
        .args(["-color_primaries", &or_709(primaries)])
        .args(["-color_trc", &or_709(settings.color.transfer.to_cicp())])
        .args(["-colorspace", &matrix.to_cicp().to_string()])
        .args(["-color_range", "tv"]);

    let deep = settings.bit_depth > 8;
    // CRF: 18 and 20 are what these encoders show no loss at.
    let quality = |best: f32, usual: u32| {
        let of = |q: f32| (best + (1.0 - q.clamp(0.0, 1.0)) * 14.0).round() as u32;
        settings.quality.map_or(usual, of).to_string()
    };
    let crf = match (settings.codec, encoder) {
        (VideoCodec::H264, "libx264") => {
            command.args(["-pix_fmt", "yuv420p", "-preset", "faster"]);
            Some(quality(14.0, 18))
        }
        (VideoCodec::H264, _) => {
            command.args(["-pix_fmt", "yuv420p"]);
            None
        }
        (VideoCodec::Hevc, _) => {
            let layout = if deep { "yuv420p10le" } else { "yuv420p" };
            command
                .args(["-pix_fmt", layout, "-preset", "fast", "-tag:v", "hvc1"])
                .args(["-x265-params", "log-level=error"]);
            Some(quality(16.0, 20))
        }
        (codec, _) => {
            let (profile, layout) = match codec {
                VideoCodec::ProRes(ProResProfile::Proxy) => ("0", "yuv422p10le"),
                VideoCodec::ProRes(ProResProfile::Lt) => ("1", "yuv422p10le"),
                VideoCodec::ProRes(ProResProfile::Standard) => ("2", "yuv422p10le"),
                VideoCodec::ProRes(ProResProfile::P4444) => ("4", "444"),
                VideoCodec::ProRes(ProResProfile::P4444Xq) => ("5", "444"),
                _ => ("3", "yuv422p10le"),
            };
            let layout = match (layout, settings.has_alpha()) {
                ("444", true) => "yuva444p10le",
                ("444", false) => "yuv444p10le",
                (layout, _) => layout,
            };
            command
                .args(["-pix_fmt", layout, "-profile:v", profile])
                .args(["-vendor", "apl0"]);
            None
        }
    };
    if matches!(settings.codec, VideoCodec::H264 | VideoCodec::Hevc) {
        // (What Windows' encoder gets where none is asked for.)
        let rate = settings.bit_rate.unwrap_or(16_000_000);
        match (settings.bit_rate, crf) {
            (None, Some(crf)) => {
                command.args(["-crf", &crf]);
            }
            _ => {
                command.args(["-b:v", &rate.to_string()]);
            }
        }
        if holds_the_rate(settings, encoder) {
            let rate = rate.to_string();
            command
                .args(["-minrate", &rate, "-maxrate", &rate, "-bufsize", &rate])
                .args(match encoder {
                    "libx265" => ["-x265-params", "log-level=error:strict-cbr=1"],
                    // (Filled up where a picture needs less.)
                    _ => ["-x264-params", "nal-hrd=cbr"],
                });
        }
    }
    if let Some(distance) = settings.effective_keyframe_interval() {
        command.args(["-g", &distance.to_string()]);
    }
    if let Some(timecode) = settings.start_timecode {
        command.args(["-timecode", &timecode.to_string()]);
    }
    let mp4 = settings
        .path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("mp4"));
    if mp4 {
        command.args(["-movflags", "+faststart"]);
    }
    command.arg(&settings.path);
}

/// Whether the movie gets the same bit rate all the time.
fn holds_the_rate(settings: &EncodeSettings, encoder: &str) -> bool {
    settings.constant_bit_rate
        && settings.bit_rate.is_some()
        && matches!(encoder, "libx264" | "libx265")
}

impl Encoder for FfmpegEncoder {
    fn settings(&self) -> &EncodeSettings {
        &self.settings
    }

    fn input_format(&self) -> Option<(PixelFormat, AlphaMode)> {
        Some(self.input)
    }

    fn push_frame(&mut self, frame: &CpuFrame) -> Result<(), MediaError> {
        check_frame_size(&self.settings, frame)?;
        let frame = convert_frame_cow(frame, self.input.0, self.input.1);
        self.send(std::iter::once(frame.data.as_slice()))
    }

    fn push_mapped_rows(
        &mut self,
        format: PixelFormat,
        alpha: AlphaMode,
        size: [u32; 2],
        stride: usize,
        bytes: &[u8],
    ) -> Result<bool, MediaError> {
        let row = size[0] as usize * format.bytes_per_pixel() as usize;
        let rows = size[1] as usize;
        if format != self.input.0
            || size != [self.settings.width, self.settings.height]
            || (self.input.1 != AlphaMode::Opaque && alpha != self.input.1)
            || stride < row
            || bytes.len() < stride * (rows - 1) + row
        {
            return Ok(false);
        }
        self.send(bytes.chunks(stride).take(rows).map(|r| &r[..row]))?;
        Ok(true)
    }

    fn push_audio(&mut self, audio: &AudioBuffer) -> Result<(), MediaError> {
        let Some(settings) = &self.settings.audio else {
            return Err(MediaError::Unsupported(
                "audio pushed to an encoder without an audio track".into(),
            ));
        };
        settings.validate_input(audio)?;
        if let Some(sound) = &self.sound {
            let bytes = audio.samples.iter().flat_map(|s| s.to_le_bytes()).collect();
            // (Where `ffmpeg` ended the next frame says why.)
            let _ = sound.send(bytes);
        }
        Ok(())
    }

    fn end_audio(&mut self) -> Result<(), MediaError> {
        self.sound = None;
        Ok(())
    }

    fn frames_written(&self) -> u64 {
        self.frames
    }

    fn finish(mut self: Box<Self>) -> Result<EncodeOutput, MediaError> {
        let start = Instant::now();
        self.sound = None;
        self.pictures = None;
        self.running.end(&self.settings.path)?;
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

// ---- trimmer ---------------------------------------------------------------

/// Cuts clips out of movies: whole keyframe groups copied, or the exact frames
/// encoded again.
pub struct FfmpegTrimmer;

impl Trimmer for FfmpegTrimmer {
    fn id(&self) -> &str {
        "ffmpeg-program"
    }

    /// Without the program the movie goes into the package whole.
    fn supports(&self, info: &MediaInfo) -> bool {
        info.kind == MediaKind::Movie && Encoders::get().is_ok()
    }

    fn trim(&self, request: &TrimRequest) -> Result<TrimResult, MediaError> {
        let mut source = MediaFormats::builtin().open(&request.source, &OpenOptions::default())?;
        let info = source.info().clone();
        let rate = info
            .video
            .as_ref()
            .and_then(|v| v.frame_rate)
            .ok_or_else(|| MediaError::Unsupported("movie without a frame rate".into()))?;
        let sync = source.sync_frames();
        let mut plan = plan_trim(&info, sync.as_deref(), request)?;
        prepare_output(&request.source, &request.output)?;
        if plan.passthrough
            && let Err(error) = copy(&info, request, &plan, rate)
        {
            let _ = std::fs::remove_file(&request.output);
            if request.mode == TrimMode::Passthrough {
                return Err(error);
            }
            tracing::warn!(%error, source = %request.source.display(), "clip not copied; encoding it again");
            let exact = TrimRequest {
                mode: TrimMode::Reencode,
                ..request.clone()
            };
            plan = plan_trim(&info, None, &exact)?;
        }
        if !plan.passthrough {
            encode_again(source.as_mut(), request, &plan, rate)?;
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

fn prepare_output(source: &Path, output: &Path) -> Result<(), MediaError> {
    if let Some(folder) = output.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(folder).map_err(|e| MediaError::write(folder, e))?;
    }
    if output.exists() {
        if std::fs::canonicalize(output).ok() == std::fs::canonicalize(source).ok() {
            return Err(MediaError::Unsupported(format!(
                "trimming {} would overwrite it",
                source.display()
            )));
        }
        std::fs::remove_file(output).map_err(|e| MediaError::write(output, e))?;
    }
    Ok(())
}

/// Copies the frames of `plan`, which begin at a keyframe and end before one.
fn copy(
    info: &MediaInfo,
    request: &TrimRequest,
    plan: &TrimPlan,
    rate: FrameRate,
) -> Result<(), MediaError> {
    let count = plan.frame_count();
    // A little after the keyframe: at a time rounded to before it the group
    // before would be copied.
    let start = (plan.first_frame as f64 + 0.25) / rate.as_f64();
    let length = count as f64 / rate.as_f64();
    let mut command = ffmpeg();
    command
        .args(["-protocol_whitelist", "file"])
        .args(["-ss", &format!("{start:.6}"), "-i"])
        .arg(std::path::absolute(&request.source).unwrap_or_else(|_| request.source.clone()))
        .args(["-map", "0:V:0", "-map", "0:a?", "-c", "copy"])
        .args(["-t", &format!("{length:.6}")])
        .args(["-frames:v", &count.to_string()])
        .args(["-avoid_negative_ts", "make_zero"])
        .arg(&request.output)
        .stdin(Stdio::null());
    Running::start(&mut command)?.end(&request.output)?;

    let clip = MediaFormats::builtin().open(&request.output, &OpenOptions::default())?;
    let copied = clip.info().video.as_ref().and_then(|v| v.frame_count);
    if copied.is_some_and(|n| n != count) {
        return Err(MediaError::Unsupported(format!(
            "{} frames of {count} were copied",
            copied.unwrap_or_default()
        )));
    }
    PartSound::check(info, plan, rate, &request.output)
}

fn encode_again(
    source: &mut dyn MediaSource,
    request: &TrimRequest,
    plan: &TrimPlan,
    rate: FrameRate,
) -> Result<(), MediaError> {
    let info = source.info().clone();
    let video = info.video.as_ref().expect("a movie has a picture");
    let quicktime = request
        .output
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("mov"));
    let codec = request.reencode_codec.unwrap_or(match quicktime {
        true if video.alpha.has_alpha() => VideoCodec::ProRes(ProResProfile::P4444),
        true => VideoCodec::ProRes(ProResProfile::Hq),
        false => VideoCodec::H264,
    });
    let (width, height) = (video.width, video.height);
    let mut settings = EncodeSettings::new(&request.output, codec, width, height, rate);
    if codec.supports_alpha() && codec != VideoCodec::Hevc {
        settings.alpha = video.alpha;
    }
    if codec == VideoCodec::Hevc && video.bit_depth > 8 {
        settings.bit_depth = 10;
    }
    settings.color = video.color.clone();
    // Tagged with the matrix BAE reads the source with, also where that is
    // because of its size.
    settings.color.matrix = video.color.matrix.resolved(width, height);
    settings.pixel_aspect = video.pixel_aspect;
    if settings.codec == VideoCodec::H264 || settings.codec == VideoCodec::Hevc {
        // Half a bit per pixel, about four times what a delivery gets.
        let pixels = f64::from(width) * f64::from(height) * rate.as_f64();
        settings.bit_rate = Some((0.5 * pixels).clamp(20e6, 240e6) as u64);
    }
    let mut sound = PartSound::of(&info, plan, rate, &request.output);
    settings.audio = sound.as_ref().map(|s| s.settings().clone());
    let mut encoder = Box::new(FfmpegEncoder::new(&settings)?);
    for index in plan.first_frame..=plan.last_frame {
        let result = sound
            .as_mut()
            .map_or(Ok(()), |s| s.send(&mut *encoder, index))
            .and_then(|()| source.decode_cpu(&FrameRequest::new(index)))
            .and_then(|frame| encoder.push_frame(&frame));
        if let Err(error) = result {
            encoder.abort();
            return Err(error);
        }
    }
    encoder.finish().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoders_are_found_in_the_list() {
        let list = "Encoders:\n V..... = Video\n ------\n \
                    V....D h264_nvenc           NVIDIA NVENC H.264 encoder (codec h264)\n \
                    V....D libopenh264          OpenH264 (codec h264)\n \
                    VFS..D prores_ks            Apple ProRes (codec prores)\n";
        let found = Encoders::in_list(list);
        assert_eq!(found.of(VideoCodec::H264), Some("libopenh264"));
        assert_eq!(found.of(VideoCodec::Hevc), None);
        let prores = VideoCodec::ProRes(ProResProfile::Hq);
        assert_eq!(found.of(prores), Some("prores_ks"));
    }

    fn told(settings: &EncodeSettings) -> String {
        let mut command = Command::new("ffmpeg");
        arguments(&mut command, settings, PixelFormat::Rgba8, "libx264");
        let words = command.get_args().map(|a| a.to_string_lossy());
        words.collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn the_matrix_is_named_twice() {
        let rate = FrameRate::FPS_25;
        let mut settings = EncodeSettings::new("a.mp4", VideoCodec::H264, 1920, 1080, rate);
        let said = told(&settings);
        assert!(said.contains("out_color_matrix=bt709"), "{said}");
        assert!(said.contains("-colorspace 1 "), "{said}");
        settings.color.primaries = ColorPrimaries::Bt2020;
        let said = told(&settings);
        assert!(said.contains("out_color_matrix=bt2020"), "{said}");
        assert!(said.contains("-colorspace 9 "), "{said}");
    }

    /// The colours a movie is written with, by the `ffmpeg` that is there. Both
    /// kinds are tried on GitHub: the one of Ubuntu 22.04 (4.4), which takes
    /// BT.601 where nobody names a matrix, and FFmpeg 8.
    #[test]
    #[cfg(feature = "movie-tests")]
    fn a_movie_has_the_colours_it_was_given() {
        // Y'CbCr of BT.709, 8 bits, from its definition.
        let ycbcr = |rgb: [u8; 3]| {
            let [r, g, b] = rgb.map(|v| f64::from(v) / 255.0);
            let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            let (cb, cr) = ((b - y) / 1.8556, (r - y) / 1.5748);
            [16.0 + 219.0 * y, 128.0 + 224.0 * cb, 128.0 + 224.0 * cr]
        };
        let folder = tempfile::tempdir().unwrap();
        for (width, height) in [(1280, 720), (640, 480)] {
            for rgb in [
                [200, 60, 30],
                [30, 180, 60],
                [20, 40, 220],
                [255, 255, 255],
                [0, 0, 0],
            ] {
                let path = folder.path().join("colour.mp4");
                let rate = FrameRate::FPS_24;
                let mut settings =
                    EncodeSettings::new(&path, VideoCodec::H264, width, height, rate);
                settings.quality = Some(1.0);
                let mut encoder = FfmpegWriterFormat.create(&settings).unwrap();
                let pixel = [rgb[0], rgb[1], rgb[2], 255];
                let frame = CpuFrame {
                    width,
                    height,
                    format: PixelFormat::Rgba8,
                    data: pixel.repeat((width * height) as usize),
                    alpha: AlphaMode::Opaque,
                    color: crate::ColorInfo::srgb(),
                    pixel_aspect: crate::PixelAspect::SQUARE,
                };
                for _ in 0..3 {
                    encoder.push_frame(&frame).unwrap();
                }
                encoder.finish().unwrap();
                // The numbers in the file, not what a reader makes of them.
                let read = ffmpeg()
                    .arg("-i")
                    .arg(&path)
                    .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "yuv420p"])
                    .arg("pipe:1")
                    .output()
                    .unwrap();
                let luma = (width * height) as usize;
                let at = [luma / 2, luma + luma / 8, luma + luma / 4 + luma / 8];
                let got = at.map(|i| f64::from(read.stdout[i]));
                let want = ycbcr(rgb);
                let off = got.iter().zip(want).map(|(a, b)| (a - b).abs());
                assert!(
                    off.fold(0.0, f64::max) <= 1.5,
                    "{rgb:?} at {width}×{height}: {got:?}, not {want:?}"
                );
                let movie = MediaFormats::builtin()
                    .open(&path, &OpenOptions::default())
                    .unwrap();
                let color = &movie.info().video.as_ref().unwrap().color;
                assert_eq!(color.matrix, MatrixCoefficients::Bt709);
            }
        }
    }
}
