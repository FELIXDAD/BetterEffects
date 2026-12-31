//! Layer ▸ Scene Edit Detection… (场景编辑检测): AE's dialog (at each
//! detected cut point: Create Layer Markers, Split Layer at Scene Edit, Create
//! Precomps), then a worker decodes the footage of each selected video layer
//! over the part of the layer after the comp start, finds the hard cuts by
//! how much a frame's colours and coarse layout differ from the frame before,
//! and hands the cut times to `layer.apply_scene_edits` (AE's undo step
//! "Apply Detections", one per layer). A progress window with Cancel shows
//! meanwhile, as in AE.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use bae_anim::LayerTiming;
use bae_model::{FrameRate, PrimPath, Stage, Time};
use bae_motion::query;
use bae_ui::dialog::{self, Outcome};
use bae_ui::{PanelContext, tr};
use egui::Id;
use serde_json::json;

use crate::why;

pub(crate) const ACTION: &str = "motion.layer.scene_edit_detection";

const TIME_REMAP: &str = "Scene Edit Detection cannot be used on layers with Time Remapping enabled. Please disable Time Remapping for the selected layers and try again.";
const NO_FRAMES: &str = "Scene Edit Detection could not analyze the layer because there were no frames after the start of the composition.";
const FAILURE: &str = "Scene Edit Detection encountered a failure when analyzing the clip.";

/// AE 26 zh_CN (`$$$/AE/Dialogs/SceneEditDetection/…`,
/// `$$$/AE/SceneEditDetection/Warning/…`,
/// `$$$/AfterEffects/SceneEditDetection/ShotCutDetectionBatchOperation/…`).
pub(crate) const ZH: &[(&str, &str)] = &[
    ("Scene Edit Detection", "场景编辑检测"),
    ("At each detected cut point:", "在每个检测到的剪切点："),
    ("Create Layer Markers", "创建图层标记"),
    ("Split Layer at Scene Edit", "在场景编辑位置拆分图层"),
    ("Create Precomps", "创建预合成"),
    (
        "Analyzing clip for shot boundaries...",
        "正在分析剪辑以获取镜头边界...",
    ),
    (
        TIME_REMAP,
        "场景编辑检测无法用于启用了“时间重映射”的图层。请禁用所选图层的“时间重映射”并重试。",
    ),
    (
        NO_FRAMES,
        "场景编辑检测无法分析图层，因为合成开始后没有帧。",
    ),
    (FAILURE, "“场景编辑检测”在分析剪辑时遇到问题。"),
    // $$$/AE/DialogSceneEditDetection/ApplyDetections/Undo
    ("Apply Detections", "应用检测"),
];

/// One layer to analyse.
#[derive(Clone, Debug)]
struct Clip {
    layer: PrimPath,
    file: PathBuf,
    timing: LayerTiming,
    /// The comp times analysed: the layer after the comp start.
    span: (Time, Time),
}

enum Update {
    Progress { done: usize, total: usize },
    Layer(PrimPath, Vec<Time>),
    End(Result<(), String>),
}

/// The analysis worker: progress and results.
pub struct Job {
    updates: mpsc::Receiver<Update>,
    stop: Arc<AtomicBool>,
    done: usize,
    total: usize,
}

impl std::fmt::Debug for Job {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Job")
            .field("done", &self.done)
            .field("total", &self.total)
            .finish_non_exhaustive()
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

/// The open Scene Edit Detection dialog (its options, then its progress).
#[derive(Clone, Debug)]
pub struct SceneEditDialog {
    clips: Vec<Clip>,
    comp_rate: FrameRate,
    split: bool,
    precomps: bool,
    job: Option<Arc<Mutex<Job>>>,
}

impl SceneEditDialog {
    /// Draws the dialog; `false` when it closed.
    pub(crate) fn ui(&mut self, ctx: &egui::Context, cx: &mut PanelContext<'_>) -> bool {
        if let Some(job) = self.job.clone() {
            return self.progress(ctx, cx, &job);
        }
        let id = Id::new("bae-ui-motion.scene-edit-detection");
        let shown = dialog::window(ctx, id, tr("Scene Edit Detection"), |ui| {
            ui.set_min_width(280.0);
            ui.label(tr("At each detected cut point:"));
            ui.indent(id.with("options"), |ui| {
                bae_ui::widgets::radio_value(
                    ui,
                    &mut self.split,
                    false,
                    tr("Create Layer Markers"),
                );
                bae_ui::widgets::radio_value(
                    ui,
                    &mut self.split,
                    true,
                    tr("Split Layer at Scene Edit"),
                );
                ui.indent(id.with("split"), |ui| {
                    ui.add_enabled_ui(self.split, |ui| {
                        bae_ui::widgets::checkbox(ui, &mut self.precomps, tr("Create Precomps"));
                    });
                });
            });
            ui.add_space(6.0);
            dialog::buttons(ui, true)
        });
        match shown {
            Some(Outcome::Ok) => {
                let job = start(ctx, self.clips.clone(), self.comp_rate);
                self.job = Some(Arc::new(Mutex::new(job)));
                true
            }
            Some(Outcome::Cancel) => false,
            Some(Outcome::None) => true,
            None => !dialog::closed_by_title_bar(ctx, id),
        }
    }

    fn progress(
        &self,
        ctx: &egui::Context,
        cx: &mut PanelContext<'_>,
        job: &Arc<Mutex<Job>>,
    ) -> bool {
        let mut job = job.lock().unwrap();
        loop {
            match job.updates.try_recv() {
                Ok(Update::Progress { done, total }) => (job.done, job.total) = (done, total),
                Ok(Update::Layer(layer, times)) => cx.invoke_with(
                    "layer.apply_scene_edits",
                    json!({
                        "layer": layer,
                        "times": times,
                        "markers": !self.split,
                        "split": self.split,
                        "precomps": self.split && self.precomps,
                        "folder_name": tr("Scene Edit Detection"),
                    }),
                ),
                Ok(Update::End(result)) => {
                    if let Err(message) = result {
                        super::alert(cx, tr("Scene Edit Detection"), message);
                    }
                    return false;
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => return false,
            }
        }
        let id = Id::new("bae-ui-motion.scene-edit-progress");
        let shown = dialog::window(ctx, id, tr("Scene Edit Detection"), |ui| {
            ui.set_min_width(320.0);
            ui.label(tr("Analyzing clip for shot boundaries..."));
            ui.add(egui::ProgressBar::new(
                job.done as f32 / job.total.max(1) as f32,
            ));
            ui.horizontal(|ui| {
                if ui.button(tr("Cancel")).clicked() {
                    Outcome::Cancel
                } else {
                    Outcome::None
                }
            })
            .inner
        });
        if matches!(shown, Some(Outcome::Cancel)) {
            job.stop.store(true, Ordering::Release);
            return false;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
        true
    }
}

/// The selected layers Scene Edit Detection works on: footage layers of
/// movie files with video.
pub(crate) fn video_layers(stage: &Stage, layers: &[PrimPath]) -> Vec<PrimPath> {
    layers
        .iter()
        .filter(|l| {
            query::layer_kind(stage, l).as_deref() == Some("footage")
                && query::source_duration(stage, l).is_some()
                && bae_motion::markers::marker_source(stage, l)
                    .and_then(|s| stage.prim(&s))
                    .is_some_and(|s| {
                        s.value("kind").and_then(|v| v.as_str()) == Some("footage")
                            && s.value("has_video").and_then(|v| v.as_bool()) != Some(false)
                    })
        })
        .cloned()
        .collect()
}

/// Opens the dialog for the selected video layers, or AE's alert when one
/// of them has Time Remapping on or nothing after the comp start.
pub(crate) fn open(cx: &PanelContext<'_>) {
    let session = crate::common::session(cx.resources);
    let Some(info) = crate::common::active_comp(cx.stage, &session) else {
        why::say(cx, ACTION, why::NO_COMP);
        return;
    };
    let layers = video_layers(cx.stage, &session.lock().selected_layers);
    if layers.is_empty() {
        why::say(cx, ACTION, why::NO_VIDEO);
        return;
    }
    let title = tr("Scene Edit Detection");
    if layers
        .iter()
        .any(|l| crate::actions::switch_on(cx.stage, l, "time_remap_enabled"))
    {
        super::alert(cx, title, tr(TIME_REMAP).to_owned());
        return;
    }
    let mut clips = Vec::new();
    for layer in layers {
        let timing = query::layer_timing(cx.stage, &layer);
        let (a, b) = (
            timing.in_point.min(timing.out_point).max(Time::ZERO),
            timing.in_point.max(timing.out_point),
        );
        if b <= a {
            super::alert(cx, title, tr(NO_FRAMES).to_owned());
            return;
        }
        let Some(file) = bae_motion::markers::marker_source(cx.stage, &layer)
            .and_then(|s| crate::import::footage_file(cx.stage, &s))
        else {
            super::alert(cx, title, tr(FAILURE).to_owned());
            return;
        };
        clips.push(Clip {
            layer,
            file,
            timing,
            span: (a, b),
        });
    }
    let dialogs = super::shared(cx.resources);
    let mut d = dialogs.lock();
    if d.open.is_none() {
        d.open = Some(super::Dialog::SceneEdit(Box::new(SceneEditDialog {
            clips,
            comp_rate: info.frame_rate,
            split: false,
            precomps: false,
            job: None,
        })));
    }
}

fn start(ui: &egui::Context, clips: Vec<Clip>, comp_rate: FrameRate) -> Job {
    let (tx, updates) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let job = Job {
        updates,
        stop: stop.clone(),
        done: 0,
        total: 0,
    };
    let ui = ui.clone();
    let spawned = std::thread::Builder::new()
        .name("scene-edit-detection".into())
        .spawn({
            let tx = tx.clone();
            let ui = ui.clone();
            move || {
                let _working = bae_platform::background::Working::begin();
                bae_gpu::warm_up::lower_priority();
                let result = (|| {
                    for clip in &clips {
                        let progress = |done, total| {
                            let _ = tx.send(Update::Progress { done, total });
                            ui.request_repaint();
                        };
                        let Some(cuts) = analyse(clip, comp_rate, &stop, progress)? else {
                            return Ok(());
                        };
                        if !cuts.is_empty() {
                            let _ = tx.send(Update::Layer(clip.layer.clone(), cuts));
                        }
                    }
                    Ok(())
                })();
                let _ = tx.send(Update::End(result));
                ui.request_repaint();
            }
        });
    if spawned.is_err() {
        let _ = tx.send(Update::End(Err(tr(FAILURE).to_owned())));
    }
    job
}

/// The comp times where a new shot starts in `clip`; `None` when stopped.
fn analyse(
    clip: &Clip,
    comp_rate: FrameRate,
    stop: &AtomicBool,
    progress: impl Fn(usize, usize),
) -> Result<Option<Vec<Time>>, String> {
    let failure = || tr(FAILURE).to_owned();
    let mut source = crate::import::formats()
        .open(&clip.file, &bae_media::OpenOptions::default())
        .map_err(|e| {
            tracing::warn!("scene edit detection: {e}");
            failure()
        })?;
    let video = source.info().video.clone().ok_or_else(failure)?;
    let rate = video.frame_rate.ok_or_else(failure)?;
    let count = video.frame_count.map_or(i64::MAX, |n| n as i64);
    let (a, b) = (
        clip.timing.layer_time(clip.span.0),
        clip.timing.layer_time(clip.span.1),
    );
    let (a, b) = (a.min(b), a.max(b));
    let first = source.frame_at(a).max(0);
    let last = source.frame_at(b - Time(1)).min(count - 1);
    if last < first {
        return Err(tr(NO_FRAMES).to_owned());
    }
    let total = (last - first + 1) as usize;
    let mut detector = CutDetector::new();
    let mut cuts = Vec::new();
    let mut record = |index| {
        let t = clip.timing.comp_time(rate.frame_to_time(index));
        cuts.push(snap_up(comp_rate, t));
    };
    for (n, i) in (first..=last).enumerate() {
        if stop.load(Ordering::Acquire) {
            return Ok(None);
        }
        let request = bae_media::FrameRequest {
            downscale: 4,
            ..bae_media::FrameRequest::new(i).straight()
        };
        let frame = source.decode_cpu(&request).map_err(|e| {
            tracing::warn!("scene edit detection: frame {i}: {e}");
            failure()
        })?;
        let sig = Signature::of(frame.width, frame.height, |x, y| frame.pixel_f32(x, y));
        if let Some(index) = detector.push(i, sig) {
            record(index);
        }
        if n % 8 == 0 || n + 1 == total {
            progress(n + 1, total);
        }
    }
    if let Some(index) = detector.finish() {
        record(index);
    }
    Ok(Some(cuts))
}

/// The start of the first comp frame at or after `t` (where the new shot
/// first shows).
fn snap_up(rate: FrameRate, t: Time) -> Time {
    let f = rate.time_to_frame(t);
    let start = rate.frame_to_time(f);
    if start < t {
        rate.frame_to_time(f + 1)
    } else {
        start
    }
}

const BINS: usize = 4;
const GRID: usize = 8;
const DETAIL: usize = 2 * GRID;

/// What a frame looks like, coarsely: its colour histogram (4 bins per
/// channel), mean RGB on an 8×8 grid and brightness on a finer grid.
#[derive(Clone, Debug, PartialEq)]
struct Signature {
    histogram: [f32; BINS * BINS * BINS],
    cells: [[f32; 3]; GRID * GRID],
    light: [f32; DETAIL * DETAIL],
}

impl Signature {
    /// Samples a 48×48 grid of `pixel` (straight RGBA, 0–1).
    fn of(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [f32; 4]) -> Signature {
        const STEPS: u64 = 48;
        let mut histogram = [0.0; BINS * BINS * BINS];
        let mut cells = [[0.0f32; 3]; GRID * GRID];
        let mut counts = [0u32; GRID * GRID];
        let mut light = [0.0; DETAIL * DETAIL];
        let (sx, sy) = (STEPS.min(u64::from(width)), STEPS.min(u64::from(height)));
        // Share a sample between adjacent bins: a one-level change across
        // a bin boundary must not move an entire flat frame into a new bin.
        let weights = |v: f32| {
            let x = v.clamp(0.0, 1.0) * (BINS - 1) as f32;
            let lo = (x as u32).min(BINS as u32 - 2) as usize;
            let f = x - lo as f32;
            (lo, [1.0 - f, f])
        };
        for j in 0..sy {
            let y = ((2 * j + 1) * u64::from(height) / (2 * sy)) as u32;
            for i in 0..sx {
                let x = ((2 * i + 1) * u64::from(width) / (2 * sx)) as u32;
                let p = pixel(x, y);
                let [(r, red), (g, green), (b, blue)] = [p[0], p[1], p[2]].map(weights);
                // All eight neighbours share one base address. The two
                // blue bins in each pair are contiguous.
                let base = (r * BINS + g) * BINS + b;
                for (dr, wr) in red.into_iter().enumerate() {
                    for (dg, wg) in green.into_iter().enumerate() {
                        let offset = base + (dr * BINS + dg) * BINS;
                        let weight = wr * wg;
                        histogram[offset] += weight * blue[0];
                        histogram[offset + 1] += weight * blue[1];
                    }
                }
                let cell = (j * GRID as u64 / sy) as usize * GRID + (i * GRID as u64 / sx) as usize;
                let detail =
                    (j * DETAIL as u64 / sy) as usize * DETAIL + (i * DETAIL as u64 / sx) as usize;
                for c in 0..3 {
                    let value = p[c].clamp(0.0, 1.0);
                    cells[cell][c] += value;
                    light[detail] += value;
                }
                counts[cell] += 1;
            }
        }
        let samples = (sx * sy).max(1) as f32;
        histogram.iter_mut().for_each(|h| *h /= samples);
        for (cell, n) in cells.iter_mut().zip(counts) {
            cell.iter_mut().for_each(|c| *c /= n.max(1) as f32);
        }
        // Uneven or empty cells on small inputs would introduce false edges.
        if sx != STEPS || sy != STEPS {
            light.fill(0.0);
        }
        Signature {
            histogram,
            cells,
            light,
        }
    }

    /// How different two frames look: 0 (the same) to 1.
    fn distance(&self, other: &Signature) -> f32 {
        let histogram = 0.5
            * self
                .histogram
                .iter()
                .zip(&other.histogram)
                .map(|(a, b)| (a - b).abs())
                .sum::<f32>();
        let layout = self
            .cells
            .iter()
            .zip(&other.cells)
            .map(|(a, b)| (0..3).map(|c| (a[c] - b[c]).abs()).fold(0.0, f32::max))
            .sum::<f32>()
            / (GRID * GRID) as f32;
        0.5 * (histogram + layout)
    }

    fn mean(&self) -> [f32; 3] {
        [0, 1, 2].map(|c| self.cells.iter().map(|v| v[c]).sum::<f32>() / self.cells.len() as f32)
    }

    /// A coloured light can change the histogram while preserving the
    /// directions of local brightness gradients. Compare both axes.
    fn same_edges(&self, other: &Self) -> bool {
        let (mut aa, mut ab, mut bb) = (0.0, 0.0, 0.0);
        let mut edge = |i: usize, j: usize| {
            let a = self.light[i] - self.light[j];
            let b = other.light[i] - other.light[j];
            aa += a * a;
            ab += a * b;
            bb += b * b;
        };
        for i in 0..self.light.len() {
            if i % DETAIL != 0 {
                edge(i, i - 1);
            }
            if i >= DETAIL {
                edge(i, i - DETAIL);
            }
        }
        aa.min(bb) > 1e-6 && ab > 0.7 * (aa * bb).sqrt()
    }

    // A fine cell sums nine RGB samples. Small frames have no fine grid.
    const LIGHT_SCALE: f32 = 3.0 * (48 / DETAIL).pow(2) as f32;

    /// A local flash leaves the rest of the image intact. With a global
    /// exposure pulse, the clipped highlights instead coincide with the
    /// brighter parts of the original image. Test both before treating
    /// the loss of contrast as a change of shot.
    fn clipped_flash(&self, other: &Self) -> bool {
        let (mut clipped, mut stable, mut darker) = (0, 0, 0);
        let (mut highlights, mut shadows) = (0.0, 0.0);
        for (&bright, &original) in self.light.iter().zip(&other.light) {
            if bright >= 0.98 * Self::LIGHT_SCALE {
                clipped += 1;
                highlights += original;
            } else {
                shadows += original;
                stable += usize::from((bright - original).abs() < 0.05 * Self::LIGHT_SCALE);
                darker += usize::from(bright + 0.05 * Self::LIGHT_SCALE < original);
            }
        }
        let n = self.light.len();
        let visible = n - clipped;
        clipped >= n / 8
            && clipped
                > other
                    .light
                    .iter()
                    .filter(|&&v| v >= 0.98 * Self::LIGHT_SCALE)
                    .count()
                    + n / 10
            && visible >= n / 32
            && (stable * 3 >= visible * 2
                || (darker <= n / 32
                    && highlights / clipped as f32
                        > shadows / visible as f32 + 0.10 * Self::LIGHT_SCALE))
    }

    /// A title on black can occupy too little of the image to move the
    /// global histogram. Require actual detail on one side and black on
    /// the other, so a uniform brightness step is still ignored.
    fn title_to_black(&self, other: &Self) -> bool {
        other.light.iter().all(|&v| v < 0.02 * Self::LIGHT_SCALE)
            && self
                .light
                .iter()
                .filter(|&&v| v > 0.10 * Self::LIGHT_SCALE)
                .count()
                >= 4
            && self
                .light
                .iter()
                .filter(|&&v| v < 0.02 * Self::LIGHT_SCALE)
                .count()
                >= 3 * self.light.len() / 4
    }

    /// Distinguish a change of picture from a change of light. Compare
    /// spatial correlation after removing each frame's mean colour, so
    /// two different shots can still be distinguished in low light.
    fn layout(&self, other: &Self) -> Layout {
        let (left, right) = (self.mean(), other.mean());
        let (mut aa, mut ab, mut bb) = (0.0, 0.0, 0.0);
        let (mut masked, mut visible, mut stable) = (0, 0, 0);
        for (a, b) in self.cells.iter().zip(&other.cells) {
            let mut delta = 0.0_f32;
            for c in 0..3 {
                let x = a[c] - left[c];
                let y = b[c] - right[c];
                aa += x * x;
                ab += x * y;
                bb += y * y;
                delta = delta.max((a[c] - b[c]).abs());
            }
            // A dark occluder can move the whole histogram while leaving
            // the visible part of the same picture nearly unchanged.
            let black = |v: &[f32; 3]| v.iter().all(|&c| c < 0.035);
            match (black(a), black(b)) {
                (false, false) => {
                    visible += 1;
                    // A fixed tolerance can hide an entire cut in shadows.
                    let peak = a.iter().chain(b).copied().fold(0.0, f32::max);
                    stable += usize::from(delta < (0.15 * peak).clamp(0.012, 0.05));
                }
                (true, true) => {}
                _ => masked += 1,
            }
        }
        let n = self.cells.len();
        if (masked >= n / 4 && stable >= n / 8 && stable * 3 >= visible)
            || (aa.min(bb) > 1e-6 && ab > 0.9 * (aa * bb).sqrt())
        {
            return Layout::Same;
        }
        // Scale the contrast floor down for dark shots, but do not let
        // small fluctuations in near-black frames count as detail.
        let flat = |energy: f32, mean: [f32; 3]| {
            let brightness = mean.iter().sum::<f32>() / 3.0;
            let floor = (brightness / 8.0).clamp(0.015, 0.04);
            energy < (3 * n) as f32 * floor * floor
        };
        if flat(aa, left) || flat(bb, right) {
            return Layout::Flat;
        }
        let tint = [0, 1, 2].map(|i| left[i] - right[i]);
        let spread = tint.into_iter().fold(f32::NEG_INFINITY, f32::max)
            - tint.into_iter().fold(f32::INFINITY, f32::min);
        if spread > 0.10 && self.same_edges(other) {
            return Layout::Relit;
        }
        Layout::Different
    }

    fn is_white(&self) -> bool {
        self.cells.iter().flatten().all(|&v| v >= 0.95)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Layout {
    Same,
    Relit,
    Flat,
    Different,
}

/// Finds hard cuts in a run of frames: a frame that differs from the one
/// before by far more than the recent frames differed from each other.
struct CutDetector {
    previous: Option<Signature>,
    recent: VecDeque<f32>,
    last_change: f32,
    pending: Option<Candidate>,
    white_start: Option<i64>,
    visible_run: usize,
    last_white_length: i64,
}

struct Candidate {
    index: i64,
    before: Signature,
    change: f32,
    layout: Layout,
    needs_settle: bool,
}

impl CutDetector {
    const STRONG: f32 = 0.25;
    const SUBTLE: f32 = 0.035;
    /// How many recent changes the motion level is taken from.
    const RECENT: usize = 10;

    fn new() -> Self {
        CutDetector {
            previous: None,
            recent: VecDeque::new(),
            last_change: 0.0,
            pending: None,
            white_start: None,
            visible_run: 0,
            last_white_length: 0,
        }
    }

    /// Compare successive visible pictures across a white flash. During
    /// rapid strobes only one frame per cycle may carry picture information.
    fn push(&mut self, index: i64, frame: Signature) -> Option<i64> {
        if frame.is_white()
            && let Some(previous) = &self.previous
            && (self.white_start.is_some() || previous.distance(&frame) >= Self::STRONG)
        {
            // A clip can start mid-strobe, with white on both sides
            // of its first visible picture.
            if self
                .pending
                .as_ref()
                .is_some_and(|cut| cut.before.is_white())
            {
                self.pending = None;
                self.visible_run = 1;
                self.last_change = 0.0;
            }
            let start = *self.white_start.get_or_insert(index);
            let length = index - start + 1;
            // Keep a sustained white shot, including its original start.
            // Allow one more white frame in a burst of flashes.
            let threshold = if self.visible_run < 2 || self.recent_flash() {
                4
            } else {
                3
            };
            if length != threshold {
                return None;
            }
            self.pending = None;
            self.recent.clear();
            self.last_change = 0.0;
            return self.previous.replace(frame).map(|_| start);
        }
        let white_start = self.white_start.take();
        if let Some(start) = white_start {
            self.visible_run = 0;
            // An isolated three-frame white shot is a cut, but remember
            // its length in case it was the first pulse in a sequence.
            self.last_white_length = index - start;
        }
        let after_white = white_start.is_some();
        self.visible_run += 1;
        let previous = self.previous.replace(frame)?;
        let current = self.previous.as_ref().expect("just set");
        let d = previous.distance(current);
        let mut last = std::mem::replace(&mut self.last_change, d);
        if let Some(cut) = self.pending.take() {
            // A spike at the end of fast motion must settle. It cannot
            // by itself start a chain of single-frame inserts.
            if cut.needs_settle {
                if d < cut.change / 10.0 && cut.before.distance(current) >= cut.change * 0.75 {
                    return Some(cut.index);
                }
                Self::remember(&mut self.recent, cut.change);
            } else if d < cut.change * 0.5
                && cut.change >= 0.10
                && (cut.before.clipped_flash(&previous) || previous.clipped_flash(&cut.before))
            {
                // Ignore the exposure step, but still consider the current
                // frame: a real cut can immediately follow the pulse.
                last = 0.0;
            } else {
                let strong = cut.change >= Self::STRONG;
                if cut.before.distance(current) < 0.5 * cut.change.min(Self::STRONG)
                    || (d >= Self::SUBTLE
                        && matches!(cut.before.layout(current), Layout::Same | Layout::Relit))
                {
                    self.last_change = 0.0;
                    return None;
                }
                // A single detailed image between two different shots can
                // have two real edges. Confirm the exit on the next frame.
                if cut.layout == Layout::Different
                    && !after_white
                    && cut.change >= 0.10
                    && d >= 0.10
                    && previous.layout(current) == Layout::Different
                {
                    self.pending = Some(Candidate {
                        index,
                        before: previous,
                        change: d,
                        layout: Layout::Different,
                        needs_settle: false,
                    });
                    return Some(cut.index);
                }
                // Comparing non-consecutive frames amplifies ordinary motion.
                if (strong && (!after_white || cut.change >= 1.5 * d))
                    || cut.change >= 3.0 * d + 0.01
                {
                    return Some(cut.index);
                }
            }
            // A small change can lead straight into a large cut. Evaluate
            // the current edge too when the small one was not confirmed.
        }
        let motion = if self.recent.is_empty() {
            0.0
        } else {
            self.recent.iter().sum::<f32>() / self.recent.len() as f32
        };
        // A jump cut can end a burst of movement in the same framing.
        // Let the next frame confirm a spike above the recent motion
        // level even if the immediately preceding frame was also moving.
        let spike = d >= Self::SUBTLE && d >= 2.5 * motion + 0.01;
        let title = d >= 3.0 * motion + 0.01
            && (previous.title_to_black(current) || current.title_to_black(&previous));
        if spike || title {
            let layout = if title {
                Layout::Different
            } else {
                previous.layout(current)
            };
            if layout == Layout::Relit {
                // A colour pulse isn't camera motion. Let the next visible
                // cut compete with the motion before the pulse.
                self.last_change = 0.0;
                return None;
            }
            if (layout == Layout::Different && (d >= 0.10 || d >= 3.0 * last + 0.01))
                || (d >= Self::STRONG && layout == Layout::Flat)
            {
                self.pending = Some(Candidate {
                    index,
                    before: previous,
                    change: d,
                    layout,
                    needs_settle: d < Self::STRONG && d < 3.0 * last + 0.01,
                });
                return None;
            }
        }
        Self::remember(&mut self.recent, d);
        None
    }

    fn remember(recent: &mut VecDeque<f32>, d: f32) {
        if recent.len() == Self::RECENT {
            recent.pop_front();
        }
        recent.push_back(d.min(Self::STRONG));
    }

    fn recent_flash(&self) -> bool {
        (1..=3).contains(&self.last_white_length) && self.visible_run <= Self::RECENT
    }

    /// A subtle change needs a following frame to establish persistence.
    fn finish(self) -> Option<i64> {
        if let Some(start) = self.white_start
            && !self.recent_flash()
            && self.previous.as_ref().is_some_and(|f| !f.is_white())
        {
            return Some(start);
        }
        self.pending
            .filter(|cut| cut.change >= Self::STRONG)
            .map(|cut| cut.index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame of shot `shot` at `t` (moving slowly): shots differ in colour
    /// and layout, motion within a shot is small.
    fn frame(shot: u32, t: f32) -> Signature {
        let base = [
            [0.8, 0.2, 0.1],
            [0.1, 0.5, 0.9],
            [0.3, 0.3, 0.3],
            [0.9, 0.9, 0.2],
        ];
        let c = base[shot as usize % base.len()];
        Signature::of(64, 36, |x, y| {
            let g = (x as f32 / 64.0 + t * 0.01) % 1.0;
            let v = (y as f32 / 36.0) * 0.3;
            [
                c[0] * (0.7 + 0.3 * g),
                c[1] + v * 0.2,
                c[2] * (1.0 - v),
                1.0,
            ]
        })
    }

    fn detect(frames: impl Iterator<Item = Signature>) -> Vec<i64> {
        let mut detector = CutDetector::new();
        let mut cuts: Vec<_> = frames
            .enumerate()
            .filter_map(|(i, frame)| detector.push(i as i64, frame))
            .collect();
        cuts.extend(detector.finish());
        cuts
    }

    fn grey(levels: &[u8]) -> Vec<i64> {
        detect(levels.iter().map(|&level| {
            let v = f32::from(level) / 255.0;
            Signature::of(64, 36, |_, _| [v, v, v, 1.0])
        }))
    }

    #[test]
    fn scene_edits_ignore_flashes_and_small_changes_across_bin_boundaries() {
        assert!(grey(&[32, 32, 32, 32, 255, 32, 32, 32, 32, 32]).is_empty());
        assert!(grey(&[32, 32, 255, 255, 32, 32]).is_empty());
        assert_eq!(grey(&[32, 32, 255, 255, 161, 161]), [4]);
        assert_eq!(grey(&[32, 32, 255, 161, 161]), [3]);
        assert_eq!(grey(&[32, 32, 255, 255, 255, 32, 32]), [2, 5]);
        assert!(grey(&[63, 63, 63, 63, 64, 64, 64, 64, 64, 64]).is_empty());
        assert!(grey(&(0..=255).collect::<Vec<_>>()).is_empty());
        assert!(detect((0..14).map(|i| frame(u32::from(i == 6), i as f32))).is_empty());
    }

    #[test]
    fn scene_edits_follow_visible_frames_through_repeated_flashes() {
        for white in 1..=3 {
            let mut levels = Vec::new();
            for value in [32, 32, 32, 161, 161, 161] {
                levels.push(value);
                levels.extend(std::iter::repeat_n(255, white));
            }
            assert_eq!(grey(&levels), [(3 * (white + 1)) as i64]);
        }
        assert_eq!(grey(&[32, 32, 255, 255, 255, 255, 161, 161]), [2, 6]);
        assert_eq!(grey(&[32, 32, 255]), [2]);
        assert_eq!(grey(&[255, 255, 32, 32]), [2]);
        assert!(grey(&[255, 255, 32, 255, 255, 32, 255, 255]).is_empty());
        // The first three-frame white shot is indistinguishable from
        // an edit until a second pulse arrives. Do not repeat the split.
        let repeated = [32, 32, 255, 255, 255].repeat(8);
        assert_eq!(grey(&repeated), [2, 5]);
        assert!(grey(&(0..=255).rev().collect::<Vec<_>>()).is_empty());
        assert!(grey(&[255, 255, 255, 255, 255]).is_empty());
    }

    #[test]
    fn scene_edits_keep_shadow_cuts_and_ignore_coloured_lights() {
        // Dark areas trade places, while the rest of the image changes
        // by less than the old absolute occlusion tolerance.
        let shadow = |second: bool| {
            Signature::of(48, 48, |x, _| {
                let v = if second {
                    [0.16, 0.0, 0.09, 0.04]
                } else {
                    [0.0, 0.16, 0.05, 0.08]
                }[(x / 12) as usize];
                [v, v, v, 1.0]
            })
        };
        assert_eq!(
            detect([false, false, true, true].into_iter().map(shadow)),
            [2]
        );
        let lit = |blue: bool, horizontal: bool| {
            Signature::of(48, 48, |x, y| {
                let v = if (if horizontal { y } else { x }) < 24 {
                    0.8
                } else {
                    0.2
                };
                if blue {
                    [0.0, 0.0, v, 1.0]
                } else {
                    [v, 0.0, 0.0, 1.0]
                }
            })
        };
        assert_eq!(detect((0..24).map(|i| lit(i % 6 < 3, i >= 12))), [12]);
    }

    #[test]
    fn scene_edits_confirm_subtle_layout_changes_with_the_same_histogram() {
        let split = |flip: bool| {
            Signature::of(48, 48, |x, _| {
                let v = if (x < 24) ^ flip { 0.35 } else { 0.55 };
                [v, v, v, 1.0]
            })
        };
        let a = split(false);
        let b = split(true);
        assert!(a.distance(&b) < CutDetector::STRONG);
        let run = |frames: &[&Signature]| detect(frames.iter().copied().cloned());
        assert_eq!(run(&[&a, &a, &b, &b, &a, &a]), [2, 4]);
        assert!(run(&[&a, &a, &b, &a, &a]).is_empty());
        assert!(run(&[&a, &a, &b]).is_empty());
        let white = Signature::of(48, 48, |_, _| [1.0; 4]);
        assert_eq!(run(&[&a, &a, &b, &white, &white]), [3]);
        assert!(grey(&[80, 80, 96, 96, 96]).is_empty());
    }

    #[test]
    fn scene_edits_distinguish_inserted_frames_from_lighting_and_occlusion() {
        let pattern = |axis: u32, gain: f32, mask: bool| {
            Signature::of(48, 48, |x, y| {
                let bright = match axis {
                    0 => x < 24,
                    1 => y < 24,
                    _ => (x < 24) ^ (y < 24),
                };
                let v = if mask && (12..36).contains(&x) {
                    0.0
                } else if bright {
                    gain * 0.8
                } else {
                    gain * 0.2
                };
                [v, v, v, 1.0]
            })
        };
        let a = pattern(0, 1.0, false);
        let b = pattern(1, 1.0, false);
        let c = pattern(2, 1.0, false);
        let dark = pattern(0, 0.25, false);
        let masked = pattern(0, 1.0, true);
        let run = |frames: &[&Signature]| detect(frames.iter().copied().cloned());
        assert_eq!(run(&[&a, &a, &b, &c, &c]), [2, 3]);
        assert!(run(&[&a, &a, &masked, &masked, &a, &a]).is_empty());
        assert!(run(&[&a, &a, &dark, &dark, &a, &a]).is_empty());
        assert!(run(&[&a, &a, &b, &dark, &dark]).is_empty());
        let other = pattern(1, 0.25, false);
        assert_eq!(run(&[&dark, &dark, &other, &other]), [2]);
    }

    #[test]
    fn scene_edits_keep_sparse_titles_but_ignore_a_single_frame_blink() {
        let title = |on: bool| {
            Signature::of(48, 48, |x, y| {
                let v = if on && (12..36).contains(&x) && (21..24).contains(&y) {
                    0.18
                } else {
                    0.0
                };
                [v, v, v, 1.0]
            })
        };
        let a = title(true);
        let b = title(false);
        assert!(a.distance(&b) < CutDetector::SUBTLE);
        let run = |frames: &[&Signature]| detect(frames.iter().copied().cloned());
        assert_eq!(run(&[&a, &a, &b, &b, &a, &a]), [2, 4]);
        assert!(run(&[&a, &a, &b, &a, &a]).is_empty());
        assert!(grey(&[0, 0, 5, 5, 0, 0]).is_empty());
    }

    #[test]
    fn scene_edits_check_the_frame_after_fast_motion() {
        let shot = |split: u32, flip: bool| {
            Signature::of(48, 48, |x, _| {
                let v = if (x < split) ^ flip { 0.35 } else { 0.65 };
                [v, v, v, 1.0]
            })
        };
        let a = shot(24, false);
        let b = shot(30, false);
        let c = shot(24, true);
        assert!(b.distance(&c) < CutDetector::STRONG);
        assert!(b.distance(&c) < 3.0 * a.distance(&b) + 0.01);
        let run =
            |end: &Signature| detect(std::iter::repeat_n(&a, 10).chain([&b, &c, end]).cloned());
        assert_eq!(run(&c), [11]);
        assert!(run(&b).is_empty());
    }

    #[test]
    fn scene_edits_ignore_clipped_exposure_and_keep_the_next_cut() {
        let picture = |gain: f32, horizontal: bool| {
            Signature::of(48, 48, |x, y| {
                let p = if horizontal { y } else { x };
                let v = ([0.1_f32, 0.4, 0.6, 0.8][(p / 12) as usize] * gain).min(1.0);
                [v, v, v, 1.0]
            })
        };
        let a = picture(1.0, false);
        let b = picture(3.0, false);
        let c = picture(1.0, true);
        let run = |frames: &[&Signature]| detect(frames.iter().copied().cloned());
        assert!(run(&[&a, &a, &b, &b, &a, &a]).is_empty());
        assert_eq!(run(&[&a, &a, &b, &b, &a, &c, &c]), [5]);
        assert_eq!(run(&[&a, &a, &c, &c]), [2]);
    }

    #[test]
    fn scene_edits_keep_short_shots_and_the_last_frame() {
        assert_eq!(
            grey(&[32, 32, 32, 32, 216, 216, 111, 111, 111, 111]),
            [4, 6]
        );
        assert_eq!(grey(&[32, 32, 32, 32, 255, 32, 161, 161, 161, 161]), [6]);
        assert_eq!(grey(&[32, 32, 32, 32, 216, 216, 216, 216, 216, 216]), [4]);
        assert_eq!(grey(&[32, 32, 216]), [2]);
        assert!(grey(&[32]).is_empty());
        assert!(grey(&[]).is_empty());
    }

    #[test]
    fn movie_flash_and_short_shot_land_on_the_first_visible_comp_frame() {
        use bae_media::{
            AlphaMode, ColorInfo, CpuFrame, EncodeSettings, MediaEncoders, PixelAspect,
            PixelFormat, VideoCodec,
        };

        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("cuts.mp4");
        let rate = FrameRate::FPS_24;
        let comp = FrameRate::FPS_30;
        let settings = EncodeSettings::new(&file, VideoCodec::H264, 160, 96, rate);
        let mut writer = MediaEncoders::builtin().create(&settings).unwrap();
        for v in [
            32, 32, 32, 32, 255, 32, 216, 216, 111, 111, 111, 111, 220, 220, 220, 220,
        ] {
            writer
                .push_frame_owned(CpuFrame {
                    width: 160,
                    height: 96,
                    format: PixelFormat::Bgra8,
                    data: [v, v, v, 255].repeat(160 * 96),
                    alpha: AlphaMode::Opaque,
                    color: ColorInfo::srgb(),
                    pixel_aspect: PixelAspect::SQUARE,
                })
                .unwrap();
        }
        writer.finish().unwrap();
        let clip = Clip {
            layer: PrimPath::new("/clip").unwrap(),
            file,
            timing: LayerTiming::default(),
            span: (rate.frame_to_time(2), rate.frame_to_time(12)),
        };
        let stopped = AtomicBool::new(false);
        let cuts = analyse(&clip, comp, &stopped, |_, _| {}).unwrap().unwrap();
        // Source frames 6 and 8. The cut at 12 is outside the trimmed span.
        assert_eq!(cuts, [comp.frame_to_time(8), comp.frame_to_time(10)]);
        stopped.store(true, Ordering::Release);
        assert!(analyse(&clip, comp, &stopped, |_, _| {}).unwrap().is_none());
    }

    /// Cuts are found where the shot changes, not within a shot.
    #[test]
    fn finds_hard_cuts() {
        let shots = [0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2, 3, 0, 0, 0];
        let cuts = detect(
            shots
                .iter()
                .enumerate()
                .map(|(i, &shot)| frame(shot, i as f32)),
        );
        assert_eq!(cuts, [5, 9, 15]);
        assert_eq!(
            snap_up(FrameRate::FPS_30, Time(1)),
            FrameRate::FPS_30.frame_to_time(1)
        );
        assert_eq!(snap_up(FrameRate::FPS_30, Time::ZERO), Time::ZERO);
    }
}
