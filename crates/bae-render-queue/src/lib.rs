//! Headless render queue runtime.
//!
//! This crate owns the queue data model, its state machine and the background
//! export pipeline. It deliberately has no `egui`, `bae-ui`, panel, window or
//! project-file UI dependency: `bae-ui-motion` is an adapter that gathers app
//! resources, translates messages, paints the panel and re-exports the API
//! under `bae_ui_motion::render_queue`.

mod claims;
pub mod fonts_used;
mod logging;
mod model;
mod naming;
pub mod preview_snapshot;
mod queue;
mod worker;

pub use logging::*;
pub use model::*;
pub use naming::Naming;
pub use queue::*;
pub use worker::*;

#[cfg(test)]
mod tests;
