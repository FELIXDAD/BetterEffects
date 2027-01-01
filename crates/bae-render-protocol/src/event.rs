//! Worker-to-parent events and their typed diagnostics.

use serde::{Deserialize, Serialize};

use crate::error::{ValidationError, check_version};
use crate::ids::{BatchId, Flicks, ProtocolVersion, TaskId};

/// A versioned worker event.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RenderEvent {
    pub protocol: ProtocolVersion,
    pub event: RenderEventKind,
}

impl RenderEvent {
    pub fn new(event: RenderEventKind) -> Self {
        Self {
            protocol: ProtocolVersion::CURRENT,
            event,
        }
    }

    pub fn validate(&self) -> Result<(), ValidationError> {
        check_version(self.protocol)?;
        self.event.validate()
    }
}

/// Lifecycle and diagnostics emitted by a worker for one batch.
///
/// Ordering contract: one `BatchStarted`, then for each started task exactly
/// one `TaskStarted`, zero or more progress/preview/log events and one terminal
/// `TaskCompleted`, `TaskFailed` or `TaskStopped`; finally one `BatchFinished`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum RenderEventKind {
    /// The worker accepted the fixed batch and its task list.
    BatchStarted {
        batch_id: BatchId,
        task_ids: Vec<TaskId>,
    },
    /// Overall desktop-feedback percentage, mirroring the current worker's
    /// per-batch progress callback.
    BatchProgress { batch_id: BatchId, percent: u8 },
    /// A task was taken from the batch. `frames_total` is the planned frame
    /// count times the number of output modules; it may be zero when the comp
    /// is missing or the range lies outside it (the task then fails).
    TaskStarted {
        batch_id: BatchId,
        task_id: TaskId,
        frames_total: u64,
    },
    /// Cumulative item progress, matching `ItemStatus::Rendering { done, total }`.
    TaskProgress {
        batch_id: BatchId,
        task_id: TaskId,
        frames_done: u64,
        frames_total: u64,
    },
    /// The task finished. Done-with-warnings is still `TaskCompleted`.
    /// `files_written` and `first_file` correspond to the current Done status.
    /// When every image frame was skipped under `skip_existing`, no file may
    /// have been written here even though `first_file` identifies an existing
    /// first frame.
    TaskCompleted {
        batch_id: BatchId,
        task_id: TaskId,
        files_written: u64,
        first_file: Option<String>,
        elapsed_seconds: f64,
        warnings: Vec<RenderWarning>,
        log_file: Option<String>,
    },
    /// A task failed. The batch keeps going with the next task unless it is
    /// explicitly cancelled. Partial output on failure is not enumerated or
    /// rolled back; the worker reports any known path in `failure.path` and
    /// keeps a diagnostic in the log when one was created.
    TaskFailed {
        batch_id: BatchId,
        task_id: TaskId,
        failure: TaskFailure,
        log_file: Option<String>,
    },
    /// The task stopped cooperatively. Already rendered/in-flight frames are
    /// kept and flushed; no rollback is promised. Progress is cumulative
    /// handled frames (including frames already claimed by another worker when
    /// `skip_existing` is enabled), matching the current `Stopped` status.
    TaskStopped {
        batch_id: BatchId,
        task_id: TaskId,
        frames_done: u64,
        frames_total: u64,
        first_file: Option<String>,
        log_file: Option<String>,
    },
    /// The render log could not be created while the task continued.
    TaskLogUnavailable {
        batch_id: BatchId,
        task_id: TaskId,
        message: String,
    },
    /// Metadata-only notice for an 8-bit preview frame available from the
    /// backend's bounded out-of-band side channel. No pixels are serialized
    /// into this control message; `sequence` identifies the side-channel slot.
    PreviewFrameAvailable {
        batch_id: BatchId,
        task_id: TaskId,
        frame: PreviewFrameNotice,
    },
    /// The batch is over. `succeeded` mirrors the current worker's final
    /// `Finished { succeeded }`: true only when every submitted task completed
    /// successfully (warnings allowed).
    BatchFinished {
        batch_id: BatchId,
        succeeded: bool,
        tasks_total: u64,
        tasks_done: u64,
        tasks_failed: u64,
        tasks_stopped: u64,
        tasks_unprocessed: u64,
    },
}

/// Structured failure category. `message` is a diagnostic fallback; hosts
/// should be able to localize by `kind` without parsing it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
    ProjectUnavailable,
    ProjectInvalid,
    CompositionMissing,
    FrameRangeOutsideComposition,
    InvalidSettings,
    OutputDestination,
    DuplicateOutput,
    OutputExists,
    OutputConflict,
    OutputIsSource,
    WriteFailed,
    EncoderUnavailable,
    EncoderFailed,
    EncoderStoppedAnswering,
    GpuUnavailable,
    GpuStopped,
    OutOfMemory,
    FootageUnreadable,
    UnsupportedFeature,
    Internal,
    Other,
}

/// Typed task failure with optional location details.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskFailure {
    pub kind: FailureKind,
    pub message: String,
    pub path: Option<String>,
    pub frame: Option<i64>,
}

/// Broad warning category. Detailed layer/font/effect/frame text stays in
/// `message`; hosts may localize from `kind` and this fallback.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WarningKind {
    MissingFont,
    MissingFootage,
    UnreadableFootage,
    FailedEffect,
    ShortEffect,
    NoConstantBitRate,
    Other,
}

/// Non-fatal warning collected under a completed item.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenderWarning {
    pub kind: WarningKind,
    pub message: String,
}

/// Payload-free preview notice. `region` is `[x0, y0, x1, y1)` in pixels.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewFrameNotice {
    pub composition: String,
    pub time: Flicks,
    pub width: u32,
    pub height: u32,
    pub region: [i32; 4],
    /// Backend-assigned identifier of the side-channel frame. Consumers must
    /// consume or release it; this DTO carries no pixel bytes.
    pub sequence: u64,
}

impl RenderEventKind {
    fn validate(&self) -> Result<(), ValidationError> {
        match self {
            Self::BatchProgress { percent, .. } if *percent > 100 => {
                Err(ValidationError::InvalidEvent {
                    reason: "batch progress exceeds 100",
                })
            }
            Self::TaskProgress {
                frames_done,
                frames_total,
                ..
            }
            | Self::TaskStopped {
                frames_done,
                frames_total,
                ..
            } if frames_done > frames_total => Err(ValidationError::InvalidEvent {
                reason: "task progress exceeds its total",
            }),
            Self::TaskCompleted {
                elapsed_seconds, ..
            } if !elapsed_seconds.is_finite() || *elapsed_seconds < 0.0 => {
                Err(ValidationError::InvalidEvent {
                    reason: "completed task elapsed time must be finite and non-negative",
                })
            }
            Self::PreviewFrameAvailable { frame, .. } => {
                if frame.composition.is_empty()
                    || frame.width == 0
                    || frame.height == 0
                    || frame.region[2] < frame.region[0]
                    || frame.region[3] < frame.region[1]
                {
                    Err(ValidationError::InvalidEvent {
                        reason: "preview notice has an invalid composition or geometry",
                    })
                } else {
                    Ok(())
                }
            }
            Self::BatchFinished {
                succeeded,
                tasks_total,
                tasks_done,
                tasks_failed,
                tasks_stopped,
                tasks_unprocessed,
                ..
            } => {
                let counted = tasks_done
                    .checked_add(*tasks_failed)
                    .and_then(|n| n.checked_add(*tasks_stopped))
                    .and_then(|n| n.checked_add(*tasks_unprocessed));
                if counted != Some(*tasks_total) || *tasks_total == 0 {
                    return Err(ValidationError::InvalidEvent {
                        reason: "batch task counts do not add up",
                    });
                }
                if *succeeded != (*tasks_done == *tasks_total) {
                    return Err(ValidationError::InvalidEvent {
                        reason: "batch success disagrees with completed task count",
                    });
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
}
