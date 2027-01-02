//! Adobe Illustrator interchange (workstream 16).
//!
//! ```text
//! .ai (PDF compatible) / .pdf ──┐
//! bridges/ai export JSON ───────┼─► AiDocument ──plan_import──► CommandBatch ──execute──► Stage
//! clipboard (PDF / SVG) ────────┘   (doc.rs)     (import.rs)     (batch.rs)    (one undo step)
//! ```
//!
//! - [`AiDocument`]: what every reader produces — artboards, layers, groups,
//!   (compound) paths with bae-vector paints, point text — in artboard space.
//! - [`plan_import`]: the AE-style conversion ("Import as Composition" +
//!   "Create Shapes from Vector Layer"): a comp per artboard, a shape layer per
//!   Illustrator layer. Read only; returns an [`ImportPlan`] whose
//!   [`CommandBatch`] uses only `prim.create` / `attr.set` and runs as one
//!   undo step.
//! - [`import_ai`]: read a file and plan its import.
//! - [`ImportAi`] (`ai.import`): the same as a command, for menus and agents.
//!
//! Readers: `.ai` (PDF compatible) and PDF files are read by the built-in PDF
//! reader (`bae-ai-reader`, no external PDF library). The bridge JSON written by
//! `bridges/ai/bae-ai-export.jsx` in Illustrator (layer, group and artboard
//! names, locks, symbols: what the PDF does not carry) is read by
//! [`read_bridge`]. What Illustrator copied is read by
//! [`read_clipboard`] and pasted as layers ([`artwork_layers`]). Exports (PDF, SVG,
//! the Illustrator rebuild script) come later.
//!
//! No GPU, window or platform dependencies.

mod batch;
mod command;
mod import;
mod paste;
#[cfg(feature = "render")]
mod reading;
#[cfg(feature = "render")]
pub mod render;

pub use bae_ai_reader::{
    AiDocument, AiEffect, AiGroup, AiImage, AiItem, AiLayer, AiLight, AiMask, AiPath, AiText,
    AiTextPath, AiTile, Artboard, BRIDGE_FORMAT, Board, BridgeOptions, Difference, Error, FileKind,
    Lack, Layer, Layers, Page, SourceFormat, Unlike, draw_layers, draw_page, read_artwork,
    read_bridge, read_bridge_with, read_bytes, read_document, sniff,
};
pub use batch::{BatchStep, CommandBatch};
pub use command::{ImportAi, ImportAiParams, register_commands};
pub use import::{
    ARTBOARDS_FOLDER, ATTR_ARTBOARD, COMPS_FOLDER, ImportOptions, ImportPlan, ImportReport,
    TextMode, ae_gradient_colors, blend_token, plan_import, write_vector_contents,
};
pub use paste::{
    Artwork, Copied, Fit, LAYERS_OF_ARTWORK, NestedComp, Pictures, Piece, Placing, artwork_layers,
    read_clipboard, read_native,
};
