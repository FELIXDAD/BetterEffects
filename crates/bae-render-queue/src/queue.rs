//! The render queue state machine and the shared queue resource.
//! UI wake-ups are plain callbacks; no egui or panel types cross this boundary.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use bae_model::{FrameRate, PrimPath, Stage, Time};
use bae_motion::query::CompInfo;
use bae_render::{ExportFormat, LayerSwitchUse, ProxyUse, SwitchUse, existing_files};

use crate::logging::LogMode;
use crate::model::*;
use crate::naming::Naming;
use crate::worker::{Job, RenderOptions, Written};

/// A host callback that wakes the UI or asks for attention. BAE installs
/// closures over its `egui::Context`; headless hosts leave it unset.
#[derive(Clone)]
pub struct RenderWake(Arc<dyn Fn() + Send + Sync>);

impl RenderWake {
    pub fn new(f: impl Fn() + Send + Sync + 'static) -> Self {
        Self(Arc::new(f))
    }

    pub fn fire(&self) {
        (self.0)();
    }
}

impl std::fmt::Debug for RenderWake {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RenderWake")
    }
}

/// Template lookup and defaults supplied by `bae-ui-motion`'s preference
/// store. The queue calls this only while adding an item.
pub trait QueueTemplates: std::fmt::Debug + Send + Sync {
    /// The output format of the saved default for `purpose`, if any.
    fn format_for(&self, purpose: Purpose) -> Option<ExportFormat>;

    /// Applies the chosen templates to `item`, including `spans` handling.
    fn begin_with(&self, item: &mut QueueItem, comp: &CompInfo, purpose: Purpose, spans: bool);
}

fn layers_of(switches: SwitchUse) -> LayerSwitchUse {
    match switches {
        SwitchUse::Current => LayerSwitchUse::CURRENT,
        SwitchUse::Checked => LayerSwitchUse::BEST,
        SwitchUse::Off => LayerSwitchUse::DRAFT,
    }
}

fn builtin_format_for(purpose: Purpose) -> ExportFormat {
    match purpose {
        Purpose::Movie | Purpose::Preview => DEFAULT_FORMAT,
        Purpose::PreRender => pre_render_settings().0,
        Purpose::Frame | Purpose::MovieProxy | Purpose::StillProxy => ExportFormat::Png,
    }
}

fn builtin_begin_with(item: &mut QueueItem, comp: &CompInfo, purpose: Purpose, spans: bool) {
    let span = item.time_span();
    let name = purpose.render_settings();
    let Some(&(_, Some(resolution), proxy_use, switches)) = RS_TEMPLATES
        .iter()
        .find(|(label, resolution, ..)| resolution.is_some() && *label == name)
    else {
        return;
    };
    item.set_time_span(crate::Span::WorkArea, comp);
    item.resolution = resolution;
    item.proxy_use = proxy_use;
    item.motion_blur = switches;
    item.frame_blending = switches;
    item.layers = layers_of(switches);
    item.frame_rate = None;
    item.skip_existing = false;
    if spans {
        item.set_time_span(span, comp);
    }
}

/// The render queue (shared between the panel, the menu action and the
/// worker thread).
#[derive(Debug, Default)]
pub struct RenderQueue {
    pub(crate) items: Vec<QueueItem>,
    pub(crate) next_id: u64,
    pub(crate) started_since_autosave: bool,
    pub(crate) running: bool,
    /// Items of the running render (queued when Render was pressed; later ones
    /// wait for the next Render, the snapshot does not have their edits).
    pub(crate) batch: Vec<u64>,
    pub(crate) sequence_files_per_folder: Option<usize>,
    pub(crate) audio_block: Option<[u32; 4]>,
    pub(crate) render_threads: Option<usize>,
    /// Export ▸ Play Sound When Render Finishes, when the batch started.
    pub(crate) sound_when_done: bool,
    /// Export ▸ Enable Hardware Accelerated Encoding for ProRes, when the
    /// batch started.
    pub(crate) hardware_prores: bool,
    /// Preferences ▸ Output ▸ Segment Video-Only Movies At (bytes), when the
    /// batch started.
    pub(crate) movie_segment_bytes: Option<u64>,
    /// Preferences ▸ Output ▸ Preview Output During Render Queue Output, when
    /// the batch started.
    pub(crate) preview_output: bool,
    /// The frame rendering now, for its comp's viewer.
    pub(crate) preview: Option<RenderPreview>,
    pub(crate) repaint: Option<RenderWake>,
    pub(crate) attention: Option<RenderWake>,
    /// The render items selected in the Render Queue panel (Composition >
    /// Add Output Module works on them).
    pub(crate) selected: Vec<u64>,
    /// Why Render did not start.
    pub(crate) error: Option<String>,
    /// The saved templates, with those new items begin with.
    pub(crate) templates: Arc<OnceLock<Arc<dyn QueueTemplates>>>,
}

impl RenderQueue {
    /// Gives the item `id` the templates chosen for `purpose` in Edit ▸ Templates, else
    /// AE's Render Settings; `spans`: its time span stays.
    fn begin_with(&mut self, id: u64, comp: &CompInfo, purpose: Purpose, spans: bool) {
        let templates = self.templates.get().cloned();
        let Some(item) = self.item_mut(id) else {
            return;
        };
        if let Some(templates) = templates {
            templates.begin_with(item, comp, purpose, spans);
        } else {
            builtin_begin_with(item, comp, purpose, spans);
        }
    }

    /// The format a new item for `purpose` is written in.
    pub fn format_for(&self, purpose: Purpose) -> ExportFormat {
        self.templates
            .get()
            .and_then(|templates| templates.format_for(purpose))
            .unwrap_or_else(|| builtin_format_for(purpose))
    }

    /// The render items selected in the Render Queue panel.
    pub fn selected(&self) -> &[u64] {
        &self.selected
    }

    /// The id the next added item will receive.
    pub fn next_id(&self) -> u64 {
        self.next_id
    }

    /// Selection mirrored from the Render Queue panel for menu commands.
    pub fn set_selected(&mut self, selected: Vec<u64>) {
        self.selected = selected;
    }

    /// Why Render did not start, shown by the panel.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Updates the panel-visible error text.
    pub fn set_error(&mut self, error: Option<String>) {
        self.error = error;
    }

    /// Installs the UI repaint callback; the host closure owns its context.
    pub fn set_repaint(&mut self, wake: impl Fn() + Send + Sync + 'static) {
        self.repaint = Some(RenderWake::new(wake));
    }

    /// Installs the callback for a finished item's user-attention request.
    pub fn set_attention(&mut self, wake: impl Fn() + Send + Sync + 'static) {
        self.attention = Some(RenderWake::new(wake));
    }

    pub(crate) fn wake_repaint(&self) {
        if let Some(wake) = &self.repaint {
            wake.fire();
        }
    }

    pub(crate) fn wake_attention(&self) {
        if let Some(wake) = &self.attention {
            wake.fire();
        }
    }

    /// Composition > Add Output Module: a module more on each selected item
    /// that is not rendering (a copy of its first, AE).
    pub fn add_output_to_selected(&mut self) {
        for id in self.selected.clone() {
            self.add_output(id);
        }
    }

    /// The items in order.
    pub fn items(&self) -> &[QueueItem] {
        &self.items
    }

    /// Mutable access to the items, for panel rows and worker status updates.
    pub fn items_mut(&mut self) -> &mut [QueueItem] {
        &mut self.items
    }

    /// Mutable access to an item (output settings of queued items).
    pub fn item_mut(&mut self, id: u64) -> Option<&mut QueueItem> {
        self.items.iter_mut().find(|i| i.id == id)
    }

    /// Apply the output preference to the item just added from the workbench.
    #[doc(hidden)]
    pub fn assign_output(&mut self, automatic: bool) {
        let Some((item, previous)) = self.items.split_last_mut() else {
            return;
        };
        let Some(module) = item.outputs.first_mut() else {
            return;
        };
        if !automatic {
            module.output.clear();
            return;
        }
        let Some(last) = previous
            .iter()
            .rev()
            .flat_map(|i| i.outputs.first())
            .find(|o| !o.output.trim().is_empty())
        else {
            return;
        };
        let last_path = Path::new(&last.output);
        let dir = if last.output.ends_with(['/', '\\']) {
            last_path
        } else {
            last_path.parent().unwrap_or(Path::new(""))
        };
        let current = Path::new(&module.output);
        let filename = current.file_name().unwrap_or_default().to_string_lossy();
        let split = filename
            .find('#')
            .map(|i| filename[..i].trim_end_matches(['[', '_']).len())
            .unwrap_or_else(|| {
                current
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .len()
            });
        let (prefix, suffix) = filename.split_at(split);
        let mut candidate = dir.join(filename.as_ref());
        let mut copy = 1;
        while previous
            .iter()
            .flat_map(|i| &i.outputs)
            .any(|o| Path::new(&o.output) == candidate)
        {
            candidate = dir.join(format!("{prefix}_{copy}{suffix}"));
            copy += 1;
        }
        module.output = candidate.to_string_lossy().into_owned();
    }

    /// Whether the worker is rendering.
    pub fn is_running(&self) -> bool {
        self.running
    }

    /// The name of the comp rendering now, or next.
    pub fn rendering(&self) -> Option<String> {
        let mut items = self.items.iter().filter(|_| self.running);
        let now = items
            .clone()
            .find(|i| matches!(i.status, ItemStatus::Rendering { .. }));
        now.or_else(|| items.find(|i| self.batch.contains(&i.id)))
            .map(|i| i.comp_name.clone())
    }

    /// Stops the running render; what it wrote is kept.
    pub fn stop(&mut self) {
        let now = |i: &&mut QueueItem| matches!(i.status, ItemStatus::Rendering { .. });
        for item in self.items.iter_mut().filter(now) {
            item.cancel.store(true, Ordering::Relaxed);
        }
        // The rest stays queued.
        self.batch.clear();
    }

    /// A render started for this document since the last auto-save poll.
    pub fn take_render_start(&mut self) -> bool {
        std::mem::take(&mut self.started_since_autosave)
    }

    /// Queues `comp` over its work area with AE's default output module, in a folder
    /// named after the comp under `output_dir`. Returns the item id.
    pub fn add(&mut self, comp: &CompInfo, output_dir: &Path) -> u64 {
        let id = self.add_with_format(comp, output_dir, DEFAULT_FORMAT);
        self.begin_with(id, comp, Purpose::Movie, false);
        id
    }

    #[doc(hidden)]
    pub fn add_with_format(
        &mut self,
        comp: &CompInfo,
        output_dir: &Path,
        format: ExportFormat,
    ) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let name = sanitize(&comp.name);
        let output = output_dir
            .join(&name)
            .join(default_file_name(&name, format));
        let (start, end) = Span::WorkArea.range(comp);
        self.items.push(QueueItem {
            id,
            comp: comp.path.clone(),
            comp_name: comp.name.clone(),
            rate: comp.frame_rate,
            frame_rate: None,
            other_rate: FrameRate::FPS_30,
            skip: 0,
            skip_existing: false,
            render_template: None,
            outputs: vec![QueueOutput::new(
                format,
                output.to_string_lossy().into_owned(),
                Naming::in_comp_folder(output_dir),
            )],
            log: LogMode::Errors,
            log_file: None,
            written: Vec::new(),
            start,
            end,
            span: (Span::WorkArea, (start, end)),
            resolution: QueueResolution::Full,
            proxy_use: ProxyUse::None,
            motion_blur: SwitchUse::Checked,
            frame_blending: SwitchUse::Checked,
            layers: LayerSwitchUse::BEST,
            post_render: PostRender::None,
            status: ItemStatus::Queued,
            render: true,
            comment: String::new(),
            notify: false,
            label: 0,
            started: None,
            cancel: Arc::new(AtomicBool::new(false)),
        });
        id
    }

    /// Composition ▸ Save Frame As ▸ File… (Cmd/Ctrl+Alt+S): `comp`'s frame
    /// `frame` as one still at Current Settings, named like AE's ("Comp 1
    /// (0;00;01;00).png").
    pub fn add_frame(&mut self, comp: &CompInfo, output_dir: &Path, frame: i64) -> u64 {
        let id = self.add_still(comp, output_dir, frame);
        self.begin_with(id, comp, Purpose::Frame, true);
        id
    }

    pub(crate) fn add_still(&mut self, comp: &CompInfo, output_dir: &Path, frame: i64) -> u64 {
        let id = self.add_with_format(comp, output_dir, ExportFormat::Png);
        let base = comp.frame_rate.as_f64().round().max(1.0) as i64;
        let f = frame.max(0);
        let (secs, ff) = (f / base, f % base);
        let code = format!(
            "{};{:02};{:02};{:02}",
            secs / 3600,
            secs / 60 % 60,
            secs % 60,
            ff
        );
        if let Some(item) = self.item_mut(id) {
            let format = ExportFormat::Png;
            item.outputs[0].output = output_dir
                .join(format!(
                    "{} ({code}).{}",
                    sanitize(&comp.name),
                    format.extension()
                ))
                .to_string_lossy()
                .into_owned();
            item.outputs[0].naming.pattern = None;
            item.set_time_span(Span::frames(comp.frame_rate, (f, f)), comp);
        }
        id
    }

    /// File ▸ Create Proxy ▸ Still… / Movie…: `comp` at Best Settings, a movie at Draft
    /// Settings, into `output`, lossless with alpha (PNG; a numbered
    /// sequence for a movie, the whole comp); once rendered it becomes the
    /// comp's proxy (AE's Post-Render Action: Set Proxy). `still`: the frame.
    #[doc(hidden)]
    pub fn add_proxy(&mut self, comp: &CompInfo, output: &Path, still: Option<i64>) -> u64 {
        let dir = output.parent().unwrap_or(Path::new(""));
        let id = match still {
            Some(frame) => self.add_still(comp, dir, frame),
            None => self.add_with_format(comp, dir, ExportFormat::Png),
        };
        let output = match still {
            Some(_) => output.to_owned(),
            None if output.to_string_lossy().contains("[#") => output.to_owned(),
            None => {
                let stem = output.file_stem().unwrap_or_default().to_string_lossy();
                output.with_file_name(format!("{stem}_[####].png"))
            }
        };
        if let Some(item) = self.item_mut(id) {
            if still.is_none() {
                item.set_time_span(Span::Composition, comp);
            }
            item.post_render = PostRender::SetProxy(comp.path.clone());
            let module = &mut item.outputs[0];
            module.set_picked(&output);
            module.naming.pattern = None;
            module.channels = Channels::RgbAlpha;
        }
        let purpose = match still {
            Some(_) => Purpose::StillProxy,
            None => Purpose::MovieProxy,
        };
        self.begin_with(id, comp, purpose, true);
        id
    }

    /// Composition ▸ Pre-render…: `comp` into `output`, the file picked in
    /// Output Movie To, with AE 26.2.1's Pre-Render Default templates (Best
    /// Settings, so the work area; the Lossless output module) and
    /// Post-Render Action ▸ Import & Replace Usage of the comp.
    #[doc(hidden)]
    pub fn add_pre_render(&mut self, comp: &CompInfo, output: &Path) -> u64 {
        let (format, channels, rate) = pre_render_settings();
        let id = self.add_with_format(comp, output.parent().unwrap_or(Path::new("")), format);
        if let Some(item) = self.item_mut(id) {
            let module = &mut item.outputs[0];
            module.channels = channels;
            module.bit_rate_mbps = rate;
            module.set_picked(output);
            module.naming.pattern = None;
            item.post_render = PostRender::ImportReplace(comp.path.clone());
        }
        self.begin_with(id, comp, Purpose::PreRender, false);
        self.keep_picked(id, output);
        id
    }

    /// `output` was picked for the item `id`, whose module may have another format now.
    fn keep_picked(&mut self, id: u64, output: &Path) {
        let module = self.item_mut(id).map(|item| &mut item.outputs[0]);
        if let Some(module) = module
            && Path::new(&module.output) == output
        {
            module.set_picked(output);
        }
    }

    /// Composition ▸ Save Current Preview…: `comp`'s frames `start..=end`
    /// at `resolution` into `output`, in the default movie format (AE's
    /// Save Current Preview Default output module); a sequence numbers its
    /// files.
    #[doc(hidden)]
    pub fn add_preview(
        &mut self,
        comp: &CompInfo,
        output: &Path,
        (start, end): (i64, i64),
        resolution: QueueResolution,
    ) -> u64 {
        let dir = output.parent().unwrap_or(Path::new(""));
        let id = self.add_with_format(comp, dir, DEFAULT_FORMAT);
        self.begin_with(id, comp, Purpose::Preview, true);
        if let Some(item) = self.item_mut(id) {
            let span = Span::frames(comp.frame_rate, (start, end.max(start)));
            item.set_time_span(span, comp);
            item.resolution = resolution;
            let module = &mut item.outputs[0];
            let output = if module.format.is_image() && !output.to_string_lossy().contains("[#") {
                let stem = output.file_stem().unwrap_or_default().to_string_lossy();
                output.with_file_name(format!("{stem}_[####].{}", module.format.extension()))
            } else {
                output.to_owned()
            };
            module.set_picked(&output);
            module.naming.pattern = None;
        }
        id
    }

    /// Removes an item that is not rendering.
    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.items.len();
        self.items
            .retain(|i| i.id != id || matches!(i.status, ItemStatus::Rendering { .. }));
        self.items.len() != before
    }

    /// Empties the queue for another project (AE: the render queue belongs to
    /// the project). A running render is stopped; the worker finishes the
    /// frame it is on and finds nothing left.
    pub fn clear(&mut self) {
        self.started_since_autosave = false;
        for item in &self.items {
            item.cancel.store(true, Ordering::Relaxed);
        }
        self.items.clear();
        self.batch.clear();
        self.wake_repaint();
    }

    #[doc(hidden)]
    pub fn duplicate(&mut self, id: u64, keep_names: bool) {
        let Some(index) = self.items.iter().position(|it| it.id == id) else {
            return;
        };
        let mut copy = self.items[index].clone();
        copy.id = self.next_id;
        self.next_id += 1;
        copy.render = true;
        copy.started = None;
        copy.log_file = None;
        copy.written.clear();
        copy.cancel = Arc::default();
        copy.status = ItemStatus::Queued;
        if !keep_names {
            let mut used = self.output_names();
            for out in &mut copy.outputs {
                out.output = unique_name(&out.output, &used);
                out.naming.pattern = None;
                used.insert(output_key(Path::new(&out.output)));
            }
        }
        self.items.insert(index + 1, copy);
    }

    fn output_names(&self) -> std::collections::HashSet<String> {
        self.items
            .iter()
            .flat_map(|i| i.outputs.iter().map(|o| output_key(Path::new(&o.output))))
            .collect()
    }

    #[doc(hidden)]
    pub fn add_output(&mut self, id: u64) {
        let used = self.output_names();
        if let Some(it) = self.item_mut(id)
            && !matches!(it.status, ItemStatus::Rendering { .. })
        {
            let mut module = it.outputs[0].clone();
            module.output = unique_name(&module.output, &used);
            module.naming.pattern = None;
            it.outputs.push(module);
        }
    }

    /// Stops a rendering item; a queued one is canceled and leaves the
    /// running render (queued again, it waits for the next Render).
    pub fn cancel(&mut self, id: u64) {
        if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
            item.cancel.store(true, Ordering::Relaxed);
            if item.status == ItemStatus::Queued {
                item.status = ItemStatus::Stopped {
                    done: 0,
                    total: item.frame_count(),
                    first: None,
                };
                self.batch.retain(|b| *b != id);
            }
        }
    }

    /// Puts a finished, failed or canceled item back in the queue.
    pub fn requeue(&mut self, id: u64) {
        if let Some(item) = self.item_mut(id)
            && !matches!(item.status, ItemStatus::Rendering { .. })
        {
            item.status = ItemStatus::Queued;
            item.cancel = Arc::new(AtomicBool::new(false));
        }
    }

    /// Every waiting item takes its comp as it is now ([`QueueItem::follow`]).
    #[doc(hidden)]
    pub fn follow(&mut self, stage: &Stage) {
        for item in &mut self.items {
            if let Some(comp) = bae_motion::query::comp_info(stage, &item.comp) {
                item.follow(&comp);
            }
        }
    }

    /// Items waiting for Render.
    pub fn queued(&self) -> usize {
        self.items
            .iter()
            .filter(|i| i.status == ItemStatus::Queued && i.render)
            .count()
    }

    /// Starts a render of the items queued now. `false` when already
    /// rendering or nothing is queued.
    #[doc(hidden)]
    pub fn begin(&mut self) -> bool {
        if self.running || self.queued() == 0 {
            return false;
        }
        self.running = true;
        self.batch = self
            .items
            .iter()
            .filter(|i| i.status == ItemStatus::Queued && i.render)
            .map(|i| i.id)
            .collect();
        true
    }

    /// Takes the next item of the running render. `comp_frames` gives a
    /// comp's frame count: the progress counts the frames that will render
    /// (the range limited to the comp) from the start (issue #157).
    #[doc(hidden)]
    pub fn take_next(&mut self, comp_frames: &dyn Fn(&PrimPath) -> Option<i64>) -> Option<Job> {
        let batch = &mut self.batch;
        let item = self
            .items
            .iter_mut()
            .find(|i| i.status == ItemStatus::Queued && batch.contains(&i.id))?;
        batch.retain(|id| *id != item.id);
        // A missing comp or a range outside it renders nothing (and fails).
        let total = comp_frames(&item.comp)
            .and_then(|frames| limited_range(item.start, item.end, frames))
            .map_or(0, |range| item.frames(range).count as usize);
        let total = total * item.outputs.len();
        item.status = ItemStatus::Rendering { done: 0, total };
        for output in &mut item.outputs {
            output.replace_agreed = None;
        }
        item.started = Some(std::time::SystemTime::now());
        item.written.clear();
        Some(Job {
            id: item.id,
            comp: item.comp.clone(),
            rate: item.rate,
            frame_rate: item.frame_rate,
            skip: item.skip,
            skip_existing: item.skip_existing,
            outputs: item.outputs.clone(),
            log: item.log,
            sequence_files_per_folder: self.sequence_files_per_folder,
            audio_block: self.audio_block.map(|[h, m, s, frames]| {
                let seconds = f64::from(h) * 3600.0 + f64::from(m) * 60.0 + f64::from(s);
                Time::from_seconds(seconds) + item.rate.frame_to_time(i64::from(frames))
            }),
            render_threads: self.render_threads,
            hardware_prores: self.hardware_prores,
            movie_segment_bytes: self.movie_segment_bytes,
            preview_output: self.preview_output,
            start: item.start,
            end: item.end,
            resolution: item.resolution,
            proxy_use: item.proxy_use,
            motion_blur: item.motion_blur,
            frame_blending: item.frame_blending,
            layers: item.layers,
            cancel: item.cancel.clone(),
        })
    }

    pub(crate) fn set_status(&mut self, id: u64, status: ItemStatus) {
        if let Some(item) = self.item_mut(id) {
            item.status = status;
        }
        self.wake_repaint();
    }

    pub(crate) fn apply_options(&mut self, options: RenderOptions) {
        let RenderOptions {
            audio_block,
            render_threads,
            sequence_files_per_folder,
            sound_when_done,
            hardware_prores,
            movie_segment_bytes,
            preview_output,
        } = options;
        self.audio_block = audio_block;
        self.render_threads = render_threads;
        self.sequence_files_per_folder = sequence_files_per_folder;
        self.sound_when_done = sound_when_done;
        self.hardware_prores = hardware_prores;
        self.movie_segment_bytes = movie_segment_bytes;
        self.preview_output = preview_output;
    }
}

/// The frame the render queue is rendering now, as an 8-bit picture
/// (Preview Output During Render Queue Output).
#[derive(Clone, Debug)]
pub struct RenderPreview {
    pub comp: PrimPath,
    pub time: Time,
    pub view: bae_gpu::wgpu::TextureView,
    pub size: [u32; 2],
    pub rect: bae_render::IRect,
}

impl RenderQueue {
    /// The frame rendering now when it is of `comp`.
    pub fn preview_of(&self, comp: &PrimPath) -> Option<RenderPreview> {
        self.preview
            .clone()
            .filter(|p| p.comp == *comp && self.running)
    }

    /// As while it renders `preview`; `None`: as when it is done.
    #[doc(hidden)]
    pub fn render_for_test(&mut self, preview: Option<RenderPreview>) {
        self.running = preview.is_some();
        self.preview = preview;
    }
}

/// Desktop feedback for a single render batch (including when the window is minimized).
#[derive(Debug, Clone, Copy)]
pub enum RenderEvent {
    Progress(u8),
    Finished { succeeded: bool },
}

#[derive(Clone)]
pub struct RenderFeedback(pub Arc<dyn Fn(RenderEvent) + Send + Sync>);

/// The queue as an app resource.
#[derive(Clone, Debug)]
pub struct SharedRenderQueue(
    Arc<Mutex<RenderQueue>>,
    Arc<OnceLock<Arc<dyn QueueTemplates>>>,
);

impl Default for SharedRenderQueue {
    fn default() -> Self {
        let queue = RenderQueue::default();
        let templates = queue.templates.clone();
        Self(Arc::new(Mutex::new(queue)), templates)
    }
}

impl SharedRenderQueue {
    /// New items begin with the templates chosen in `store`.
    pub fn use_templates<T: QueueTemplates + 'static>(&self, store: &Arc<T>) {
        let store: Arc<dyn QueueTemplates> = store.clone();
        self.1.get_or_init(|| store);
    }

    /// Locks the queue.
    pub fn lock(&self) -> MutexGuard<'_, RenderQueue> {
        self.0.lock().unwrap()
    }
}

impl RenderQueue {
    /// The files that are there already and that Render would write over,
    /// but for those the save dialog asked about.
    #[doc(hidden)]
    pub fn existing_files(&self, stage: &Stage) -> Vec<PathBuf> {
        let mut found = Vec::new();
        for item in &self.items {
            // Skip existing files writes over none.
            if item.status != ItemStatus::Queued || !item.render || item.skip_existing {
                continue;
            }
            let Some(info) = bae_motion::query::comp_info(stage, &item.comp) else {
                continue;
            };
            let Some(range) = limited_range(item.start, item.end, info.frame_count()) else {
                continue;
            };
            for output in &item.outputs {
                let Some(w) = Written::of(output, &info.name, item.frames(range)) else {
                    continue;
                };
                let asked = output.replace_agreed.as_deref().map(Path::new);
                for file in existing_files(w.format, &w.path, w.numbers) {
                    if asked != Some(file.as_path()) && !found.contains(&file) {
                        found.push(file);
                    }
                }
            }
        }
        found
    }
}
