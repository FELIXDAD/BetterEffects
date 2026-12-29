//! Versioned contract between the render-queue host and a render worker.
//!
//! The crate deliberately contains plain data and transport-neutral traits
//! only. It does not know about a `bae_render_queue::QueueItem`, a `Stage`,
//! Loro, `GpuContext`, source providers, effect registries, callbacks or UI
//! resources.
//!
//! # Wire model
//!
//! [`BatchRequest`] freezes a batch into concrete tasks. The parent resolves
//! template names, output folders/extensions and per-item preferences before
//! submitting it. [`CancelCommand`] stops a batch or one task. The worker
//! answers with [`RenderEvent`] values on the same ordered control channel.
//!
//! Control frames are length-prefixed UTF-8 JSON (`u32` little-endian length,
//! then the JSON payload) and capped at [`MAX_FRAME_BYTES`]. Unknown protocol
//! versions and malformed frames are typed errors, not events: a v1 decoder
//! cannot safely interpret a future peer's message.
//!
//! # Process boundary
//!
//! Project content is not sent as JSON. [`ProjectSource`] is either a saved
//! project or an immutable prepared snapshot artifact with a digest. A live
//! `PreviewSnapshot` (Loro mirrors in memory) cannot be represented by this
//! crate until a producer writes and a worker reads
//! [`SnapshotFormat::LoroSnapshotBundleV1`]; that codec is intentionally absent
//! in this phase.
//!
//! Preview pixels are also outside the JSON contract.
//! [`RenderEventKind::PreviewFrameAvailable`] is a metadata-only notice for a
//! bounded out-of-band preview channel advertised by
//! [`BackendCapabilities::preview_side_channel`].

mod backend;
mod codec;
mod error;
mod event;
mod ids;
mod request;

pub use backend::{BackendCapabilities, RenderBackend};
pub use codec::{
    MAX_FRAME_BYTES, decode_cancel, decode_event, decode_request, encode_cancel, encode_event,
    encode_request, read_cancel, read_event, read_frame, read_frame_with_limit, read_request,
    write_cancel, write_event, write_frame, write_frame_with_limit, write_request,
};
pub use error::{BackendError, FrameError, ProtocolError, UnsupportedFeature, ValidationError};
pub use event::{
    FailureKind, PreviewFrameNotice, RenderEvent, RenderEventKind, RenderWarning, TaskFailure,
    WarningKind,
};
pub use ids::{BatchId, Flicks, PROTOCOL_VERSION, ProtocolVersion, TaskId};
pub use request::{
    AudioSettings, BatchExecutionOptions, BatchRequest, CancelCommand, CancelTarget, Channels,
    ContentDigest, DigestAlgorithm, FrameRate, LayerQualityMode, LayerSwitches, LogMode,
    OutputAudio, OutputFormat, OutputGeometry, OutputModule, ProjectSnapshot, ProjectSource,
    ProxyUse, RenderTask, ResolutionMode, SnapshotFormat, SwitchUse,
};
