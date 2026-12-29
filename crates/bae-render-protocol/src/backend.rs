//! Transport-neutral backend contract.

use crate::error::BackendError;
use crate::event::RenderEvent;
use crate::request::{BatchRequest, CancelCommand};

/// Optional transports a backend can advertise. A plain control-only backend
/// leaves the default (`false`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BackendCapabilities {
    /// The backend can deliver preview pixels out of band from the JSON
    /// control channel. Requests with `options.preview_output == true` are
    /// rejected before submission when this is false.
    pub preview_side_channel: bool,
}

/// What an in-process adapter and an out-of-process adapter implement alike.
///
/// Calls are synchronous and non-blocking: `try_recv` returns promptly with
/// `None` when no event is ready. A process adapter can write commands to its
/// transport and buffer decoded events internally; an in-process adapter can
/// forward the existing worker's feedback through a queue or channel.
///
/// The implementation owns all runtime state (GPU, project, threads, locks,
/// pipes). None of it appears in protocol DTOs. Rendering, output encoding,
/// skip-existing claims and render-log files are worker work. Queue status,
/// wake/attention, completion notifications, the completion sound and
/// Post-Render actions (Import, ImportReplace, SetProxy) are parent work.
pub trait RenderBackend {
    fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities::default()
    }

    /// Freeze `request` as one active batch.
    ///
    /// A valid request is rejected with [`BackendError::Protocol`] when it
    /// fails [`BatchRequest::validate`]. Only one batch is active at a time;
    /// submitting another before `BatchFinished` was emitted returns
    /// [`BackendError::Busy`]. If `preview_output` is requested without
    /// [`BackendCapabilities::preview_side_channel`], returns
    /// [`BackendError::UnsupportedFeature`]. On error no batch is started.
    ///
    /// Once accepted, the batch stays fixed: later project edits, queue
    /// additions or output-setting edits do not alter it. The worker starts
    /// tasks in request order.
    fn submit_batch(&mut self, request: BatchRequest) -> Result<(), BackendError>;

    /// Request cooperative cancellation. This call never waits for rendering
    /// and never rolls back files. A valid command for an unknown or finished
    /// batch/task is accepted as a no-op; malformed commands or an unsupported
    /// protocol version return [`BackendError::Protocol`].
    ///
    /// `CancelTarget::Batch` mirrors Stop: in-flight work stops as soon as it
    /// can preserve completed/in-flight output, later tasks are not started
    /// and emit no terminal task event, and `BatchFinished.succeeded` is
    /// false. `CancelTarget::Task` mirrors canceling one item: the task ends
    /// as `TaskStopped` (zero progress if it had not started), while other
    /// tasks keep running and may complete.
    fn cancel(&mut self, command: CancelCommand) -> Result<(), BackendError>;

    /// Receive the next ordered worker event without blocking.
    ///
    /// At most one event is returned per call. Decode/version/semantic errors
    /// surface as [`BackendError::Protocol`]; a closed transport surfaces as
    /// [`BackendError::Transport`] or `None` once drained, according to the
    /// adapter. Events must satisfy the ordering contract documented on
    /// [`crate::RenderEventKind`].
    fn try_recv(&mut self) -> Result<Option<RenderEvent>, BackendError>;
}
