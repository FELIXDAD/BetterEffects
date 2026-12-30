//! Premiere projects (`.prproj`) read into one representation of an edit ([`timeline`]), and a
//! sequence of it, or some clips of one, as a comp, the way After Effects makes one when it imports
//! a Premiere project. BAE's panel in Premiere ([`panel`], `bridges/pr`) hands clips over with it.
//!
//! ```text
//! .prproj ──► Timeline ──► a comp (an interchange document) ──ae import──► Stage
//! ```
//!
//! - [`timeline`]: sequences, tracks, clips, transitions, markers, keys.
//! - [`prproj`]: the reader.
//! - [`to_comps`]: the sequences as the comps, footage and folders of an AE project, in the
//!   document `bae-interop-ae` imports. So footage is found again, effects get BAE's parameters
//!   and what did not map is reported the way it is for an `.aep`.
//! - [`ImportTimeline`] (`timeline.import`): a file into the open project as one undo step.
//!
//! No GPU, window or platform dependencies.

mod command;
mod curve;
mod decibels;
mod items;
mod linked;
pub mod panel;
mod part;
pub mod prproj;
pub mod timeline;
mod to_comp;

pub use command::{ImportTimeline, ImportTimelineParams, Imported, plan, register_commands};
pub use part::{ClipKind, ClipPlace};
pub use timeline::Timeline;
pub use to_comp::{Choice, to_comps};

/// Why a project could not be read.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("cannot read {path}: {source}")]
    Io {
        path: std::path::PathBuf,
        source: std::io::Error,
    },
    #[error("{0}")]
    Format(String),
    #[error("there is no sequence in it")]
    NoSequence,
}

impl From<Error> for bae_model::CommandError {
    fn from(e: Error) -> Self {
        bae_model::CommandError::Failed(e.to_string())
    }
}

/// Reads a project.
pub fn read(path: &std::path::Path) -> Result<Timeline, Error> {
    let bytes = std::fs::read(path).map_err(|source| Error::Io {
        path: path.to_owned(),
        source,
    })?;
    let mut t = read_bytes(&bytes)?;
    if t.name.is_empty()
        && let Some(stem) = path.file_stem()
    {
        t.name = stem.to_string_lossy().into_owned();
    }
    Ok(t)
}

pub fn read_bytes(bytes: &[u8]) -> Result<Timeline, Error> {
    if !prproj::is_prproj(bytes) {
        return Err(Error::Format("not a Premiere project".into()));
    }
    let t = prproj::read(bytes)?;
    if t.sequences.is_empty() {
        return Err(Error::NoSequence);
    }
    Ok(t)
}
