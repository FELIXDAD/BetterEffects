use std::fmt;
use std::io;

use crate::ids::{BatchId, PROTOCOL_VERSION, ProtocolVersion, TaskId};

/// Failure of the bounded frame layer.
#[derive(Debug)]
pub enum FrameError {
    Io(io::Error),
    FrameTooLarge { length: usize, limit: usize },
    EmptyFrame,
    Truncated { expected: usize, actual: usize },
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "frame I/O error: {error}"),
            Self::FrameTooLarge { length, limit } => {
                write!(f, "frame of {length} bytes exceeds the {limit}-byte limit")
            }
            Self::EmptyFrame => f.write_str("empty frames are not valid protocol messages"),
            Self::Truncated { expected, actual } => {
                write!(
                    f,
                    "truncated frame: expected {expected} bytes, received {actual}"
                )
            }
        }
    }
}

impl std::error::Error for FrameError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for FrameError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// Semantically invalid request, command, event or protocol version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ValidationError {
    UnsupportedVersion {
        found: u16,
        supported: u16,
    },
    EmptyField {
        field: &'static str,
    },
    EmbeddedNul {
        field: &'static str,
    },
    PathNotAbsolute {
        field: &'static str,
    },
    EmptyBatch,
    DuplicateTaskId {
        task_id: TaskId,
    },
    InvalidCompositionPath {
        task_id: TaskId,
    },
    InvalidFrameRate {
        task_id: TaskId,
        field: &'static str,
    },
    NegativeDuration {
        task_id: TaskId,
        field: &'static str,
    },
    NoOutputs {
        task_id: TaskId,
    },
    InvalidArtifact {
        field: &'static str,
    },
    InvalidOutput {
        task_id: TaskId,
        output_index: usize,
        reason: &'static str,
    },
    InvalidEvent {
        reason: &'static str,
    },
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedVersion { found, supported } => {
                write!(
                    f,
                    "protocol version {found} is not supported; expected {supported}"
                )
            }
            Self::EmptyField { field } => write!(f, "`{field}` must not be empty"),
            Self::EmbeddedNul { field } => write!(f, "`{field}` contains a NUL byte"),
            Self::PathNotAbsolute { field } => {
                write!(f, "`{field}` must be an absolute path")
            }
            Self::EmptyBatch => f.write_str("a render batch must contain at least one task"),
            Self::DuplicateTaskId { task_id } => {
                write!(f, "task {task_id} is listed more than once")
            }
            Self::InvalidCompositionPath { task_id } => {
                write!(f, "task {task_id} has an invalid composition prim path")
            }
            Self::InvalidFrameRate { task_id, field } => {
                write!(f, "task {task_id} has an invalid frame rate in `{field}`")
            }
            Self::NegativeDuration { task_id, field } => {
                write!(f, "task {task_id} has a negative duration in `{field}`")
            }
            Self::NoOutputs { task_id } => {
                write!(f, "task {task_id} must contain at least one output module")
            }
            Self::InvalidArtifact { field } => {
                write!(f, "prepared snapshot artifact has an invalid `{field}`")
            }
            Self::InvalidOutput {
                task_id,
                output_index,
                reason,
            } => write!(f, "task {task_id} output module {output_index}: {reason}"),
            Self::InvalidEvent { reason } => write!(f, "invalid render event: {reason}"),
        }
    }
}

impl std::error::Error for ValidationError {}

/// Codec, framing or protocol-version error.
#[derive(Debug)]
pub enum ProtocolError {
    Frame(FrameError),
    Json(serde_json::Error),
    MissingVersion,
    InvalidVersionField,
    Validation(ValidationError),
}

impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Frame(error) => error.fmt(f),
            Self::Json(error) => write!(f, "invalid protocol JSON: {error}"),
            Self::MissingVersion => f.write_str("protocol message has no `protocol` field"),
            Self::InvalidVersionField => {
                f.write_str("protocol message has a non-u16 `protocol` field")
            }
            Self::Validation(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for ProtocolError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Frame(error) => Some(error),
            Self::Json(error) => Some(error),
            Self::Validation(error) => Some(error),
            _ => None,
        }
    }
}

impl From<FrameError> for ProtocolError {
    fn from(error: FrameError) -> Self {
        Self::Frame(error)
    }
}

impl From<ValidationError> for ProtocolError {
    fn from(error: ValidationError) -> Self {
        Self::Validation(error)
    }
}

/// Capability a backend must advertise before a batch may ask for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnsupportedFeature {
    /// `Preview output during render queue output` needs a bounded,
    /// out-of-band pixel channel, not inline JSON.
    PreviewOutput,
}

impl fmt::Display for UnsupportedFeature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PreviewOutput => {
                f.write_str("preview output needs an out-of-band preview channel")
            }
        }
    }
}

impl std::error::Error for UnsupportedFeature {}

/// Transport-neutral failure from a [`crate::RenderBackend`].
#[derive(Debug)]
pub enum BackendError {
    Protocol(ProtocolError),
    Busy { active_batch: BatchId },
    UnsupportedFeature(UnsupportedFeature),
    Transport(String),
}

impl fmt::Display for BackendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Protocol(error) => error.fmt(f),
            Self::Busy { active_batch } => {
                write!(f, "batch {active_batch} is still active")
            }
            Self::UnsupportedFeature(feature) => feature.fmt(f),
            Self::Transport(message) => write!(f, "render backend transport error: {message}"),
        }
    }
}

impl std::error::Error for BackendError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Protocol(error) => Some(error),
            Self::UnsupportedFeature(feature) => Some(feature),
            _ => None,
        }
    }
}

impl From<ProtocolError> for BackendError {
    fn from(error: ProtocolError) -> Self {
        Self::Protocol(error)
    }
}

impl From<ValidationError> for BackendError {
    fn from(error: ValidationError) -> Self {
        Self::Protocol(ProtocolError::Validation(error))
    }
}

pub(crate) fn check_version(version: ProtocolVersion) -> Result<(), ValidationError> {
    if version.is_supported() {
        Ok(())
    } else {
        Err(ValidationError::UnsupportedVersion {
            found: version.get(),
            supported: PROTOCOL_VERSION,
        })
    }
}
