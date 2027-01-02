//! Movies and stills imported by general plug-ins. Discovery publishes only descriptions.
//! Inputs have distinct IDs. Up to two processes per plug-in each own one
//! mapping and serialize writes until the last GPU read has finished.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use bae_aex_host::ipc::{
    Depth, FILE_SOUND_BLOCK, FileInfo, FileTime, Runner, RunnerError, WORLD_SLACK,
};
use bae_aex_host::stay::FileFormat;
use bae_gpu::{GpuContext, wgpu};
use bae_media::audio::AudioReader;
use bae_media::{
    AlphaMode, AlphaOutput, AudioInfo, CpuFrame, FrameRate, FrameRequest, GpuFrame, MediaError,
    MediaFormat, MediaFormats, MediaGpu, MediaInfo, MediaKind, MediaSource, PixelAspect,
    PixelFormat, SampleType, VideoInfo,
};
use parking_lot::{Mutex, RwLock};

use crate::gpu_frame::{FrameBuffers, FramePasses, MovieAlpha};

const STILL_OUTPUT: u32 = 8;

// AEIO descriptions only carry input suffixes when INPUT is set. FIM
// registrations have no AEIO flags and can only resolve, never decode.
fn importer(format: &FileFormat) -> bool {
    format.flags == [0; 2] && available(format)
}

fn available(format: &FileFormat) -> bool {
    !format.extensions.is_empty() || cfg!(target_os = "macos") && !format.kinds.is_empty()
}

#[cfg(any(test, target_os = "macos"))]
fn kind_match(kinds: &[[i32; 2]], [kind, creator]: [i32; 2]) -> bool {
    kinds
        .iter()
        .any(|&[ty, author]| ty == kind && (author == 0 || author == creator))
}

#[cfg(target_os = "macos")]
fn legacy<'a>(path: &Path, mut formats: impl Iterator<Item = &'a FileFormat>) -> bool {
    let mut found = None;
    formats.any(|m| {
        !m.kinds.is_empty()
            && found
                .get_or_insert_with(|| bae_platform::alias::file_kind(path))
                .is_some_and(|k| kind_match(&m.kinds, k))
    })
}

fn matched(format: &FileFormat, path: &Path, ext: &str, by_suffix: bool) -> bool {
    if by_suffix {
        return format
            .extensions
            .iter()
            .any(|e| e.eq_ignore_ascii_case(ext));
    }
    #[cfg(target_os = "macos")]
    {
        legacy(path, std::iter::once(format))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = path;
        false
    }
}

struct Readers {
    runner: PathBuf,
    modules: &'static [(PathBuf, FileFormat)],
    suffixes: Vec<&'static str>,
    pools: Arc<Pools>,
    still: bool,
    sequence: Option<Mutex<Option<SequenceLane>>>,
}

pub(super) fn publish(runner: &Path, mut found: Vec<(PathBuf, FileFormat)>) {
    const INPUT: u32 = 1;
    const VIDEO: u32 = 16;
    MediaFormats::install_auxiliary(
        found
            .iter()
            .flat_map(|(_, m)| m.auxiliary.iter().map(|e| e.0.clone()))
            .collect(),
    );
    found.retain(|(_, m)| {
        importer(m)
            || (m.flags[0] & INPUT != 0
                && (m.still_input || m.flags[0] & (VIDEO | STILL_OUTPUT) != 0)
                && available(m))
    });
    if found.is_empty() {
        return;
    }
    bae_i18n::register_base([
        (
            STOPPED,
            "读这个文件的插件停了：{file}。要再试，请右键素材选‘重新加载素材’。",
        ),
        (
            CHANGED,
            "这个文件的内容变了：{file}。请右键素材选‘重新加载素材’。",
        ),
    ]);
    // The borrowed extension list lives as long as the startup scan.
    static MODULES: OnceLock<Vec<(PathBuf, FileFormat)>> = OnceLock::new();
    let modules = MODULES.get_or_init(|| found);
    let pools = Arc::new(Pools::default());
    let mut readers: Vec<Arc<dyn MediaFormat>> = Vec::new();
    // Keep movie, still and import-only readers distinct while building
    // their extension lists in a single implementation.
    for kind in [Some(false), Some(true), None] {
        let mut suffixes = Vec::new();
        let mut present = false;
        for (_, module) in modules {
            if (!importer(module)).then_some(module.still_input) == kind {
                present = true;
                suffixes.extend(module.extensions.iter().map(String::as_str));
            }
        }
        if !present {
            continue;
        }
        suffixes.sort_unstable();
        suffixes.dedup();
        let reader: Arc<dyn MediaFormat> = match kind {
            Some(still) => Arc::new(Readers {
                runner: runner.into(),
                modules,
                suffixes,
                pools: pools.clone(),
                still,
                sequence: None,
            }),
            None => Arc::new(Importers {
                runner: runner.into(),
                modules,
                suffixes,
            }),
        };
        readers.push(reader);
    }
    MediaFormats::install_readers(readers);
    bae_gpu::warm_up::request_redraw();
}

struct Importers {
    runner: PathBuf,
    modules: &'static [(PathBuf, FileFormat)],
    suffixes: Vec<&'static str>,
}

impl MediaFormat for Importers {
    #[cfg(target_os = "macos")]
    fn legacy_kind(&self, path: &Path) -> bool {
        legacy(
            path,
            self.modules.iter().map(|(_, m)| m).filter(|m| importer(m)),
        )
    }
    fn id(&self) -> &str {
        "aegp-import"
    }
    fn extensions(&self) -> &[&str] {
        &self.suffixes
    }
    fn sniff(&self, _: &[u8]) -> bool {
        false
    }
    fn is_image(&self) -> bool {
        false
    }
    fn open(&self, path: &Path) -> Result<Box<dyn MediaSource>, MediaError> {
        Err(MediaError::UnsupportedFormat(path.display().to_string()))
    }

    fn import_path(
        &self,
        path: &Path,
        options: &bae_media::OpenOptions,
    ) -> Result<Option<PathBuf>, MediaError> {
        use bae_media::SequenceMode;
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default();
        let mode = match options.sequence {
            SequenceMode::Single => "single",
            SequenceMode::Sequence => "sequence",
            SequenceMode::Alphabetical => "alphabetical",
        };
        let mut failure = None;
        let by_suffix =
            !cfg!(target_os = "macos") || self.suffixes.iter().any(|e| e.eq_ignore_ascii_case(ext));
        for (plugin, flavor) in self.modules {
            if flavor.import_modes & 1 == 0 || !matched(flavor, path, ext, by_suffix) {
                continue;
            }
            let resolve = || -> Result<PathBuf, RunnerError> {
                let mut runner = Runner::start_for(&self.runner, plugin)?;
                runner.check_format(plugin, flavor)?;
                let path = path
                    .to_str()
                    .ok_or_else(|| RunnerError::Failed("invalid file name".into()))?;
                runner.import_file(
                    flavor,
                    serde_json::json!(["import", path, mode, options.sequence_range]),
                )
            };
            match resolve() {
                Ok(chosen) => return sibling(path, &chosen).map(Some),
                Err(e) => {
                    failure.get_or_insert(e);
                }
            }
        }
        Err(match failure {
            Some(error) => MediaError::decode(path, error),
            None => MediaError::UnsupportedFormat(path.display().to_string()),
        })
    }
}

fn sibling(path: &Path, chosen: &Path) -> Result<PathBuf, MediaError> {
    let source = path.canonicalize().map_err(|e| MediaError::io(path, e))?;
    let file = chosen
        .canonicalize()
        .map_err(|e| MediaError::io(chosen, e))?;
    if source == file || source.parent() != file.parent() || !file.is_file() {
        return Err(MediaError::decode(path, "expected a sibling footage file"));
    }
    Ok(file)
}

impl MediaFormat for Readers {
    #[cfg(target_os = "macos")]
    fn legacy_kind(&self, path: &Path) -> bool {
        legacy(
            path,
            self.modules
                .iter()
                .map(|(_, m)| m)
                .filter(|m| !importer(m) && m.still_input == self.still),
        )
    }
    fn id(&self) -> &str {
        if self.still { "aeio-still" } else { "aeio" }
    }

    fn extensions(&self) -> &[&str] {
        &self.suffixes
    }

    fn sniff(&self, _: &[u8]) -> bool {
        false
    }

    fn is_image(&self) -> bool {
        self.still
    }

    fn sequence_reader(&self) -> Option<Arc<dyn MediaFormat>> {
        Some(Arc::new(Self {
            runner: self.runner.clone(),
            modules: self.modules,
            suffixes: self.suffixes.clone(),
            pools: self.pools.clone(),
            still: self.still,
            sequence: Some(Mutex::new(None)),
        }))
    }

    fn retry_after_crash(&self, path: &Path) {
        for pool in self.pools.0.lock().values() {
            pool.location.stopped.write().remove(path);
        }
    }

    fn open(&self, path: &Path) -> Result<Box<dyn MediaSource>, MediaError> {
        self.movie(path, false)?
            .map(|movie| Box::new(movie) as Box<dyn MediaSource>)
            .ok_or_else(|| MediaError::UnsupportedFormat(path.display().to_string()))
    }

    fn open_audio(&self, path: &Path) -> Result<Option<AudioReader>, MediaError> {
        Ok(self.movie(path, true)?.map(|movie| {
            Box::new(Track {
                movie,
                start: 0,
                samples: Vec::new(),
            }) as AudioReader
        }))
    }

    fn priority(&self) -> i32 {
        i32::MIN
    }
}

impl Readers {
    fn movie(&self, path: &Path, sound: bool) -> Result<Option<Movie<'static>>, MediaError> {
        const AUDIO: u32 = 32;
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default();
        let mut failure = None;
        let by_suffix =
            !cfg!(target_os = "macos") || self.suffixes.iter().any(|e| e.eq_ignore_ascii_case(ext));
        for (plugin, reader) in self.modules {
            if importer(reader)
                || reader.still_input != self.still
                || (sound && reader.flags[0] & AUDIO == 0)
            {
                continue;
            }
            if !matched(reader, path, ext, by_suffix) {
                continue;
            }
            let opened = if let Some(sequence) = &self.sequence {
                let mut pin = sequence.lock();
                if pin.as_ref().is_some_and(|s| s.plugin != plugin.as_path()) {
                    *pin = None;
                }
                let session = pin.get_or_insert_with(|| {
                    let lane = self.pools.reserve(&self.runner, plugin);
                    lane.lock().sequences += 1;
                    SequenceLane { lane, plugin }
                });
                let lane = session.lane.clone();
                drop(pin);
                Pools::on_lane(lane, reader, path)
            } else {
                self.pools.open(&self.runner, plugin, reader, path)
            };
            match opened {
                Ok(movie) if sound && movie.info.audio.is_empty() => continue,
                Ok(movie) => return Ok(Some(movie)),
                Err(e) => {
                    tracing::warn!("AEIO reader {}: {e}", reader.name);
                    failure.get_or_insert(e);
                }
            }
        }
        failure.map_or(Ok(None), Err)
    }
}

fn audio(input: FileInfo) -> Vec<AudioInfo> {
    let (ticks, scale) = input.duration;
    if !input.stereo_pcm || ticks <= 0 || scale == 0 {
        return vec![];
    }
    let frames = (ticks as u64 * 48_000).div_ceil(u64::from(scale));
    if frames > i32::MAX as u64 {
        return vec![];
    }
    vec![AudioInfo {
        sample_rate: 48_000,
        channels: 2,
        frame_count: Some(frames),
        codec: "pcm_s16".into(),
    }]
}

// The mixer has its own input ID. Only a cache miss needs the shared
// mapping and waits for a preceding direct GPU read of that mapping.
struct Track {
    movie: Movie<'static>,
    start: u64,
    samples: Vec<f32>,
}

impl bae_media::AudioWindow for Track {
    fn info(&self) -> &AudioInfo {
        &self.movie.info.audio[0]
    }

    fn read_window(&mut self, start: u64, count: u64) -> Result<&[f32], MediaError> {
        let total = self.info().frame_count.unwrap();
        let count = count.min(total.saturating_sub(start));
        if count == 0 {
            return Ok(&[]);
        }
        let end = start + count;
        if start >= self.start && end - self.start <= (self.samples.len() / 2) as u64 {
            return Ok(
                &self.samples[(start - self.start) as usize * 2..(end - self.start) as usize * 2]
            );
        }
        self.samples.clear();
        self.start = start;
        self.samples
            .try_reserve(count as usize * 2)
            .map_err(|e| MediaError::decode(&self.movie.info.path, e))?;
        let mut first = start;
        while first < end {
            let n = (end - first).min(u64::from(FILE_SOUND_BLOCK)) as u32;
            let mut slot = self.movie.lane.lock();
            let process = self.movie.process(&mut slot)?;
            process.prepare((FILE_SOUND_BLOCK as usize + 1) * 4)?;
            let pcm = process
                .runner
                .read_file_sound(self.movie.id.get(), first as u32, n)
                .map_err(|e| process.location.failed(&self.movie.info.path, e))?;
            self.samples.extend(
                pcm.as_chunks::<2>()
                    .0
                    .iter()
                    .map(|&pair| f32::from(i16::from_ne_bytes(pair)) * (1. / 32768.)),
            );
            first += u64::from(n);
        }
        Ok(&self.samples)
    }
}

fn native_clock(input: FileInfo, rate: Option<FrameRate>) -> Option<bae_media::time::Timecode> {
    let rate = rate?;
    let (ticks, scale) = input
        .native_start
        .or_else(|| input.drop_frame.map(|_| (0, 1)))?;
    if scale == 0 || rate.den == 0 || rate.num == 0 {
        return None;
    }
    let denom = i128::from(scale) * i128::from(rate.den);
    let num = i128::from(ticks) * i128::from(rate.num);
    let frame = (num + denom / 2).div_euclid(denom);
    let drop = input.drop_frame.unwrap_or(false) && bae_media::time::is_ntsc(rate);
    let base = i128::from(bae_media::time::timecode_base(rate));
    let day = 86400 * base - if drop { 1296 * (base / 15) } else { 0 };
    Some(bae_media::time::Timecode::from_frame_number(
        frame.rem_euclid(day) as u64,
        rate,
        drop,
    ))
}

fn video(input: FileInfo, name: &str, still: bool) -> Result<VideoInfo, String> {
    if input.argb_bytes().is_none() {
        return Err(format!("invalid AEIO frame size {:?}", input.size));
    }
    let (ticks, scale) = input.duration;
    if !still && (input.fps <= 0 || ticks <= 0 || scale == 0) {
        return Err(format!(
            "invalid AEIO timing: {} at {ticks}/{scale}",
            input.fps
        ));
    }
    // Both depths use ARGB worlds. Only RGB has a spare byte. AE 26.2.1
    // script import kept unlabeled ARGB straight; the UI can ask or override.
    let (alpha, matte) = match (input.depth, input.alpha) {
        (24, _) => (AlphaMode::Opaque, [0; 3]),
        (32, None) => (AlphaMode::Straight, [0; 3]),
        (32, Some(label)) => match label.kind {
            2 | 3 => (AlphaMode::Opaque, [0; 3]),
            0 if label.flags & 1 == 0 => (AlphaMode::Straight, [0; 3]),
            0 | 1 => (AlphaMode::Premultiplied, label.color),
            other => return Err(format!("unknown AEIO alpha type {other}")),
        },
        (d @ (34 | 36 | 40 | -16 | -32), _) => {
            return Err(format!("unsupported AEIO grayscale depth {d}"));
        }
        (d, _) => return Err(format!("unsupported AEIO input depth {d}")),
    };
    let (frame_rate, count) = if still {
        (None, 1)
    } else {
        let rate = FrameRate::from_fps(f64::from(input.fps) / 65536.0);
        let count =
            (ticks as u64 * u64::from(rate.num)).div_ceil(u64::from(scale) * u64::from(rate.den));
        (Some(rate), count)
    };
    Ok(VideoInfo {
        source_picture: Some(bae_model::asset::PictureInterpretation {
            depth: input.depth,
            lower_first: match input.fields {
                Some([1, order @ (0 | 1)]) if !still => Some(order == 1),
                _ => None,
            },
            high_quality: false,
        }),
        width: input.size[0] as u32,
        height: input.size[1] as u32,
        pixel_aspect: input
            .aspect
            .map_or(PixelAspect::SQUARE, |[x, y]| PixelAspect::new(x, y)),
        frame_rate,
        frame_count: Some(count),
        bit_depth: 8,
        sample_type: SampleType::UInt,
        color: Default::default(),
        alpha,
        alpha_unlabeled: input.depth == 32 && input.alpha.is_none(),
        matte,
        codec: name.into(),
    })
}

type Lane = Arc<Mutex<Slot>>;

#[derive(Default)]
struct Pools(Mutex<HashMap<PathBuf, Pool>>);

struct Pool {
    lanes: [Lane; 2],
    location: Arc<Location>,
}

struct Location {
    exe: PathBuf,
    plugin: PathBuf,
    stopped: RwLock<HashSet<PathBuf>>,
}

const STOPPED: &str = "The plug-in reading {file} stopped. To try again, right-click the footage and choose Reload Footage.";
const CHANGED: &str =
    "The contents of {file} changed. Right-click the footage and choose Reload Footage.";

fn reload(path: &Path, message: &str) -> MediaError {
    let file = path
        .file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy();
    MediaError::Reader(bae_i18n::tr(message).replace("{file}", &file))
}

impl Location {
    fn check(&self, path: &Path) -> Result<(), MediaError> {
        if self.stopped.read().contains(path) {
            return Err(reload(path, STOPPED));
        }
        Ok(())
    }

    fn failed(&self, path: &Path, error: RunnerError) -> MediaError {
        if matches!(
            error,
            RunnerError::Crashed(_) | RunnerError::TooMuchMemory(_)
        ) {
            self.stopped.write().insert(path.to_owned());
            tracing::warn!("AEIO reader stopped on {}: {error}", path.display());
            return reload(path, STOPPED);
        }
        MediaError::decode(path, error)
    }
}

// The last member can close while the sequence still needs this process.
// The lease pins the lane, never an input file or a particular runner epoch.
struct SequenceLane {
    lane: Lane,
    plugin: &'static Path,
}

impl Drop for SequenceLane {
    fn drop(&mut self) {
        let mut slot = self.lane.lock();
        slot.sequences -= 1;
        if slot.sequences == 0 && slot.current.as_ref().is_some_and(|p| p.inputs == 0) {
            slot.current = None;
        }
    }
}

struct Slot {
    sequences: usize,
    location: Arc<Location>,
    epoch: u64,
    current: Option<Process>,
}

struct Process {
    buffers: Option<Buffers>,
    runner: Runner,
    location: Arc<Location>,
    modules: Vec<FileFormat>,
    inputs: usize,
}

impl Drop for Process {
    fn drop(&mut self) {
        if let Some(mut buffers) = self.buffers.take() {
            let _ = buffers.finish();
        }
    }
}

type OpenedMovie = (usize, FileInfo, VideoInfo, Option<String>);

impl Process {
    fn start(location: &Arc<Location>) -> Result<Self, RunnerError> {
        let mut runner = Runner::start_for(&location.exe, &location.plugin)?;
        runner.watch_cpu(bae_platform::process::cpu_time);
        let modules = runner.file_formats(&location.plugin)?;
        Ok(Self {
            buffers: None,
            runner,
            location: location.clone(),
            modules,
            inputs: 0,
        })
    }

    fn prepare(&mut self, len: usize) -> Result<(), MediaError> {
        if let Some(buffers) = &mut self.buffers {
            buffers.finish()?;
            if !self.runner.frame_memory_fits(len) {
                // Release the GPU import before frame_memory unmaps the old region.
                self.buffers = None;
            }
        }
        Ok(())
    }

    fn open(&mut self, reader: &FileFormat, path: &Path) -> Result<OpenedMovie, MediaError> {
        if self.modules.get(reader.index) != Some(reader) {
            return Err(MediaError::decode(path, "AEIO registration changed"));
        }
        let (id, input, color) = self
            .runner
            .open_file_with_color(reader, path)
            .map_err(|e| self.location.failed(path, e))?;
        let still = reader.still_input;
        let mut video = video(input, &reader.name, still).map_err(|why| {
            let _ = self.runner.close_file(id);
            MediaError::decode(path, why)
        })?;
        if let Some([p, t, m, r]) = color.codes {
            video.color = bae_media::ColorInfo::from_cicp(p, t, m, r != 0);
        }
        if !color.icc.is_empty() {
            video.color.icc_profile = Some(color.icc.into());
        }
        self.inputs += 1;
        Ok((id, input, video, color.description))
    }
}

struct Movie<'a> {
    lane: Lane,
    reader: &'a FileFormat,
    epoch: Cell<u64>,
    id: Cell<usize>,
    input: FileInfo,
    source_color: Option<String>,
    info: MediaInfo,
}

impl Pools {
    // Choose under the directory lock, release it before any IPC or GPU wait.
    // Each outstanding open and each Movie holds exactly one lane reference.
    fn reserve(&self, exe: &Path, plugin: &Path) -> Lane {
        let mut pools = self.0.lock();
        let pool = pools.entry(plugin.to_owned()).or_insert_with(|| {
            let location = Arc::new(Location {
                exe: exe.into(),
                plugin: plugin.into(),
                stopped: RwLock::default(),
            });
            let lanes = std::array::from_fn(|_| {
                Arc::new(Mutex::new(Slot {
                    location: location.clone(),
                    epoch: 0,
                    current: None,
                    sequences: 0,
                }))
            });
            Pool { lanes, location }
        });
        let [a, b] = &pool.lanes;
        if Arc::strong_count(a) <= Arc::strong_count(b) {
            a.clone()
        } else {
            b.clone()
        }
    }

    fn open<'a>(
        &self,
        exe: &Path,
        plugin: &Path,
        reader: &'a FileFormat,
        path: &Path,
    ) -> Result<Movie<'a>, MediaError> {
        Self::on_lane(self.reserve(exe, plugin), reader, path)
    }

    fn on_lane<'a>(
        lane: Lane,
        reader: &'a FileFormat,
        path: &Path,
    ) -> Result<Movie<'a>, MediaError> {
        let mut slot = lane.lock();
        let (id, input, video, source_color) = slot.open(reader, path)?;
        let epoch = slot.epoch;
        drop(slot);
        Ok(Movie {
            lane,
            reader,
            epoch: Cell::new(epoch),
            id: Cell::new(id),
            input,
            source_color,
            info: MediaInfo {
                path: path.into(),
                kind: if reader.still_input {
                    MediaKind::Still
                } else {
                    MediaKind::Movie
                },
                format: if reader.still_input {
                    "aeio-still"
                } else {
                    "aeio"
                }
                .into(),
                timecode: native_clock(input, video.frame_rate),
                video: Some(video),
                audio: if reader.still_input {
                    Vec::new()
                } else {
                    audio(input)
                },
                sequence: None,
            },
        })
    }
}

impl Slot {
    fn open(&mut self, reader: &FileFormat, path: &Path) -> Result<OpenedMovie, MediaError> {
        self.location.check(path)?;
        if self.current.as_ref().is_none_or(|p| !p.runner.alive()) {
            self.current = None;
            self.epoch += 1;
            self.current =
                Some(Process::start(&self.location).map_err(|e| MediaError::decode(path, e))?);
        }
        let process = self.current.as_mut().unwrap();
        let result = process.open(reader, path);
        if process.inputs == 0 {
            self.current = None;
        }
        result
    }

    fn close(&mut self, id: usize, path: &Path) {
        if let Some(process) = self.current.as_mut() {
            if process.runner.alive()
                && let Err(error) = process.runner.close_file(id)
            {
                self.location.failed(path, error);
            }
            process.inputs -= 1;
            if process.inputs == 0 && self.sequences == 0 {
                self.current = None;
            }
        }
    }
}

impl Movie<'_> {
    fn process<'a>(&self, slot: &'a mut Slot) -> Result<&'a mut Process, MediaError> {
        let path = &self.info.path;
        if slot.epoch != self.epoch.get() || slot.current.as_ref().is_none_or(|p| !p.runner.alive())
        {
            let (id, input, video, source_color) = slot.open(self.reader, path)?;
            if input != self.input
                || video.color != self.info.video.as_ref().unwrap().color
                || source_color != self.source_color
            {
                slot.close(id, path);
                return Err(reload(path, CHANGED));
            }
            self.epoch.set(slot.epoch);
            self.id.set(id);
        } else {
            slot.location.check(path)?;
        }
        Ok(slot.current.as_mut().unwrap())
    }

    fn read<'a>(&self, process: &'a mut Process, index: i64) -> Result<&'a [u8], MediaError> {
        let video = self.info.video.as_ref().unwrap();
        let count = video.frame_count.unwrap();
        if index < 0 || index as u64 >= count {
            return Err(MediaError::FrameOutOfRange { index, count });
        }
        let rate = video.frame_rate.unwrap_or(FrameRate::new(1, 1));
        let time = (index as u64 * u64::from(rate.den))
            .try_into()
            .map_err(|_| MediaError::decode(&self.info.path, "AEIO time overflow"))?;
        process.prepare(self.input.argb_bytes().unwrap() + WORLD_SLACK)?;
        let [scale, step] = crate::effect::ae_time_base(rate);
        let at = FileTime {
            start: (time, rate.num),
            duration: (step as i32, scale),
        };
        process
            .runner
            .read_file_frame(self.id.get(), self.input, at)
            .map_err(|e| process.location.failed(&self.info.path, e))
    }

    fn alpha(&self, request: &FrameRequest) -> MovieAlpha {
        let video = self.info.video.as_ref().unwrap();
        let mode = if video.alpha.has_alpha() {
            request.alpha_override.unwrap_or(video.alpha)
        } else {
            AlphaMode::Opaque
        };
        let matte = request.matte.unwrap_or_else(|| {
            if request.alpha_override.is_some() {
                [0; 3]
            } else {
                video.matte.map(|c| u16::from(c) * 257)
            }
        });
        MovieAlpha {
            mode,
            inverted: self.input.alpha.is_some_and(|a| a.flags & 2 != 0),
            matte,
        }
    }
}

impl Drop for Movie<'_> {
    fn drop(&mut self) {
        let mut slot = self.lane.lock();
        // A replacement process may have issued the same ID.
        if slot.epoch == self.epoch.get() {
            slot.close(self.id.get(), &self.info.path);
        }
    }
}

struct Buffers {
    gpu: Arc<GpuContext>,
    frames: FrameBuffers,
    pending: Option<wgpu::SubmissionIndex>,
}

impl Buffers {
    // Only the next write or close waits for the GPU. The caller can submit
    // work using the returned texture immediately, on the same queue.
    fn finish(&mut self) -> Result<(), MediaError> {
        if let Some(index) = self.pending.clone() {
            self.gpu
                .device()
                .poll(wgpu::PollType::Wait {
                    submission_index: Some(index),
                    timeout: None,
                })
                .map_err(|e| MediaError::Unsupported(e.to_string()))?;
            self.pending = None;
        }
        Ok(())
    }
}

fn rgba(pixels: &[u8], width: u32, mode: AlphaMode, inverted: bool) -> Vec<u8> {
    let stride = Depth::Eight.row_bytes(width);
    let mut out = Vec::<[u8; 4]>::with_capacity(pixels.len() / stride * width as usize);
    for row in pixels.chunks_exact(stride) {
        let (pixels, _) = row[..width as usize * 4].as_chunks::<4>();
        let mask = if inverted { 255 } else { 0 };
        let force = if mode.has_alpha() { 0 } else { 255 };
        out.extend(
            pixels
                .iter()
                .map(|&[a, r, g, b]| [r, g, b, (a ^ mask) | force]),
        );
    }
    out.into_flattened()
}

impl MediaSource for Movie<'_> {
    fn source_color_description(&self) -> Option<&str> {
        self.source_color.as_deref()
    }

    fn native_sequence_rate(&self) -> Option<FrameRate> {
        (self.info.kind == MediaKind::Still && self.input.sequence_fps > 0)
            .then(|| FrameRate::from_fps(f64::from(self.input.sequence_fps) / 65536.0))
    }

    fn info(&self) -> &MediaInfo {
        &self.info
    }

    fn has_open_decoder(&self) -> bool {
        true
    }

    fn decode_cpu(&mut self, request: &FrameRequest) -> Result<CpuFrame, MediaError> {
        let [width, height] = self.input.size.map(|v| v as u32);
        let alpha = self.info.video.as_ref().unwrap().alpha;
        let inverted = self.input.alpha.is_some_and(|a| a.flags & 2 != 0);
        let mut slot = self.lane.lock();
        let process = self.process(&mut slot)?;
        Ok(CpuFrame {
            width,
            height,
            format: PixelFormat::Rgba8,
            data: rgba(self.read(process, request.index)?, width, alpha, inverted),
            alpha,
            color: self.info.video.as_ref().unwrap().color.clone(),
            pixel_aspect: self.info.video.as_ref().unwrap().pixel_aspect,
        })
    }

    fn decode_gpu(
        &mut self,
        request: &FrameRequest,
        gpu: &MediaGpu,
    ) -> Result<GpuFrame, MediaError> {
        let alpha = self.alpha(request);
        if request.downscale > 1
            || request.alpha_output != AlphaOutput::Premultiplied
            || request.invert_alpha
        {
            let mut effective = *request;
            effective.matte = (alpha.matte != [0; 3]).then_some(alpha.matte);
            return gpu.upload(&self.decode_cpu(request)?, &effective);
        }
        let ctx = gpu.context();
        let [width, height] = self.input.size.map(|v| v as u32);
        let mut slot = self.lane.lock();
        let process = self.process(&mut slot)?;
        let len = self.read(process, request.index)?.len();
        let memory = process
            .runner
            .frame_memory(len + WORLD_SLACK)
            .map_err(|e| MediaError::decode(&self.info.path, e))?;
        if process
            .buffers
            .as_ref()
            .is_none_or(|b| !Arc::ptr_eq(ctx, &b.gpu))
        {
            process.buffers = Some(Buffers {
                gpu: ctx.clone(),
                frames: FrameBuffers::new(ctx, memory).map_err(MediaError::Unsupported)?,
                pending: None,
            });
        }
        let buffers = process.buffers.as_mut().unwrap();
        let texture = gpu.create_frame_texture(width, height)?;
        let mut encoder = ctx.device().create_command_encoder(&Default::default());
        buffers
            .frames
            .fetch(ctx, &mut encoder, memory, 0..len)
            .map_err(MediaError::Unsupported)?;
        let output = if alpha.mode.has_alpha() {
            AlphaMode::Premultiplied
        } else {
            AlphaMode::Opaque
        };
        FramePasses::get(ctx).import_movie(
            ctx,
            &mut encoder,
            buffers.frames.target(),
            [width, height],
            &texture,
            alpha,
        );
        let index = ctx.queue().submit([encoder.finish()]);
        if matches!(buffers.frames, FrameBuffers::Direct(_)) {
            buffers.pending = Some(index);
        }
        Ok(GpuFrame {
            texture,
            alpha: output,
            color: self.info.video.as_ref().unwrap().color.clone(),
            pixel_aspect: self.info.video.as_ref().unwrap().pixel_aspect,
            channels: None,
            part: None,
            ink: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bae_aex_host::ipc::FileAlpha;

    fn clip() -> FileInfo {
        FileInfo {
            size: [65, 33],
            depth: 32,
            fps: 24 << 16,
            duration: (3, 24),
            stereo_pcm: false,
            alpha: Some(FileAlpha {
                version: 0,
                flags: 0,
                color: [0; 3],
                kind: 0,
            }),
            ..Default::default()
        }
    }

    #[test]
    fn file_depth_and_field_order_survive_without_inference_from_the_working_pixels() {
        use bae_model::{Value, asset::attrs::PIXEL_DEPTH};
        let mut input = clip();
        input.depth = 24;
        input.fields = Some([1, 0]);
        for still in [false, true] {
            let info = MediaInfo {
                path: "fields.b3f".into(),
                format: "test".into(),
                kind: if still {
                    MediaKind::Still
                } else {
                    MediaKind::Movie
                },
                video: Some(video(input, "test", still).unwrap()),
                audio: Vec::new(),
                timecode: None,
                sequence: None,
            };
            let attrs = info.asset_attributes();
            assert!(attrs.contains(&(PIXEL_DEPTH, Value::Int(24))));
            assert_eq!(
                attrs.contains(&(
                    "ae:fieldSeparationType",
                    Value::Enum("upper_field_first".into())
                )),
                !still
            );
        }
    }

    #[test]
    fn native_timecode_keeps_the_first_frame_independent_of_decoder_time() {
        let mut input = clip();
        let rate = FrameRate::new(30000, 1001);
        assert!(native_clock(input, Some(rate)).is_none());
        input.native_start = Some((1800 * 1001, 30000));
        input.drop_frame = Some(true);
        let tc = native_clock(input, Some(rate)).unwrap();
        assert_eq!(tc.to_frame_number(rate), 1800);
        assert!(tc.drop_frame);
        input.native_start = Some((-1, 24));
        let tc = native_clock(input, Some(FrameRate::FPS_24)).unwrap();
        assert_eq!(tc.to_frame_number(FrameRate::FPS_24), 24 * 86400 - 1);
        assert!(!tc.drop_frame);
    }

    #[test]
    fn only_a_described_movie_can_be_imported() {
        let mut input = clip();
        let info = video(input, "Reader", false).unwrap();
        assert_eq!(info.frame_rate, Some(FrameRate::FPS_24));
        assert_eq!(info.frame_count, Some(3));
        assert_eq!(info.alpha, AlphaMode::Straight);
        assert!(!info.alpha_unlabeled);
        input.duration.1 = 0;
        assert!(video(input, "Reader", false).is_err());
        input = clip();
        input.fps = 0;
        assert!(video(input, "Reader", false).is_err());
    }

    #[test]
    fn only_untagged_argb_keeps_straight_alpha_and_follows_import_preferences() {
        let mut input = clip();
        input.alpha = None;
        let argb = video(input, "Reader", false).unwrap();
        assert_eq!(argb.alpha, AlphaMode::Straight);
        assert!(argb.alpha_unlabeled);
        input.depth = 24;
        let rgb = video(input, "Reader", false).unwrap();
        assert_eq!(rgb.alpha, AlphaMode::Opaque);
        assert!(!rgb.alpha_unlabeled);
    }

    #[test]
    fn rgb_and_labeled_argb_describe_eight_bit_worlds() {
        let mut input = clip();
        input.depth = 24;
        let rgb = video(input, "Reader", false).unwrap();
        assert_eq!((rgb.bit_depth, rgb.alpha), (8, AlphaMode::Opaque));
        input.depth = 32;
        for kind in [2, 3] {
            input.alpha.as_mut().unwrap().kind = kind;
            let tagged = video(input, "Reader", false).unwrap();
            assert_eq!(tagged.alpha, AlphaMode::Opaque);
            assert!(!tagged.alpha_unlabeled);
        }
        for (kind, flags) in [(1, 0), (0, 1)] {
            let label = input.alpha.as_mut().unwrap();
            label.kind = kind;
            label.flags = flags;
            label.color = [128, 23, 45];
            let tagged = video(input, "Reader", false).unwrap();
            assert_eq!(tagged.alpha, AlphaMode::Premultiplied);
            assert_eq!(tagged.matte, [128, 23, 45]);
        }
        for (depth, why) in [(16, "depth 16"), (40, "grayscale"), (-16, "grayscale")] {
            input.depth = depth;
            assert!(video(input, "Reader", false).unwrap_err().contains(why));
        }
    }

    #[test]
    fn pulse_track_uses_the_clip_duration_not_the_last_guard_sample() {
        let mut input = clip();
        assert!(audio(input).is_empty());
        input.stereo_pcm = true;
        assert_eq!(audio(input)[0].frame_count, Some(6000));
        input.duration = (1, 24);
        assert_eq!(audio(input)[0].frame_count, Some(2000));
        input.duration = (1, 0);
        assert!(audio(input).is_empty());
    }

    #[test]
    #[ignore = "needs BAE_AEX_RUNNER and the installed BAE_AEX_TEST_PULSE example"]
    fn shared_picture_and_pulse_reader_delivers_the_measured_samples_to_the_mixer() {
        use bae_media::{AudioSource, FileAudio};
        let exe = PathBuf::from(std::env::var_os("BAE_AEX_RUNNER").unwrap());
        let plugin = PathBuf::from(std::env::var_os("BAE_AEX_TEST_PULSE").unwrap());
        let mut runner = Runner::start_for(&exe, &plugin).unwrap();
        let module = runner.file_formats(&plugin).unwrap().remove(0);
        drop(runner);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pulse.b3a");
        std::fs::write(&path, b"BAE3............").unwrap();
        publish(&exe, vec![(plugin, module)]);
        let formats = MediaFormats::builtin();
        let mut picture = formats.open(&path, &Default::default()).unwrap();
        let _other_lane = formats.open(&path, &Default::default()).unwrap();
        let mut source = FileAudio::open(&path).unwrap();
        let gpu = MediaGpu::new(GpuContext::new_headless(Default::default()).unwrap());
        let frame = picture.decode_gpu(&FrameRequest::new(0), &gpu).unwrap();
        assert_eq!(source.info().frame_count, Some(6000));
        let data = source.read(0, 6000).unwrap();
        assert_eq!(
            picture
                .decode_cpu(&FrameRequest::new(1))
                .unwrap()
                .pixel(56, 16),
            b"...."
        );
        let pixel = gpu.read_back(&frame).unwrap().pixel_f32(56, 16);
        assert!((pixel[3] - 46. / 255.).abs() < 0.001);
        assert_eq!((data.sample_rate, data.channels), (48000, 2));
        assert_eq!(data.samples.len(), 12_000);
        for (i, &pair) in data.samples.as_chunks::<2>().0.iter().enumerate() {
            let a = (i / 2000 + 1) as f32 / 8.;
            let expected = match i % 2000 {
                0 => [a, 0.],
                1 => [0., -a],
                1998 => [-a, 0.],
                1999 => [0., a],
                _ => [0.; 2],
            };
            assert_eq!(pair, expected, "sample {i}");
        }
        assert_eq!(source.read(5999, 20).unwrap().samples, [0., 0.375]);
        assert_eq!(source.read(1999, 2).unwrap().samples, [0., 0.125, 0.25, 0.]);
        assert!(source.read(6000, 2).unwrap().samples.is_empty());
    }

    #[test]
    fn argb_conversion_skips_the_padding_after_each_row() {
        let mut pixels = vec![127; Depth::Eight.world_bytes(1, 2)];
        pixels[0..4].copy_from_slice(&[128, 255, 0, 0]);
        let row = Depth::Eight.row_bytes(1);
        pixels[row..row + 4].copy_from_slice(&[64, 0, 255, 0]);
        assert_eq!(
            rgba(&pixels, 1, AlphaMode::Straight, false),
            [255, 0, 0, 128, 0, 255, 0, 64]
        );
        assert_eq!(
            rgba(&pixels, 1, AlphaMode::Opaque, false),
            [255, 0, 0, 255, 0, 255, 0, 255]
        );
        assert_eq!(
            rgba(&pixels, 1, AlphaMode::Premultiplied, true),
            [255, 0, 0, 127, 0, 255, 0, 191]
        );
    }

    #[test]
    fn shared_argb_matches_media_upload_with_coloured_matte_and_missing_alpha() {
        use bae_gpu::BufferInit as _;

        let Some(ctx) = bae_gpu::testing::shared_context() else {
            return;
        };
        let gpu = MediaGpu::new(ctx.clone());
        let mut pixels = vec![0; Depth::Eight.world_bytes(3, 1)];
        pixels[..12].copy_from_slice(&[0, 76, 80, 95, 128, 45, 93, 87, 255, 7, 9, 20]);
        let src = ctx.device().buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: &pixels,
            usage: wgpu::BufferUsages::STORAGE,
        });
        for (mode, inverted) in [
            (AlphaMode::Straight, false),
            (AlphaMode::Opaque, false),
            (AlphaMode::Premultiplied, false),
            (AlphaMode::Straight, true),
        ] {
            let matte = [19532, 20560, 24415];
            let mut request = FrameRequest::new(0);
            request.matte = Some(matte);
            let cpu = CpuFrame {
                width: 3,
                height: 1,
                format: PixelFormat::Rgba8,
                data: rgba(&pixels, 3, mode, inverted),
                alpha: mode,
                color: Default::default(),
                pixel_aspect: PixelAspect::SQUARE,
            };
            let mut frame = gpu.upload(&cpu, &request).unwrap();
            let reference = gpu.read_back(&frame).unwrap();
            frame.texture = gpu.create_frame_texture(3, 1).unwrap();
            let mut encoder = ctx.device().create_command_encoder(&Default::default());
            FramePasses::get(&ctx).import_movie(
                &ctx,
                &mut encoder,
                &src,
                [3, 1],
                &frame.texture,
                MovieAlpha {
                    mode,
                    inverted,
                    matte,
                },
            );
            ctx.queue().submit([encoder.finish()]);
            let actual = gpu.read_back(&frame).unwrap();
            for x in 0..3 {
                let expected = reference.pixel_f32(x, 0);
                let pixel = actual.pixel_f32(x, 0);
                for c in 0..4 {
                    assert!(
                        (expected[c] - pixel[c]).abs() < 0.001,
                        "{mode:?} {x} {expected:?} {pixel:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn simultaneous_opens_share_two_lanes_per_plugin_file() {
        let pools = Pools::default();
        let first = Path::new("one.aex");
        let second = Path::new("two.aex");
        let lanes: Vec<_> = std::thread::scope(|scope| {
            let all: Vec<_> = (0..20)
                .map(|_| scope.spawn(|| pools.reserve(first, first)))
                .collect();
            all.into_iter().map(|t| t.join().unwrap()).collect()
        });
        let other = pools.reserve(first, second);
        assert!(lanes.iter().all(|l| !Arc::ptr_eq(l, &other)));
        let mut counts = std::collections::HashMap::new();
        for lane in &lanes {
            *counts.entry(Arc::as_ptr(lane)).or_insert(0) += 1;
        }
        assert_eq!(counts.len(), 2);
        assert!(counts.values().all(|&n| n == 10));
        drop(lanes);
        assert_eq!(Arc::strong_count(&pools.reserve(first, first)), 2);
    }

    #[test]
    #[ignore = "needs BAE_AEX_RUNNER and BAE_AEX_TEST_READER"]
    fn twenty_movies_keep_their_own_input_and_release_idle_processes() {
        use bae_media::{DecoderLimits, FrameCache, MediaLibrary};
        use std::time::{Duration, Instant};
        let exe = PathBuf::from(std::env::var_os("BAE_AEX_RUNNER").unwrap());
        let plugin = PathBuf::from(std::env::var_os("BAE_AEX_TEST_READER").unwrap());
        let mut runner = Runner::start_for(&exe, &plugin).unwrap();
        let module = runner.file_formats(&plugin).unwrap().remove(0);
        drop(runner);
        let pools = Pools::default();
        let dir = tempfile::tempdir().unwrap();
        let mut movies = Vec::new();
        let mut pids = std::collections::BTreeSet::new();
        for n in 0..20u8 {
            let path = dir.path().join(format!("{n}.b3f"));
            let mut bytes = *b"BAE3............";
            bytes[4..].copy_from_slice(&[n, 0, 1, 128, n, 1, 2, 64, n, 2, 3, 192]);
            std::fs::write(&path, bytes).unwrap();
            let movie = pools.open(&exe, &plugin, &module, &path).unwrap();
            pids.insert(movie.process(&mut movie.lane.lock()).unwrap().runner.pid());
            movies.push((movie, n));
        }
        for t in [2, 0, 1] {
            for (movie, n) in movies.iter_mut().rev() {
                let frame = movie.decode_cpu(&FrameRequest::new(t)).unwrap();
                assert_eq!(
                    frame.pixel(56, 16),
                    &[*n, t as u8, t as u8 + 1, [128, 64, 192][t as usize]]
                );
            }
        }
        eprintln!("AEIO twenty readers: {pids:?}");
        assert_eq!(pids.len(), 2);
        let gpu = MediaGpu::new(GpuContext::new_headless(Default::default()).unwrap());
        let a = movies[0].0.decode_gpu(&FrameRequest::new(0), &gpu).unwrap();
        let b = movies[2].0.decode_gpu(&FrameRequest::new(2), &gpu).unwrap();
        assert!(Arc::ptr_eq(&movies[0].0.lane, &movies[2].0.lane));
        movies[4].0.decode_cpu(&FrameRequest::new(1)).unwrap();
        drop(movies);
        assert!(
            pools.0.lock()[&plugin]
                .lanes
                .iter()
                .all(|lane| lane.lock().current.is_none())
        );
        for (frame, a) in [(a, 128.), (b, 192.)] {
            let pixel = gpu.read_back(&frame).unwrap().pixel_f32(56, 16);
            assert!((pixel[3] - a / 255.).abs() < 0.001);
        }
        // A probe that never draws must not keep an AEIO process alive.
        publish(&exe, vec![(plugin, module)]);
        let library =
            MediaLibrary::new(MediaFormats::builtin(), Arc::new(FrameCache::new(1 << 20)))
                .with_decoder_limits(DecoderLimits {
                    idle: Duration::from_millis(200),
                    ..Default::default()
                });
        let path = dir.path().join("0.b3f");
        let options = Default::default();
        library.info(&path, &options).unwrap();
        assert_eq!(library.decoder_count(&path, &options), 1);
        let start = Instant::now();
        while library.decoder_count(&path, &options) > 0 && start.elapsed() < Duration::from_secs(5)
        {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(library.decoder_count(&path, &options), 0);
        assert_eq!(library.open_count(), 1);
    }

    #[test]
    #[ignore = "needs BAE_AEX_RUNNER, BAE_AEX_TEST_READER and BAE_AEX_TEST_CRASH_ON_FRAME"]
    fn a_crash_blocks_only_the_responsible_file_until_reload() {
        let exe = PathBuf::from(std::env::var_os("BAE_AEX_RUNNER").unwrap());
        let plugin = PathBuf::from(std::env::var_os("BAE_AEX_TEST_READER").unwrap());
        assert!(std::env::var_os("BAE_AEX_TEST_CRASH_ON_FRAME").is_some());
        let mut runner = Runner::start_for(&exe, &plugin).unwrap();
        let module = runner.file_formats(&plugin).unwrap().remove(0);
        drop(runner);
        publish(&exe, vec![(plugin, module)]);
        let formats = MediaFormats::builtin();
        let dir = tempfile::tempdir().unwrap();
        let path = |n| dir.path().join(format!("shot-{n}.b3f"));
        let open = |n| formats.open(&path(n), &Default::default());
        let mut movies = Vec::new();
        for n in 0..20u8 {
            let mut bytes = *b"BAE3............";
            if n == 0 {
                bytes[4..8].copy_from_slice(b"STOP");
            }
            bytes[8..12].copy_from_slice(&[n, 2, 1, 128]);
            std::fs::write(path(n), bytes).unwrap();
            movies.push(open(n).unwrap());
        }
        let mut bad = movies.remove(0);
        let request = FrameRequest::new(1);
        let error = bad.decode_cpu(&FrameRequest::new(2)).unwrap_err();
        assert!(error.to_string().contains("shot-0.b3f"), "{error}");
        assert_eq!(
            bae_i18n::translation(STOPPED)
                .unwrap()
                .replace("{file}", "shot-0.b3f"),
            "读这个文件的插件停了：shot-0.b3f。要再试，请右键素材选‘重新加载素材’。"
        );
        // Nine inputs on the dead process and ten on the other one.
        let check = |movies: &mut Vec<Box<dyn MediaSource>>| {
            for (i, movie) in movies.iter_mut().enumerate() {
                let frame = movie.decode_cpu(&request).unwrap();
                assert_eq!(frame.pixel(56, 16), &[(i + 1) as u8, 2, 1, 128]);
            }
        };
        check(&mut movies);
        assert!(bad.decode_cpu(&request).is_err());
        drop(bad); // Its old input ID may now belong to a healthy clip.
        check(&mut movies);
        std::fs::write(path(0), b"BAE3............").unwrap();
        assert!(open(0).is_err());
        MediaFormats::retry_readers(&path(1));
        assert!(open(0).is_err());
        MediaFormats::retry_readers(&path(0));
        let fixed = open(0).unwrap().decode_cpu(&request).unwrap();
        assert_eq!(fixed.pixel(56, 16), b"....");
        check(&mut movies);
    }

    #[test]
    #[ignore = "needs BAE_AEX_RUNNER and the installed BAE_AEX_TEST_UNLABELED AlphaMain example"]
    fn untagged_argb_matches_the_script_import_and_respects_ignore() {
        let exe = PathBuf::from(std::env::var_os("BAE_AEX_RUNNER").unwrap());
        let plugin = PathBuf::from(std::env::var_os("BAE_AEX_TEST_UNLABELED").unwrap());
        let mut runner = Runner::start_for(&exe, &plugin).unwrap();
        let module = runner.file_formats(&plugin).unwrap().remove(0);
        drop(runner);
        publish(&exe, vec![(plugin, module)]);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("unlabeled.b3n");
        let mut bytes = *b"BAE3............";
        bytes[4..].copy_from_slice(&[255, 0, 0, 128, 0, 255, 0, 64, 0, 0, 255, 192]);
        std::fs::write(&path, bytes).unwrap();
        let mut source = MediaFormats::builtin()
            .open(&path, &Default::default())
            .unwrap();
        let info = source.info().video.as_ref().unwrap();
        assert!(info.alpha_unlabeled);
        assert_eq!(info.alpha, AlphaMode::Straight);
        let mut request = FrameRequest::new(0);
        let cpu = source.decode_cpu(&request).unwrap();
        assert_eq!(cpu.pixel(56, 16), &[255, 0, 0, 128]);
        let gpu = MediaGpu::new(GpuContext::new_headless(Default::default()).unwrap());
        for mode in [None, Some(AlphaMode::Opaque)] {
            request.alpha_override = mode;
            let frame = source.decode_gpu(&request, &gpu).unwrap();
            let pixels = gpu.read_back(&frame).unwrap();
            for y in 0..33 {
                for x in 0..65 {
                    let pixel = pixels.pixel_f32(x, y).map(|v| (v * 255.).round() as u8);
                    let a = if x < 32 || mode.is_some() { 255 } else { 128 };
                    assert_eq!(pixel, [a, 0, 0, a], "{x},{y} {mode:?}");
                }
            }
        }
    }

    #[test]
    #[ignore = "needs a fresh BAE_EXAMINER folder, BAE_AEX_RUNNER and BAE_AEX_TEST_IMPORT"]
    fn alternate_import_registration_reaches_both_callbacks_over_the_service() {
        let get = |key| PathBuf::from(std::env::var_os(key).unwrap());
        let exe = get("BAE_AEX_RUNNER");
        let plugin = get("BAE_AEX_TEST_IMPORT");
        let dir = get("BAE_EXAMINER");
        let link = dir.join("备选.b3i");
        let still = link.with_extension("b3s");
        std::fs::write(&link, b"BAE3s...........").unwrap();
        std::fs::write(&still, b"BAE3............").unwrap();

        // First compare the recorded rejection and confirm that it leaves
        // both slots available. The next process registers only flag 2.
        let scan = |expected| {
            let mut runner = Runner::start_for(&exe, &plugin).unwrap();
            let modules = runner.file_formats(&plugin).unwrap();
            let importer = modules.iter().find(|f| f.name == "BAE Link").unwrap();
            assert_eq!(importer.import_modes, expected);
            modules
        };
        scan(3);
        let answers = dir.join("answers.tsv");
        let log = std::fs::read_to_string(&answers).unwrap();
        assert!(
            log.contains("AEGP_RegisterImportFlavorImportCallbacks\tsingle bit 1\t3\t"),
            "{log}"
        );
        assert!(
            log.contains("AEGP_RegisterImportFlavorImportCallbacks\tcomposition\t0\t"),
            "{log}"
        );
        std::fs::write(dir.join("measure-import-two"), []).unwrap();
        let modules = scan(1);
        publish(
            &exe,
            modules.into_iter().map(|m| (plugin.clone(), m)).collect(),
        );
        let opened = MediaFormats::builtin()
            .open(&link, &Default::default())
            .unwrap();
        assert_eq!(opened.info().path, still.canonicalize().unwrap());
        let all = std::fs::read_to_string(answers).unwrap();
        let new = &all[log.len()..];
        assert!(
            !new.contains("single bit 1") && !new.contains("\tcomposition\t"),
            "{new}"
        );
        for entry in [
            "AEGP_RegisterImportFlavorImportCallbacks\tsingle bit 2\t0\t",
            "AEGP_FileSequenceImportOptionsFromFIMImportOptions\timport\t0\taction=-1 new=false range=(0, 0, -1, -1)",
            "destination\timport\t0\tfolder=true",
            "AEGP_SetImportedItem\tfootage\t0\t",
        ] {
            assert!(new.contains(entry), "{new}");
        }
    }

    #[test]
    #[ignore = "needs BAE_AEX_RUNNER and the ImportMain example in BAE_AEX_TEST_IMPORT"]
    fn registered_import_runs_verify_then_selects_one_sibling_sequence() {
        let exe = PathBuf::from(std::env::var_os("BAE_AEX_RUNNER").unwrap());
        let plugin = PathBuf::from(std::env::var_os("BAE_AEX_TEST_IMPORT").unwrap());
        let mut runner = Runner::start_for(&exe, &plugin).unwrap();
        let modules = runner.file_formats(&plugin).unwrap();
        assert_eq!(modules.len(), 2);
        let link = modules.iter().find(|f| f.name == "BAE Link").unwrap();
        assert_eq!(link.extensions, ["b3i"]);
        assert_eq!(link.import_modes, 3);
        assert_eq!(link.kinds.len(), 2);
        assert!(kind_match(
            &link.kinds,
            [i32::from_be_bytes(*b"B3L2"), i32::from_be_bytes(*b"BAET")]
        ));
        assert!(!kind_match(&link.kinds, [i32::from_be_bytes(*b"B3L2"), 9]));
        drop(runner);
        publish(
            &exe,
            modules.into_iter().map(|m| (plugin.clone(), m)).collect(),
        );
        let formats = MediaFormats::builtin();
        let dir = tempfile::tempdir().unwrap();
        let link = dir.path().join("图01.b3i");
        for i in 1..=3 {
            let path = dir.path().join(format!("图{i:02}.b3s"));
            std::fs::write(path, b"BAE3............").unwrap();
        }
        let mut opts = bae_media::OpenOptions::sequence(FrameRate::FPS_30);
        opts.sequence_range = Some((2, 3));
        for content in [b"FAIL............", b"BAE3!..........."] {
            std::fs::write(&link, content).unwrap();
            assert!(formats.open(&link, &opts).is_err());
        }
        std::fs::write(&link, b"BAE3............").unwrap();
        let source = formats.open(&link, &opts).unwrap();
        let info = source.info();
        // The importer resolves the sibling to its canonical path, including
        // expanded short names and the extended-length prefix on Windows.
        assert_eq!(
            info.path,
            dir.path().join("图02.b3s").canonicalize().unwrap()
        );
        assert_eq!(info.kind, MediaKind::ImageSequence);
        assert_eq!(info.video.as_ref().unwrap().frame_count, Some(2));
        for (marker, order) in [
            (b's', bae_media::SequenceMode::Single),
            (b'a', bae_media::SequenceMode::Alphabetical),
        ] {
            let mut data = *b"BAE3............";
            data[4] = marker;
            std::fs::write(&link, data).unwrap();
            opts.sequence = order;
            opts.sequence_range = None;
            assert!(formats.open(&link, &opts).is_ok());
        }
        let wide = dir.path().join("Wide3000000001.b3i");
        std::fs::write(&wide, b"BAE3w...........").unwrap();
        for n in 3_000_000_001i64..=3_000_000_003 {
            std::fs::write(dir.path().join(format!("Wide{n}.b3s")), b"BAE3............").unwrap();
        }
        opts.sequence = bae_media::SequenceMode::Sequence;
        opts.sequence_range = Some((3_000_000_002, 3_000_000_003));
        let wide_source = formats.open(&wide, &opts).unwrap();
        assert_eq!(
            wide_source.info().path,
            dir.path()
                .join("Wide3000000002.b3s")
                .canonicalize()
                .unwrap()
        );
        assert_eq!(
            wide_source.info().video.as_ref().unwrap().frame_count,
            Some(2)
        );
    }

    #[test]
    #[ignore = "needs BAE_AEX_RUNNER and the StillMain example in BAE_AEX_TEST_STILL"]
    fn registered_stills_keep_native_sequence_rate_and_read_each_member_at_zero() {
        let exe = PathBuf::from(std::env::var_os("BAE_AEX_RUNNER").unwrap());
        let plugin = PathBuf::from(std::env::var_os("BAE_AEX_TEST_STILL").unwrap());
        let mut runner = Runner::start_for(&exe, &plugin).unwrap();
        let module = runner.file_formats(&plugin).unwrap().remove(0);
        drop(runner);
        publish(&exe, vec![(plugin, module)]);
        let formats = MediaFormats::builtin();
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("still01.b3s");
        let mut bytes = *b"BAE3............";
        bytes[4..8].copy_from_slice(&[255, 0, 0, 128]);
        std::fs::write(&first, bytes).unwrap();
        bytes[4..8].copy_from_slice(&[0, 255, 0, 64]);
        std::fs::write(dir.path().join("still02.b3s"), bytes).unwrap();

        let one = formats.open(&first, &Default::default()).unwrap();
        assert_eq!(one.info().kind, MediaKind::Still);
        assert!(one.info().video.as_ref().unwrap().frame_rate.is_none());
        drop(one);
        let options = bae_media::OpenOptions::sequence(FrameRate::FPS_30);
        let mut seq = formats.open(&first, &options).unwrap();
        let video = seq.info().video.as_ref().unwrap();
        assert_eq!(seq.info().kind, MediaKind::ImageSequence);
        assert_eq!(video.frame_rate, Some(FrameRate::FPS_25));
        assert_eq!(video.frame_count, Some(2));
        for (i, rgba) in [(0, [255, 0, 0, 128]), (1, [0, 255, 0, 64])] {
            let frame = seq.decode_cpu(&FrameRequest::new(i)).unwrap();
            assert_eq!(frame.pixel(56, 16), &rgba);
        }
    }

    #[test]
    #[ignore = "needs BAE_AEX_RUNNER and the installed BAE_AEX_TEST_READER example"]
    fn the_registered_reader_draws_into_the_media_library() {
        let exe = PathBuf::from(std::env::var_os("BAE_AEX_RUNNER").unwrap());
        let plugin = PathBuf::from(std::env::var_os("BAE_AEX_TEST_READER").unwrap());
        let mut runner = Runner::start_for(&exe, &plugin).unwrap();
        let module = runner.file_formats(&plugin).unwrap().remove(0);
        drop(runner);
        let formats = MediaFormats::builtin();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("three.b3f");
        let mut bytes = *b"BAE3............";
        bytes[4..].copy_from_slice(&[255, 0, 0, 128, 0, 255, 0, 64, 0, 0, 255, 192]);
        std::fs::write(&path, bytes).unwrap();
        publish(&exe, vec![(plugin, module)]);
        let mut source = formats.open(&path, &Default::default()).unwrap();
        assert_eq!(source.info().video, video(clip(), "BAE Three", false).ok());
        let cpu = source.decode_cpu(&FrameRequest::new(0)).unwrap();
        assert_eq!(cpu.pixel(56, 16), &[255, 0, 0, 128]);
        let gpu = MediaGpu::new(GpuContext::new_headless(Default::default()).unwrap());
        let blue = source.decode_gpu(&FrameRequest::new(2), &gpu).unwrap();
        let green = source.decode_gpu(&FrameRequest::new(1), &gpu).unwrap();
        assert!(source.decode_cpu(&FrameRequest::new(3)).is_err());
        drop(source);
        for (frame, i, alpha) in [(blue, 2, 192.), (green, 1, 64.)] {
            let pixels = gpu.read_back(&frame).unwrap();
            let right = pixels.pixel_f32(56, 16);
            assert!((right[3] - alpha / 255.).abs() < 0.001);
            assert_eq!(right[i], right[3]);
            assert_eq!(pixels.pixel_f32(8, 16)[i], 1.);
        }
    }
}
