//! Disk preview cache. Reserve part of the frame interval for presentation
//! and other work when deciding whether to save and reuse a render.
//! Reads and writes run on separate workers.
use crate::disk_marks::{Mark, Receipt};
use bae_gpu::{GpuContext, WarmUp, transfer, wgpu};
use bae_prefs::{Preferences, PrefsStore};
use bae_render::{IRect, OutputTarget};
use flate2::{Compression, read::DeflateDecoder, write::DeflateEncoder};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant, SystemTime};

/// Keep 40% of the interval for other work. Use the same strict threshold
/// for storing a render and preferring a stored frame over rendering again.
fn needs_disk(cost: Duration, frame: Duration) -> bool {
    cost.as_nanos() * 5 > frame.as_nanos() * 3
}

/// A stored frame is read instead of rendered when its render time exceeds the
/// expected read time by this factor.
const READ_MARGIN: f64 = 1.25;
const MAGIC: &[u8; 4] = b"BPF2";
const HEADER_LEN: usize = 33;

#[derive(Clone, PartialEq, Eq)]
struct Config {
    dir: PathBuf,
    /// The set Maximum Disk Cache Size, else automatic (a share of the free space).
    limit: Option<u64>,
    enabled: bool,
    preview: bool,
    compressed: bool,
}

impl Config {
    fn new(base: &Path, p: &Preferences) -> Self {
        Self {
            dir: p.preview_cache_dir(base),
            limit: p.explicit_disk_limit_gb().map(|gib| gib << 30),
            enabled: p.bool("disk.enable_disk_cache"),
            preview: p.bool("disk.enable_preview_from_disk_cache"),
            compressed: p.bool("disk.enable_compressed_frames_lossless"),
        }
    }
}

/// What a stored frame's header says.
#[derive(Clone, Copy)]
struct Header {
    w: u32,
    h: u32,
    rect: IRect,
    compressed: bool,
    /// How long the frame took to render (µs).
    cost_us: u32,
}

impl Header {
    fn pixel_bytes(&self) -> u64 {
        u64::from(self.w) * u64::from(self.h) * 4
    }
}

#[derive(Clone, Copy)]
struct Entry {
    date: SystemTime,
    bytes: u64,
    pixel_bytes: u64,
    compressed: bool,
    cost_us: u32,
}

#[derive(Default)]
struct Index {
    limit: u64,
    files: HashMap<u64, Entry>,
    marks: HashMap<u64, Vec<Receipt>>,
    order: BTreeSet<(SystemTime, u64)>,
    bytes: u64,
}
impl Index {
    fn add(&mut self, key: u64, entry: Entry) {
        self.remove(key);
        self.bytes += entry.bytes;
        self.order.insert((entry.date, key));
        self.files.insert(key, entry);
    }
    fn remove(&mut self, key: u64) -> Option<Entry> {
        let entry = self.files.remove(&key)?;
        self.marks.remove(&key);
        self.order.remove(&(entry.date, key));
        self.bytes -= entry.bytes;
        Some(entry)
    }
    /// A read: the frame is trimmed last (least recently used first).
    fn touch(&mut self, key: u64) {
        if let Some(entry) = self.files.get_mut(&key) {
            self.order.remove(&(entry.date, key));
            entry.date = SystemTime::now();
            self.order.insert((entry.date, key));
        }
    }
    fn scan(dir: &Path) -> io::Result<Self> {
        let mut index = Self::default();
        for entry in fs::read_dir(dir)?.flatten() {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("bpf") {
                continue;
            }
            let Some(key) = path
                .file_stem()
                .and_then(|s| s.to_str())
                .filter(|s| s.len() == 16)
                .and_then(|s| u64::from_str_radix(s, 16).ok())
            else {
                continue;
            };
            if !entry.file_type().is_ok_and(|t| t.is_file()) {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            match File::open(&path).and_then(|mut f| read_header(&mut f)) {
                Ok(h) => index.add(
                    key,
                    Entry {
                        date: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                        bytes: meta.len(),
                        pixel_bytes: h.pixel_bytes(),
                        compressed: h.compressed,
                        cost_us: h.cost_us,
                    },
                ),
                // An older format or a damaged frame: rendered again when needed.
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof
                    ) =>
                {
                    let _ = fs::remove_file(&path);
                }
                Err(_) => {}
            }
        }
        Ok(index)
    }
    fn oldest_over(&mut self, limit: u64) -> Option<u64> {
        if self.bytes <= limit {
            return None;
        }
        let &(_, key) = self.order.first()?;
        self.remove(key);
        Some(key)
    }
    fn trim(&mut self, dir: &Path, limit: u64) {
        while let Some(key) = self.oldest_over(limit) {
            let _ = fs::remove_file(file_path(dir, key));
        }
    }
    fn after_write(&self, bytes: u64) -> u64 {
        // Pay down an older, larger automatic cache as new frames arrive.
        self.limit
            .max(self.bytes.saturating_sub(bytes.saturating_mul(2)))
    }
}
fn file_path(dir: &Path, key: u64) -> PathBuf {
    dir.join(format!("{key:016x}.bpf"))
}

/// Seconds per pixel byte, tracked separately for compressed and raw files.
#[derive(Default)]
struct ReadSpeed {
    recent: [Recent; 2],
    samples: u32,
}

#[derive(Default)]
struct Recent {
    window: [f64; 5],
    count: usize,
    last: Option<Instant>,
}

impl ReadSpeed {
    fn prefer_disk(&mut self, entry: Entry, frame: Duration, now: Instant) -> bool {
        let cost = Duration::from_micros(entry.cost_us.into());
        if needs_disk(cost, frame) {
            return true;
        }
        let recent = &mut self.recent[usize::from(entry.compressed)];
        let mut rates = recent.window;
        let n = recent.count.min(rates.len());
        rates[..n].sort_unstable_by(f64::total_cmp);
        let median = rates[n / 2];
        if cost.as_secs_f64() > READ_MARGIN * median * entry.pixel_bytes as f64 {
            return true;
        }
        // Without a new read a bad estimate would exclude every future sample.
        if recent
            .last
            .is_none_or(|t| now.duration_since(t) >= Duration::from_secs(1))
        {
            recent.last = Some(now);
            return true;
        }
        false
    }

    fn measured(&mut self, pixel_bytes: u64, compressed: bool, seconds: f64) {
        let recent = &mut self.recent[usize::from(compressed)];
        recent.window[recent.count % recent.window.len()] = seconds / pixel_bytes.max(1) as f64;
        recent.count += 1;
        recent.last = Some(Instant::now());
        self.samples = self.samples.saturating_add(1);
    }
}

struct State {
    cfg: Config,
    epoch: u64,
    ready: bool,
    index: Option<Index>,
    speed: ReadSpeed,
    saving: HashSet<(u64, u64)>,
    pending_bytes: u64,
    pending_textures: usize,
    /// Tests: every rendered frame counts as slower than it lasts (a test
    /// frame renders faster than 1/999 s on a fast GPU).
    #[cfg(test)]
    slow_renders: bool,
}

pub(crate) enum SaveImage {
    Pixels(Arc<transfer::ImageData>, u64),
    Texture {
        texture: wgpu::Texture,
        _hold: Arc<dyn Send + Sync>,
    },
}

enum Task {
    Refresh,
    Clear(PathBuf),
    Save(PendingSave),
}

/// A frame waiting to be written.
struct PendingSave {
    mark: Option<Mark>,
    epoch: u64,
    key: u64,
    image: SaveImage,
    rect: IRect,
    cost: Arc<OnceLock<Duration>>,
    frame: Duration,
    stopped: u64,
}

// Pixel references share RAM with preview. A GPU-only frame pins its texture.
const MAX_PENDING_SAVES: usize = 4;
impl State {
    fn reserve(&mut self, image: &SaveImage) -> Option<u64> {
        match image {
            SaveImage::Pixels(pixels, ram) => {
                let bytes = pixels.data.len() as u64;
                if bytes == 0 || bytes + self.pending_bytes > (ram / 8).min(512 << 20) {
                    return None;
                }
                self.pending_bytes += bytes;
                Some(bytes)
            }
            SaveImage::Texture { .. } if self.pending_textures < MAX_PENDING_SAVES => {
                self.pending_textures += 1;
                Some(0)
            }
            _ => None,
        }
    }

    fn finish_save(&mut self, id: (u64, u64), bytes: u64) {
        self.saving.remove(&id);
        if bytes == 0 {
            self.pending_textures -= 1;
        } else {
            self.pending_bytes -= bytes;
        }
    }
}

/// Makes the texture a stored frame of this size is uploaded into.
pub(crate) type TargetFn = Box<dyn FnOnce([u32; 2]) -> OutputTarget + Send>;
/// Gets the uploaded frame, or `None` when it has to be rendered after all.
pub(crate) type ReadDone = Box<dyn FnOnce(Option<(OutputTarget, IRect, Vec<u8>)>) + Send>;

struct ReadTask {
    deadline: Duration,
    mark: Mark,
    key: u64,
    target: TargetFn,
    done: ReadDone,
}

pub struct DiskFrames {
    base: PathBuf,
    state: Arc<Mutex<State>>,
    binary_stamp: OnceLock<u64>,
    tx: mpsc::Sender<Task>,
    rx: Mutex<Option<mpsc::Receiver<Task>>>,
    reads: mpsc::Sender<ReadTask>,
    reads_rx: Mutex<Option<mpsc::Receiver<ReadTask>>>,
}
impl DiskFrames {
    /// The configured cache is indexed by the app's background warm-up.
    pub fn new(base: PathBuf, prefs: &PrefsStore) -> Arc<Self> {
        let (tx, tasks) = mpsc::channel();
        let (reads, reads_rx) = mpsc::channel();
        let cache = Arc::new(Self {
            base: base.clone(),
            state: Arc::new(Mutex::new(State {
                cfg: Config::new(&base, &prefs.current()),
                epoch: 0,
                ready: false,
                index: None,
                speed: ReadSpeed::default(),
                saving: HashSet::new(),
                pending_bytes: 0,
                pending_textures: 0,
                #[cfg(test)]
                slow_renders: false,
            })),
            binary_stamp: OnceLock::new(),
            tx,
            rx: Mutex::new(Some(tasks)),
            reads,
            reads_rx: Mutex::new(Some(reads_rx)),
        });
        let weak = Arc::downgrade(&cache);
        prefs.subscribe(move |p| {
            if let Some(c) = weak.upgrade() {
                c.configure(Config::new(&base, p));
            }
        });
        cache
    }
    fn configure(&self, cfg: Config) {
        let mut state = self.state.lock().unwrap();
        let reindex = state.cfg.dir != cfg.dir
            || state.cfg.limit != cfg.limit
            || state.cfg.enabled != cfg.enabled;
        if (reindex || !cfg.preview)
            && let Some(index) = &mut state.index
        {
            index.marks.clear();
        }
        state.cfg = cfg;
        if !reindex {
            return;
        }
        state.epoch += 1;
        state.ready = false;
        drop(state);
        let _ = self.tx.send(Task::Refresh);
    }
    /// Clear only this application's frames in the selected cache directory.
    pub fn clear_folder(&self, prefs: &Preferences) {
        let dir = Config::new(&self.base, prefs).dir;
        let mut state = self.state.lock().unwrap();
        state.epoch += 1;
        state.ready = false;
        if let Some(index) = &mut state.index {
            index.marks.clear();
        }
        let _ = self.tx.send(Task::Clear(dir));
    }
    /// The size of the frames stored in the cache folder (0 while it is being
    /// indexed or when the disk cache is off).
    pub fn stored_bytes(&self) -> u64 {
        let state = self.state.lock().unwrap();
        state.index.as_ref().map_or(0, |i| i.bytes)
    }
    pub(crate) fn binary_stamp(&self) -> u64 {
        self.binary_stamp.get().copied().unwrap_or_default()
    }
    /// Frames are stored and read back (Preview from Disk Cache is on).
    pub(crate) fn enabled(&self) -> bool {
        let state = self.state.lock().unwrap();
        state.ready && state.cfg.preview && state.index.as_ref().is_some_and(|i| i.limit > 0)
    }
    /// Decide once, while planning, so a probe also reaches the reader.
    pub(crate) fn worth_reading(&self, key: u64, frame: Duration) -> bool {
        let mut s = self.state.lock().unwrap();
        s.ready
            && s.cfg.preview
            && s.index
                .as_ref()
                .and_then(|i| i.files.get(&key))
                .copied()
                .is_some_and(|e| s.speed.prefer_disk(e, frame, Instant::now()))
    }
    /// Reads `key` on the reader thread into `target(size)` and hands it to `done`.
    pub(crate) fn read_async(
        &self,
        key: u64,
        mark: Mark,
        deadline: Duration,
        target: TargetFn,
        done: ReadDone,
    ) {
        if let Err(mpsc::SendError(task)) = self.reads.send(ReadTask {
            deadline,
            key,
            mark,
            target,
            done,
        }) {
            (task.done)(None);
        }
    }
    /// Save a frame that leaves too little time for presentation.
    pub(crate) fn save(
        &self,
        key: u64,
        image: SaveImage,
        rect: IRect,
        cost: Arc<OnceLock<Duration>>,
        frame: Duration,
        mark: Option<Mark>,
    ) -> bool {
        let mut state = self.state.lock().unwrap();
        let Some(index) = &state.index else {
            return false;
        };
        #[cfg(test)]
        let cost = if state.slow_renders {
            Arc::new(OnceLock::from(frame * 2))
        } else {
            cost
        };
        let id = (state.epoch, key);
        if !state.ready
            || !state.cfg.preview
            || index.limit == 0
            || cost.get().is_some_and(|&c| !needs_disk(c, frame))
            || index.files.contains_key(&key)
            || state.saving.contains(&id)
        {
            return false;
        }
        let Some(bytes) = state.reserve(&image) else {
            return false;
        };
        state.saving.insert(id);
        let save = PendingSave {
            mark,
            epoch: state.epoch,
            key,
            image,
            rect,
            cost,
            frame,
            stopped: bae_gpu::stopped_submissions(),
        };
        // Account before enqueueing. The writer never needs to catch up for
        // another frame to reach the viewer.
        if self.tx.send(Task::Save(save)).is_err() {
            state.finish_save(id, bytes);
            return false;
        }
        true
    }
}

impl WarmUp for DiskFrames {
    fn name(&self) -> &str {
        "disk preview cache"
    }
    fn priority(&self) -> u8 {
        85
    }
    fn run(&self, gpu: &Arc<GpuContext>) -> Result<(), String> {
        let Some(rx) = self.rx.lock().unwrap().take() else {
            return Ok(());
        };
        let stamp = std::env::current_exe()
            .ok()
            .and_then(|path| fs::metadata(path).ok())
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map_or(0, |t| t.as_nanos() as u64);
        let _ = self.binary_stamp.set(stamp);
        if let Some(reads) = self.reads_rx.lock().unwrap().take() {
            let (state, gpu) = (self.state.clone(), gpu.clone());
            std::thread::Builder::new()
                .name("bae-disk-read".into())
                .spawn(move || {
                    bae_gpu::warm_up::lower_priority();
                    let mut buf = Vec::new();
                    let mut late = 0u8;
                    let helper = OnceLock::new();
                    for task in reads {
                        let task = if late >= 2 {
                            // A rendezvous: never queue urgent frames behind
                            // another read if the first thread can take them.
                            let tx =
                                helper.get_or_init(|| second_reader(state.clone(), gpu.clone()));
                            match tx.try_send(task) {
                                Ok(()) => continue,
                                Err(
                                    mpsc::TrySendError::Full(task)
                                    | mpsc::TrySendError::Disconnected(task),
                                ) => task,
                            }
                        } else {
                            task
                        };
                        let deadline = task.deadline;
                        let start = Instant::now();
                        task.run(&state, &gpu, &mut buf);
                        late = if start.elapsed() > deadline {
                            late.saturating_add(1)
                        } else {
                            0
                        };
                    }
                })
                .map_err(|e| e.to_string())?;
        }
        let (state, gpu) = (self.state.clone(), gpu.clone());
        std::thread::Builder::new()
            .name("bae-disk-preview".into())
            .spawn(move || {
                bae_gpu::warm_up::lower_priority();
                refresh(&state);
                for task in rx {
                    match task {
                        Task::Refresh => refresh(&state),
                        Task::Clear(dir) => {
                            if let Ok(mut index) = Index::scan(&dir) {
                                index.trim(&dir, 0);
                            }
                            refresh(&state);
                        }
                        Task::Save(p) => {
                            let id = (p.epoch, p.key);
                            let bytes = match &p.image {
                                SaveImage::Pixels(image, _) => image.data.len() as u64,
                                SaveImage::Texture { .. } => 0,
                            };
                            // Only the writer waits for an outstanding GPU timer.
                            if (p.cost.get().is_some()
                                || gpu.wait_until(|| p.cost.get().is_some()).is_ok())
                                && p.stopped == bae_gpu::stopped_submissions()
                                && let Some(&cost) = p.cost.get()
                                && needs_disk(cost, p.frame)
                            {
                                let us = u32::try_from(cost.as_nanos().div_ceil(1000))
                                    .unwrap_or(u32::MAX);
                                save_frame(&state, &gpu, p, us);
                            }
                            state.lock().unwrap().finish_save(id, bytes);
                        }
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

impl ReadTask {
    fn run(self, state: &Mutex<State>, gpu: &GpuContext, buf: &mut Vec<u8>) {
        (self.done)(load(
            state,
            gpu,
            self.key,
            Some(self.mark),
            self.target,
            buf,
        ));
    }
}

fn second_reader(state: Arc<Mutex<State>>, gpu: Arc<GpuContext>) -> mpsc::SyncSender<ReadTask> {
    let (tx, rx) = mpsc::sync_channel::<ReadTask>(0);
    // If the thread cannot start, try_send returns the job to the first one.
    let _ = std::thread::Builder::new()
        .name("bae-disk-read-2".into())
        .spawn(move || {
            bae_gpu::warm_up::lower_priority();
            let mut buf = Vec::new();
            for task in rx {
                task.run(&state, &gpu, &mut buf);
            }
        });
    tx
}

/// Reads, inflates and uploads a stored frame, timing it for later decisions.
/// A frame that cannot be read leaves the index, so it is rendered instead.
fn load(
    state: &Mutex<State>,
    gpu: &GpuContext,
    key: u64,
    mark: Option<Mark>,
    target: impl FnOnce([u32; 2]) -> OutputTarget,
    buf: &mut Vec<u8>,
) -> Option<(OutputTarget, IRect, Vec<u8>)> {
    let (path, epoch) = {
        let s = state.lock().unwrap();
        if !s.ready || !s.cfg.preview || !s.index.as_ref()?.files.contains_key(&key) {
            return None;
        }
        (file_path(&s.cfg.dir, key), s.epoch)
    };
    let start = Instant::now();
    let max = gpu.device().limits().max_texture_dimension_2d;
    let result = read_file(&path, max, buf).and_then(|header| {
        let frame = target([header.w, header.h]);
        let tex = frame.view().texture();
        transfer::upload_texture(gpu, tex, transfer::TextureRegion::full(tex), buf)
            .map_err(|e| io::Error::other(e.to_string()))?;
        Ok((frame, header))
    });
    let mut s = state.lock().unwrap();
    let current = s.epoch == epoch;
    match result {
        Ok((frame, header)) => {
            let seconds = start.elapsed().as_secs_f64();
            s.speed
                .measured(header.pixel_bytes(), header.compressed, seconds);
            if current
                && s.ready
                && s.cfg.preview
                && let Some(index) = s.index.as_mut()
            {
                index.touch(key);
                if let Some(mark) = mark
                    && index.files.contains_key(&key)
                {
                    mark.confirm(index.marks.entry(key).or_default());
                }
            }
            Some((frame, header.rect, std::mem::take(buf)))
        }
        Err(e) => {
            if current && let Some(index) = s.index.as_mut() {
                index.remove(key);
            }
            drop(s);
            if matches!(
                e.kind(),
                io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof
            ) {
                let _ = fs::remove_file(&path);
            }
            None
        }
    }
}

fn refresh(state: &Mutex<State>) {
    let (epoch, cfg) = {
        let s = state.lock().unwrap();
        (s.epoch, s.cfg.clone())
    };
    if !cfg.enabled {
        return;
    }
    let mut index = match fs::create_dir_all(&cfg.dir).and_then(|()| Index::scan(&cfg.dir)) {
        Ok(index) => index,
        Err(error) => {
            tracing::warn!(path=%cfg.dir.display(), %error, "preview cache unavailable");
            return;
        }
    };
    // The automatic limit counts the space the cache already takes as free.
    let Some(limit) = cfg.limit.or_else(|| {
        bae_platform::disk::available_bytes(&cfg.dir)
            .map(|free| bae_prefs::automatic_disk_limit_bytes(free.saturating_add(index.bytes)))
    }) else {
        return;
    };
    index.limit = limit;
    // Do not purge an older, larger automatic cache on upgrade.
    if cfg.limit.is_some() {
        index.trim(&cfg.dir, limit);
    }
    let mut s = state.lock().unwrap();
    if s.epoch == epoch {
        s.ready = true;
        let previous = s.index.replace(index);
        drop(s);
        drop(previous);
    }
}

/// Keep the index available to readers while the writer removes old files.
fn trim_live(state: &Mutex<State>, epoch: u64, dir: &Path, limit: u64) {
    loop {
        let key = {
            let mut s = state.lock().unwrap();
            if s.epoch != epoch {
                return;
            }
            s.index.as_mut().and_then(|i| i.oldest_over(limit))
        };
        let Some(key) = key else { return };
        let _ = fs::remove_file(file_path(dir, key));
    }
}

fn save_frame(state: &Mutex<State>, gpu: &GpuContext, p: PendingSave, cost_us: u32) {
    let PendingSave {
        mark,
        epoch,
        key,
        image,
        rect,
        ..
    } = p;
    let (cfg, limit, used) = {
        let s = state.lock().unwrap();
        if s.epoch != epoch {
            return;
        }
        let Some(index) = &s.index else { return };
        (s.cfg.clone(), index.limit, index.bytes)
    };
    let image = match image {
        SaveImage::Pixels(pixels, _) => pixels,
        SaveImage::Texture { texture, _hold } => {
            let stopped = bae_gpu::stopped_submissions();
            let Ok(pixels) = transfer::read_texture(gpu, &texture) else {
                return;
            };
            if stopped != bae_gpu::stopped_submissions() {
                return;
            }
            Arc::new(pixels)
        }
    };
    // Check on the writer thread, just before creating the temporary file.
    // Deflate can expand incompressible data. Allow for blocks and metadata.
    let raw = image.data.len() as u64;
    let required = raw + raw / 16 + (64 << 10);
    let Some(free) = bae_platform::disk::available_bytes(&cfg.dir) else {
        return;
    };
    let deficit = (bae_prefs::DISK_RESERVE + required).saturating_sub(free);
    if deficit > 0 {
        // Skip this save. Recheck the volume before the next one.
        trim_live(state, epoch, &cfg.dir, used.saturating_sub(deficit));
        return;
    }
    let Ok(mut tmp) = tempfile::NamedTempFile::new_in(&cfg.dir) else {
        return;
    };
    let header = Header {
        w: image.width,
        h: image.height,
        rect,
        compressed: cfg.compressed,
        cost_us,
    };
    let Ok(()) = write_file(tmp.as_file_mut(), &header, &image.data) else {
        return;
    };
    let Ok(meta) = tmp.as_file().metadata() else {
        return;
    };
    let bytes = meta.len();
    if bytes > limit {
        return;
    }
    if bae_platform::disk::available_bytes(&cfg.dir).is_none_or(|n| n < bae_prefs::DISK_RESERVE) {
        return;
    }
    let path = file_path(&cfg.dir, key);
    let bytes = match tmp.persist_noclobber(&path) {
        Ok(_) => bytes,
        Err(e) if e.error.kind() == io::ErrorKind::AlreadyExists => {
            let Ok(meta) = fs::metadata(&path) else {
                return;
            };
            meta.len()
        }
        Err(_) => return,
    };
    let mut s = state.lock().unwrap();
    if s.epoch != epoch {
        return;
    }
    let preview = s.cfg.preview;
    let Some(index) = s.index.as_mut() else {
        return;
    };
    index.add(
        key,
        Entry {
            date: SystemTime::now(),
            bytes,
            pixel_bytes: header.pixel_bytes(),
            compressed: header.compressed,
            cost_us,
        },
    );
    if let Some(mark) = mark
        && preview
    {
        mark.confirm(index.marks.entry(key).or_default());
    }
    let target = index.after_write(bytes);
    if index.bytes > target {
        drop(s);
        trim_live(state, epoch, &cfg.dir, target);
    }
}

fn write_file(file: &mut File, header: &Header, data: &[u8]) -> io::Result<()> {
    let mut buf = BufWriter::new(file);
    buf.write_all(MAGIC)?;
    let r = header.rect;
    for field in [
        header.w,
        header.h,
        r.x0 as u32,
        r.y0 as u32,
        r.x1 as u32,
        r.y1 as u32,
    ] {
        buf.write_all(&field.to_le_bytes())?;
    }
    buf.write_all(&[u8::from(header.compressed)])?;
    buf.write_all(&header.cost_us.to_le_bytes())?;
    if header.compressed {
        let mut enc = DeflateEncoder::new(&mut buf, Compression::fast());
        enc.write_all(data)?;
        enc.finish()?;
    } else {
        buf.write_all(data)?;
    }
    buf.flush()
}

fn read_header(r: &mut impl Read) -> io::Result<Header> {
    let mut header = [0_u8; HEADER_LEN];
    r.read_exact(&mut header)?;
    let field = |i: usize| u32::from_le_bytes(header[i..i + 4].try_into().unwrap());
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid preview frame");
    if &header[..4] != MAGIC || header[28] > 1 {
        return Err(invalid());
    }
    let rect = IRect::new(
        field(12) as i32,
        field(16) as i32,
        field(20) as i32,
        field(24) as i32,
    );
    let valid_span =
        |lo: i32, hi: i32| (0..=i64::from(i32::MAX)).contains(&(i64::from(hi) - i64::from(lo)));
    if !valid_span(rect.x0, rect.x1) || !valid_span(rect.y0, rect.y1) {
        return Err(invalid());
    }
    Ok(Header {
        w: field(4),
        h: field(8),
        rect,
        compressed: header[28] == 1,
        cost_us: field(29),
    })
}

/// The frame's header; its pixels end up in `data`.
fn read_file(path: &Path, max_dimension: u32, data: &mut Vec<u8>) -> io::Result<Header> {
    let mut buf = BufReader::new(File::open(path)?);
    let header = read_header(&mut buf)?;
    if header.w == 0 || header.h == 0 || header.w.max(header.h) > max_dimension {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid preview frame",
        ));
    }
    let n = header.pixel_bytes();
    data.clear();
    data.reserve(n as usize);
    if header.compressed {
        DeflateDecoder::new(buf).take(n + 1).read_to_end(data)?;
    } else {
        buf.take(n + 1).read_to_end(data)?;
    }
    if data.len() as u64 != n {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid preview frame",
        ));
    }
    Ok(header)
}

#[cfg(test)]
impl DiskFrames {
    /// Reads `key` on this thread.
    pub(crate) fn read(&self, key: u64, gpu: &GpuContext) -> Option<(OutputTarget, IRect)> {
        let target = |size| OutputTarget::new(gpu.device(), size);
        load(&self.state, gpu, key, None, target, &mut Vec::new())
            .map(|(target, rect, _)| (target, rect))
    }
    /// Every rendered frame counts as slower than it lasts, however fast this
    /// GPU drew it.
    pub(crate) fn assume_slow_renders(&self) {
        self.state.lock().unwrap().slow_renders = true;
    }
    /// How many stored frames were read back.
    pub(crate) fn reads(&self) -> u32 {
        self.state.lock().unwrap().speed.samples
    }
    /// How many frames the index lists, so that a viewer would read them.
    /// A save writes its file first and lists it after (0 meanwhile).
    pub(crate) fn stored(&self) -> usize {
        let state = self.state.lock().unwrap();
        state.index.as_ref().map_or(0, |index| index.files.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_stalled_disk_read_does_not_force_the_rest_of_the_loop_to_render() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = DiskFrames::new(
            tmp.path().to_owned(),
            &PrefsStore::new(Preferences::default()),
        );
        let bytes = 1920 * 1080 * 4;
        let mut index = Index::default();
        for key in 0..440 {
            index.add(
                key,
                Entry {
                    date: SystemTime::UNIX_EPOCH,
                    bytes,
                    pixel_bytes: bytes,
                    compressed: true,
                    cost_us: 80_000,
                },
            );
        }
        let sample = |seconds| {
            cache
                .state
                .lock()
                .unwrap()
                .speed
                .measured(bytes, true, seconds)
        };
        {
            let mut s = cache.state.lock().unwrap();
            s.index = Some(index);
            s.ready = true;
        }
        for _ in 0..5 {
            sample(0.005);
        }
        sample(0.700);
        let mut redraws = 0;
        for key in 0..440 {
            // Only reads can supply the next timing sample.
            if cache.worth_reading(key, FRAME) {
                sample(0.005);
            } else {
                redraws += 1;
            }
        }
        assert_eq!(redraws, 0);
    }

    #[test]
    fn real_time_frames_ignore_one_outlier_and_probe_after_a_slow_spell() {
        let mut speed = ReadSpeed::default();
        let entry = Entry {
            date: SystemTime::UNIX_EPOCH,
            bytes: 16,
            pixel_bytes: 16,
            compressed: true,
            cost_us: 20_000,
        };
        for ms in [5, 6, 5, 7, 700] {
            speed.measured(16, true, ms as f64 / 1000.);
        }
        assert!(speed.prefer_disk(entry, FRAME, Instant::now()));
        for _ in 0..3 {
            speed.measured(16, true, 0.100);
        }
        let now = Instant::now();
        assert!(!speed.prefer_disk(entry, FRAME, now));
        let later = now + Duration::from_secs(1);
        assert!(speed.prefer_disk(entry, FRAME, later));
        assert!(!speed.prefer_disk(entry, FRAME, later));
    }

    #[test]
    fn pending_pixels_share_at_most_an_eighth_of_preview_ram() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = DiskFrames::new(tmp.path().to_owned(), &PrefsStore::default());
        let image = Arc::new(transfer::ImageData {
            width: 1,
            height: 1,
            bytes_per_row: 4,
            data: vec![1, 2, 3, 255],
            format: wgpu::TextureFormat::Rgba8Unorm,
        });
        let mut s = cache.state.lock().unwrap();
        let small = SaveImage::Pixels(image.clone(), 8 * 4 * 5);
        for _ in 0..5 {
            assert_eq!(s.reserve(&small), Some(4));
        }
        assert_eq!(s.reserve(&small), None);
        s.finish_save((0, 0), 4);
        assert_eq!(s.reserve(&small), Some(4));
        s.pending_bytes = 512 << 20;
        assert_eq!(s.reserve(&SaveImage::Pixels(image, 8 << 30)), None);
    }

    #[test]
    fn a_full_write_queue_skips_new_textures_without_blocking_delivery() {
        let Some(gpu) = bae_gpu::testing::shared_context() else {
            return;
        };
        let tmp = tempfile::tempdir().unwrap();
        let mut prefs = Preferences::default();
        prefs.set(bae_prefs::keys::DISK_LIMIT_GB, 1);
        let cache = DiskFrames::new(tmp.path().to_owned(), &PrefsStore::new(prefs));
        refresh(&cache.state);
        let send = |key| {
            let target = OutputTarget::new(gpu.device(), [2, 2]);
            cache.save(
                key,
                SaveImage::Texture {
                    texture: target.view().texture().clone(),
                    _hold: Arc::new(target),
                },
                IRect::from_size(2, 2),
                Arc::new(OnceLock::from(SLOW)),
                FRAME,
                None,
            )
        };
        for key in 0..MAX_PENDING_SAVES as u64 {
            assert!(send(key));
        }
        assert!(!send(1));
        let (sent, received) = mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| sent.send(send(9)).unwrap());
            let early = received.recv_timeout(Duration::from_millis(100));
            cache.run(&gpu).unwrap();
            assert_eq!(early, Ok(false), "must skip the new texture immediately");
        });
        wait(|| (cache.stored() == MAX_PENDING_SAVES).then_some(()));
        assert!(send(9));
        wait(|| (cache.stored() == MAX_PENDING_SAVES + 1).then_some(()));
        assert!(cache.worth_reading(0, FRAME));
    }

    fn wait<T>(mut f: impl FnMut() -> Option<T>) -> T {
        let start = Instant::now();
        loop {
            if let Some(v) = f() {
                return v;
            }
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "disk cache timed out"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    const SLOW: Duration = Duration::from_secs(10);
    const FRAME: Duration = Duration::from_millis(40);

    #[test]
    fn gpu_frames_reopen_losslessly_and_purging_preserves_other_files() {
        let Some(gpu) = bae_gpu::testing::shared_context() else {
            return;
        };
        let tmp = tempfile::tempdir().unwrap();
        let mut prefs = Preferences::default();
        prefs.set(bae_prefs::keys::DISK_LIMIT_GB, 1);
        let store = PrefsStore::new(prefs);
        let setup = || {
            let cache = DiskFrames::new(tmp.path().to_owned(), &store);
            cache.run(&gpu).unwrap();
            wait(|| cache.enabled().then_some(()));
            cache
        };
        let rect = IRect::new(-3, 4, -1, 5);
        let rgba = [17, 42, 63, 73, 255, 29, 1, 255];
        let mut cache = setup();
        let marks =
            crate::disk_marks::Marks::new(bae_model::FrameRate::FPS_25, &egui::Context::default());
        let shown = || {
            let mut list = Vec::new();
            marks.visit(|span| list.push(span.start));
            list
        };
        for (key, comp) in [(1, true), (2, false)] {
            let mut prefs = (*store.current()).clone();
            prefs.set("disk.enable_compressed_frames_lossless", comp);
            store.set(prefs).unwrap();
            wait(|| cache.enabled().then_some(()));
            let target = OutputTarget::new(gpu.device(), [2, 1]);
            let texture = target.view().texture().clone();
            transfer::upload_texture(
                &gpu,
                &texture,
                transfer::TextureRegion::full(&texture),
                &rgba,
            )
            .unwrap();
            gpu.queue().submit([]);
            assert!(cache.save(
                key,
                SaveImage::Texture {
                    texture,
                    _hold: Arc::new(target)
                },
                rect,
                Arc::new(OnceLock::from(SLOW)),
                FRAME,
                Some(marks.frame(bae_model::Time::ZERO))
            ));
            wait(|| cache.read(key, &gpu));
            assert_eq!(shown(), [bae_model::Time::ZERO]);
            drop(cache);
            wait(|| shown().is_empty().then_some(()));
            cache = setup();
            assert!(cache.worth_reading(key, FRAME));
            let (frame, r) = cache.read(key, &gpu).unwrap();
            assert_eq!(r, rect);
            assert_eq!(
                transfer::read_texture(&gpu, frame.view().texture())
                    .unwrap()
                    .data,
                rgba
            );
            let mut stored =
                File::open(file_path(&tmp.path().join("BAE Preview Frames"), key)).unwrap();
            let header = read_header(&mut stored).unwrap();
            assert_eq!((header.compressed, header.cost_us), (comp, 10_000_000));
        }
        let keep = tmp.path().join("BAE Preview Frames").join("keep.txt");
        fs::write(&keep, "keep").unwrap();
        let mut prefs = (*store.current()).clone();
        prefs.set("disk.enable_preview_from_disk_cache", false);
        store.set(prefs.clone()).unwrap();
        assert!(!cache.worth_reading(1, FRAME));
        cache.clear_folder(&prefs);
        wait(|| (!file_path(&tmp.path().join("BAE Preview Frames"), 1).exists()).then_some(()));
        assert_eq!(fs::read_to_string(keep).unwrap(), "keep");
    }

    #[test]
    fn above_sixty_percent_of_frame_time_always_store_and_read() {
        let Some(gpu) = bae_gpu::testing::shared_context() else {
            return;
        };
        let tmp = tempfile::tempdir().unwrap();
        let mut prefs = Preferences::default();
        prefs.set(bae_prefs::keys::DISK_LIMIT_GB, 1);
        let cache = DiskFrames::new(tmp.path().to_owned(), &PrefsStore::new(prefs));
        cache.run(&gpu).unwrap();
        wait(|| cache.enabled().then_some(()));
        let frame = |size| {
            let target = OutputTarget::new(gpu.device(), size);
            (target.view().texture().clone(), Arc::new(target))
        };
        let rect = IRect::new(0, 0, 1, 1);
        // At 25 fps the threshold is exactly 24 ms. Even a very slow
        // disk must not exclude the 30 ms frame.
        let (t, hold) = frame([2, 2]);
        assert!(!cache.save(
            1,
            SaveImage::Texture {
                texture: t,
                _hold: hold
            },
            rect,
            Arc::new(OnceLock::from(Duration::from_millis(24))),
            FRAME,
            None
        ));
        let (t, hold) = frame([2, 2]);
        cache.state.lock().unwrap().speed.measured(16, true, 0.700);
        assert!(cache.save(
            2,
            SaveImage::Texture {
                texture: t,
                _hold: hold
            },
            rect,
            Arc::new(OnceLock::from(Duration::from_millis(30))),
            FRAME,
            None
        ));
        wait(|| (cache.stored() == 1).then_some(()));
        assert!(cache.worth_reading(2, FRAME));
        assert!(!cache.worth_reading(2, Duration::from_millis(100)));
    }

    #[test]
    fn large_automatic_cache_shrinks_gradually_on_writes() {
        let mut index = Index {
            limit: 100 << 30,
            bytes: 130 << 30,
            ..Index::default()
        };
        assert_eq!(index.after_write(8 << 20), (130 << 30) - (16 << 20));
        index.bytes = index.limit + (4 << 20);
        assert_eq!(index.after_write(8 << 20), index.limit);
    }

    #[test]
    fn storage_limit_removes_least_recently_used_frames_first() {
        let dir = tempfile::tempdir().unwrap();
        let mut index = Index::default();
        for n in 1..=3 {
            fs::write(file_path(dir.path(), n), [0; 17]).unwrap();
            index.add(
                n,
                Entry {
                    date: SystemTime::UNIX_EPOCH + Duration::from_secs(n),
                    bytes: 17,
                    pixel_bytes: 4,
                    compressed: false,
                    cost_us: 0,
                },
            );
        }
        index.touch(1);
        index.trim(dir.path(), 34);
        assert!(file_path(dir.path(), 1).exists());
        assert!(!file_path(dir.path(), 2).exists());
    }
    #[test]
    fn read_throughput() {
        let gpu = bae_gpu::testing::shared_context().unwrap();
        let marks =
            crate::disk_marks::Marks::new(bae_model::FrameRate::FPS_60, &egui::Context::default());
        let w = 3840;
        let h = 2160;
        for compressed in [true, false] {
            let tmp = tempfile::tempdir().unwrap();
            let mut prefs = Preferences::default();
            prefs.set(bae_prefs::keys::DISK_LIMIT_GB, 1);
            prefs.set("disk.enable_compressed_frames_lossless", compressed);
            let store = PrefsStore::new(prefs);
            let cache = DiskFrames::new(tmp.path().to_owned(), &store);
            cache.run(&gpu).unwrap();
            wait(|| cache.enabled().then_some(()));
            let rgba: Vec<u8> = (0..w * h)
                .flat_map(|i| [((i / w) % 200) as u8, (i % 256) as u8, 17, 255])
                .collect();
            for key in 0..8 {
                let mut data = rgba.clone();
                data[0] = key as u8;
                let image = Arc::new(transfer::ImageData {
                    width: w,
                    height: h,
                    bytes_per_row: w * 4,
                    data,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                });
                assert!(cache.save(
                    key,
                    SaveImage::Pixels(image, 8 << 30),
                    IRect::from_size(w, h),
                    Arc::new(OnceLock::from(SLOW)),
                    FRAME,
                    None
                ));
            }
            wait(|| (cache.stored() == 8).then_some(()));
            for (name, deadline) in [
                ("single", Duration::MAX),
                ("adaptive", Duration::from_secs_f64(1. / 60.)),
                ("pair", Duration::ZERO),
            ] {
                for round in 1..=3 {
                    let mut threads = std::collections::BTreeMap::new();
                    let (tx, rx) = mpsc::channel();
                    let fetch = |i: u64| {
                        let gpu = gpu.clone();
                        let tx = tx.clone();
                        let key = i % 8;
                        let mark =
                            marks.frame(bae_model::FrameRate::FPS_60.frame_to_time(key as i64));
                        cache.read_async(
                            key,
                            mark,
                            deadline,
                            Box::new(move |size| OutputTarget::new(gpu.device(), size)),
                            Box::new(move |result| {
                                let (_, _, data) = result.unwrap();
                                assert_eq!(data[0], key as u8);
                                tx.send(std::thread::current().name().unwrap().to_string())
                                    .unwrap();
                            }),
                        );
                    };
                    let start = Instant::now();
                    let n = 48_u64;
                    for i in 0..n {
                        if i >= 3 {
                            let name = rx.recv_timeout(Duration::from_secs(8)).unwrap();
                            *threads.entry(name).or_insert(0_u32) += 1;
                            gpu.queue().submit([]);
                        }
                        fetch(i);
                    }
                    for _ in 0..3 {
                        *threads
                            .entry(rx.recv_timeout(Duration::from_secs(8)).unwrap())
                            .or_insert(0_u32) += 1;
                        gpu.queue().submit([]);
                    }
                    let secs = start.elapsed().as_secs_f64();
                    eprintln!(
                        "RATE compression={compressed} mode={name} round={round} n={n} bytes={} mean_ms={:.3} fps={:.3} threads={threads:?}",
                        cache.stored_bytes() / 8,
                        1000. * secs / n as f64,
                        n as f64 / secs
                    );
                }
            }
        }
    }
}
