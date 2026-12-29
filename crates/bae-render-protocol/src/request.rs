//! Concrete, frozen rendering requests and cancellation commands.

use std::collections::HashSet;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{ValidationError, check_version};
use crate::ids::{BatchId, Flicks, ProtocolVersion, TaskId};

/// Rational frame rate, e.g. `30000/1001` for 29.97 fps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FrameRate {
    pub num: u32,
    pub den: u32,
}

impl FrameRate {
    pub const fn new(num: u32, den: u32) -> Self {
        Self { num, den }
    }
}

/// Output format. The names are part of the wire contract and need not match
/// any renderer enum's Rust spelling.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OutputFormat {
    #[serde(rename = "png")]
    Png,
    #[serde(rename = "tiff")]
    Tiff,
    #[serde(rename = "jpeg")]
    Jpeg,
    #[serde(rename = "targa")]
    Targa,
    #[serde(rename = "exr")]
    Exr,
    #[serde(rename = "wav")]
    Wav,
    #[serde(rename = "h264")]
    H264,
    #[serde(rename = "hevc")]
    Hevc,
    #[serde(rename = "quicktime_h264")]
    QuickTimeH264,
    #[serde(rename = "quicktime_hevc")]
    QuickTimeHevc,
    #[serde(rename = "prores_proxy")]
    ProResProxy,
    #[serde(rename = "prores_lt")]
    ProResLt,
    #[serde(rename = "prores422")]
    ProRes422,
    #[serde(rename = "prores")]
    ProRes,
    #[serde(rename = "prores4444")]
    ProRes4444,
    #[serde(rename = "prores4444_xq")]
    ProRes4444Xq,
    #[serde(rename = "quicktime_animation")]
    QuickTimeAnimation,
}

/// Output channels selected by the user. The worker still applies the
/// format's capabilities when deriving the effective alpha mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Channels {
    Rgb,
    Alpha,
    RgbAlpha,
}

/// Output Audio: always write a track (silent if necessary), only when the
/// comp has audio, or omit it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputAudio {
    On,
    Auto,
    Off,
}

/// Audio settings of one output module.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AudioSettings {
    pub output: OutputAudio,
    pub sample_rate: u32,
    pub bits: u16,
    pub channels: u16,
}

/// Resize and crop that actually affect rendering. Editor-only state (preset
/// selection, aspect lock, ROI toggle) is intentionally not part of a job.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputGeometry {
    pub resize: bool,
    /// Target size when resizing; `None` keeps the rendered size.
    pub size: Option<[u32; 2]>,
    /// High-quality resampling instead of the fast path.
    pub high_quality: bool,
    pub crop: bool,
    /// Pixels removed from (or, when negative, added to) top, left, bottom,
    /// right, in that order.
    pub edges: [i32; 4],
}

impl Default for OutputGeometry {
    fn default() -> Self {
        Self {
            resize: false,
            size: None,
            high_quality: true,
            crop: false,
            edges: [0; 4],
        }
    }
}

/// One output module of a concrete render task.
///
/// `path` is already resolved by the parent to a file or image-sequence
/// pattern (for example `.../name_[####].png`). A relative path is resolved
/// against [`BatchRequest::working_directory`], never the worker process's
/// current directory. The worker must not apply folder defaults, append an
/// extension or add a frame-number run again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OutputModule {
    pub path: String,
    pub format: OutputFormat,
    pub channels: Channels,
    /// Bits per channel. Carried as selected; the worker ignores it for
    /// formats with a single legal depth.
    pub bit_depth: u8,
    /// `true` means straight (unmatted) colour for alpha-capable formats,
    /// after format-fixed rules such as PNG straight and EXR premultiplied
    /// have been applied by the parent.
    pub straight_alpha: bool,
    /// Codec/encoder setting as selected (e.g. TIFF `lzw`, Targa `rle`, EXR
    /// `piz`, JPEG `q1`..`q10`). `None` uses the format default.
    pub compression: Option<String>,
    /// First image number; `None` uses the comp frame number.
    pub start_number: Option<i64>,
    /// Output colour space. Empty means the working space.
    pub color_space: String,
    pub geometry: OutputGeometry,
    /// Target average bit rate in bits per second, already clamped by the
    /// parent to the export policy. `None` for formats without a target rate.
    pub bit_rate_bps: Option<u64>,
    /// Whether H.264/HEVC should hold the target rate (CBR). Ignored by
    /// formats without bit-rate encoding.
    pub constant_bit_rate: bool,
    /// QuickTime: uncompressed PCM instead of AAC. Ignored by other formats.
    pub pcm_audio: bool,
    pub audio: AudioSettings,
}

/// AE's Render Settings resolution mode. `Current` resolves against the
/// project snapshot's composition pixel step inside the worker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResolutionMode {
    Current,
    Full,
    Half,
    Third,
    Quarter,
}

/// Which proxies a conversion draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProxyUse {
    None,
    CompsOnly,
    All,
    Current,
}

/// Motion-blur and frame-blending switch policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SwitchUse {
    /// Use each comp's own switch.
    Current,
    /// On for checked layers.
    Checked,
    /// Off for all layers.
    Off,
}

/// Quality policy. `Current` means each layer's own quality.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayerQualityMode {
    Current,
    Best,
    Draft,
    Wireframe,
}

/// Quality, effects, solo and guide-layer switches from Render Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LayerSwitches {
    pub quality: LayerQualityMode,
    pub effects: SwitchUse,
    /// `false` renders as if no layer were soloed.
    pub solo: bool,
    /// `false` keeps guide layers out.
    pub guides: bool,
}

/// Detail written to an item's render log.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogMode {
    Errors,
    Settings,
    Frames,
}

/// Immutable project material referenced by a batch.
///
/// `project_id` identifies the open project and `snapshot_id` identifies this
/// frozen materialization. Both are parent-assigned opaque strings; a worker
/// must not infer a revision from the current on-disk file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectSnapshot {
    pub project_id: String,
    pub snapshot_id: String,
    pub source: ProjectSource,
}

/// Where the worker obtains the exact project version.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProjectSource {
    /// A saved project file that already contains this snapshot. A dirty or
    /// unsaved project requires `PreparedArtifact` instead.
    SavedProject { path: String },
    /// An immutable snapshot file written out of band before submission.
    PreparedArtifact {
        path: String,
        format: SnapshotFormat,
        byte_len: u64,
        digest: ContentDigest,
    },
}

/// Project-snapshot container formats recognized by the protocol.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SnapshotFormat {
    /// A future single artifact carrying all sublayer documents, linked
    /// projects and the metadata needed to rebuild a `Stage`. Reserved as a
    /// wire tag only: this phase defines neither its producer nor its reader.
    LoroSnapshotBundleV1,
}

/// Digest algorithm for a prepared artifact.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DigestAlgorithm {
    Sha256,
}

/// Content digest carried without pulling a hash implementation into the
/// protocol crate.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContentDigest {
    pub algorithm: DigestAlgorithm,
    pub value: [u8; 32],
}

/// Worker settings frozen when Render is pressed. These affect rendering or
/// the files it writes.
///
/// Parent-only completion policy is deliberately absent from the wire:
/// playing the completion sound (`sound_when_done`), user-attention/repaint
/// requests, finished notifications and Post-Render project mutations stay
/// in the parent. The parent plays the sound only after a successful
/// [`crate::RenderEventKind::BatchFinished`], as the current worker does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchExecutionOptions {
    /// Export/render encoder threads. `None` keeps the renderer default.
    pub render_threads: Option<u32>,
    /// Split image sequences into folders of this many files.
    pub sequence_files_per_folder: Option<u32>,
    /// Allow hardware ProRes encoding where available.
    pub hardware_prores: bool,
    /// Start a new video-only movie file at this size in bytes.
    pub movie_segment_bytes: Option<u64>,
    /// Ask the worker to emit preview notices paired with a bounded
    /// out-of-band pixel channel. Submitting this with a backend lacking
    /// [`crate::BackendCapabilities::preview_side_channel`] is rejected.
    pub preview_output: bool,
}

/// A concrete render task. Templates and UI labels have already been resolved
/// by the parent into the fields below.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RenderTask {
    pub task_id: TaskId,
    /// Composition prim path inside the referenced project snapshot.
    pub composition: String,
    /// Inclusive first and last comp frame. The worker clips this to the comp;
    /// a range outside the comp fails the task.
    pub frame_range_start: i64,
    pub frame_range_end: i64,
    /// The composition's frame rate.
    pub composition_rate: FrameRate,
    /// Optional frame rate to write at; `None` uses the composition rate.
    pub output_rate: Option<FrameRate>,
    /// Number of frames left out after each rendered frame.
    pub skip_frames: u32,
    /// Skip existing image files using atomic create-new claims; an existing
    /// movie is an error instead of being resumed or overwritten.
    pub skip_existing: bool,
    pub resolution: ResolutionMode,
    pub proxy_use: ProxyUse,
    pub motion_blur: SwitchUse,
    pub frame_blending: SwitchUse,
    pub layer_switches: LayerSwitches,
    pub outputs: Vec<OutputModule>,
    /// The worker owns per-item render log files in `<first output
    /// parent>/Logs` when this mode asks for them, and reports the resulting
    /// path or a log-creation problem. Localized display text stays a host
    /// concern.
    pub log: LogMode,
    /// Duration mixed at a time for movie audio / WAV. Already converted by
    /// the parent from the batch preference using this task's frame rate.
    pub audio_block: Option<Flicks>,
}

/// One frozen render batch.
///
/// The batch is fixed when submitted: tasks queued later are not part of it,
/// and edits to the live project do not change it. Completion is reported per
/// task and ends with one [`crate::RenderEventKind::BatchFinished`].
///
/// A task failure does not abort the batch. With `skip_existing == false`, the
/// worker rejects a later task whose planned file/frame-number range overlaps
/// the planned writes of an earlier task that ended `TaskCompleted` or
/// `TaskStopped` (including a stopped task's unrendered range);
/// `DuplicateOutput` / `OutputConflict` carry that failure. `skip_existing`
/// uses create-new claims instead, so existing frames are left untouched and
/// counted as handled.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BatchRequest {
    pub protocol: ProtocolVersion,
    pub batch_id: BatchId,
    /// Absolute directory against which relative project/output paths in this
    /// request are resolved by the worker.
    pub working_directory: String,
    pub project: ProjectSnapshot,
    pub options: BatchExecutionOptions,
    pub tasks: Vec<RenderTask>,
}

impl BatchRequest {
    pub fn validate(&self) -> Result<(), ValidationError> {
        check_version(self.protocol)?;
        validate_text("working_directory", &self.working_directory)?;
        if !Path::new(&self.working_directory).is_absolute() {
            return Err(ValidationError::PathNotAbsolute {
                field: "working_directory",
            });
        }
        validate_text("project.project_id", &self.project.project_id)?;
        validate_text("project.snapshot_id", &self.project.snapshot_id)?;
        self.project.source.validate()?;

        if self.tasks.is_empty() {
            return Err(ValidationError::EmptyBatch);
        }
        let mut ids = HashSet::with_capacity(self.tasks.len());
        for task in &self.tasks {
            if !ids.insert(task.task_id) {
                return Err(ValidationError::DuplicateTaskId {
                    task_id: task.task_id,
                });
            }
            task.validate()?;
        }
        Ok(())
    }
}

impl ProjectSource {
    fn validate(&self) -> Result<(), ValidationError> {
        match self {
            Self::SavedProject { path } => validate_text("project.source.path", path),
            Self::PreparedArtifact {
                path,
                format: _,
                byte_len,
                digest: _,
            } => {
                validate_text("project.source.path", path)?;
                if *byte_len == 0 {
                    return Err(ValidationError::InvalidArtifact { field: "byte_len" });
                }
                Ok(())
            }
        }
    }
}

impl RenderTask {
    fn validate(&self) -> Result<(), ValidationError> {
        let task_id = self.task_id;
        validate_text("composition", &self.composition)?;
        if !self.composition.starts_with('/') || self.composition.len() < 2 {
            return Err(ValidationError::InvalidCompositionPath { task_id });
        }
        validate_rate(task_id, "composition_rate", self.composition_rate)?;
        if let Some(rate) = self.output_rate {
            validate_rate(task_id, "output_rate", rate)?;
        }
        if let Some(Flicks(flicks)) = self.audio_block
            && flicks < 0
        {
            return Err(ValidationError::NegativeDuration {
                task_id,
                field: "audio_block",
            });
        }
        if self.outputs.is_empty() {
            return Err(ValidationError::NoOutputs { task_id });
        }
        for (index, output) in self.outputs.iter().enumerate() {
            output.validate(task_id, index)?;
        }
        Ok(())
    }
}

impl OutputModule {
    fn validate(&self, task_id: TaskId, output_index: usize) -> Result<(), ValidationError> {
        let fail = |reason| {
            Err(ValidationError::InvalidOutput {
                task_id,
                output_index,
                reason,
            })
        };
        validate_text("outputs.path", &self.path).map_err(|error| match error {
            ValidationError::EmptyField { .. } => ValidationError::InvalidOutput {
                task_id,
                output_index,
                reason: "path is empty",
            },
            ValidationError::EmbeddedNul { .. } => ValidationError::InvalidOutput {
                task_id,
                output_index,
                reason: "path contains a NUL byte",
            },
            other => other,
        })?;
        if self.color_space.contains('\0') {
            return fail("color space contains a NUL byte");
        }
        if self.bit_depth == 0 {
            return fail("bit depth must be greater than zero");
        }
        if let Some(compression) = &self.compression
            && compression.contains('\0')
        {
            return fail("compression contains a NUL byte");
        }
        if self.geometry.resize
            && let Some([width, height]) = self.geometry.size
            && (width == 0 || height == 0)
        {
            return fail("resize dimensions must be greater than zero");
        }
        if self.bit_rate_bps == Some(0) {
            return fail("bit rate must be greater than zero");
        }
        if self.audio.sample_rate == 0 {
            return fail("audio sample rate must be greater than zero");
        }
        if self.audio.bits == 0 {
            return fail("audio bit depth must be greater than zero");
        }
        if !matches!(self.audio.channels, 1 | 2) {
            return fail("audio channels must be mono (1) or stereo (2)");
        }
        Ok(())
    }
}

fn validate_rate(
    task_id: TaskId,
    field: &'static str,
    rate: FrameRate,
) -> Result<(), ValidationError> {
    if rate.num == 0 || rate.den == 0 {
        Err(ValidationError::InvalidFrameRate { task_id, field })
    } else {
        Ok(())
    }
}

fn validate_text(field: &'static str, value: &str) -> Result<(), ValidationError> {
    if value.is_empty() {
        return Err(ValidationError::EmptyField { field });
    }
    if value.contains('\0') {
        return Err(ValidationError::EmbeddedNul { field });
    }
    Ok(())
}

/// Target of a cancellation command.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "scope", rename_all = "snake_case")]
pub enum CancelTarget {
    /// Stop the batch like Render Queue's Stop: stop in-flight work
    /// cooperatively and do not start any more tasks. Tasks that have not
    /// started remain unprocessed; they emit no terminal task event and the
    /// parent leaves them queued for a later Render.
    Batch,
    /// Stop one task. A running task stops cooperatively; a task still waiting
    /// in this batch becomes `TaskStopped` with zero completed frames and is
    /// skipped. Other tasks keep running, including later ones.
    Task { task_id: TaskId },
}

/// Parent-to-worker cancellation. Valid commands for an unknown or already
/// finished batch/task are idempotent no-ops.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CancelCommand {
    pub protocol: ProtocolVersion,
    pub batch_id: BatchId,
    pub target: CancelTarget,
}

impl CancelCommand {
    pub fn validate(&self) -> Result<(), ValidationError> {
        check_version(self.protocol)
    }
}
