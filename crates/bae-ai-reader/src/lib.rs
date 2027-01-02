//! Decode Illustrator documents, clipboard entries and PDF pages.
//! Import planning, commands and the footage cache live in `bae-interop-ai`.

mod bridge;
pub mod clip;
pub mod doc;
mod error;
mod inks;
pub mod native;
mod pdf;
pub mod unlike;

use std::path::Path;

pub use bridge::{BRIDGE_FORMAT, BridgeOptions, read_bridge, read_bridge_with};
pub use doc::{
    AiDocument, AiEffect, AiGroup, AiImage, AiItem, AiLayer, AiLight, AiMask, AiPath, AiText,
    AiTextPath, AiTile, Artboard, SourceFormat,
};
pub use error::Error;
pub use native::Board;
pub use pdf::draw::{Lack, Layer, Layers, Page};
pub use pdf::read_pdf;
pub use unlike::{Difference, Unlike};

/// What a file looks like, from its first bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    /// PDF, including Illustrator files saved with PDF compatibility.
    Pdf,
    /// An Illustrator file saved without PDF compatibility (PostScript-based,
    /// Illustrator 8 and older, or "Create PDF Compatible File" off).
    LegacyAi,
    /// JSON from the Illustrator bridge script.
    Bridge,
    Unknown,
}

/// Format detection from the first bytes of a file.
pub fn sniff(bytes: &[u8]) -> FileKind {
    let head = &bytes[..bytes.len().min(1024)];
    let find = |needle: &[u8]| head.windows(needle.len()).any(|w| w == needle);
    if find(b"%PDF-") {
        return FileKind::Pdf;
    }
    if head.starts_with(b"%!PS-Adobe") {
        return FileKind::LegacyAi;
    }
    let text = head.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(head);
    let trimmed = text.trim_ascii_start();
    if trimmed.starts_with(b"{") && find(b"bae-ai") {
        return FileKind::Bridge;
    }
    FileKind::Unknown
}

/// Reads an Illustrator, PDF or bridge file.
pub fn read_document(path: &Path) -> Result<AiDocument, Error> {
    let bytes = std::fs::read(path).map_err(|source| Error::Io {
        path: path.to_owned(),
        source,
    })?;
    let name = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    read_bytes(&name, &bytes)
}

/// Draws an Illustrator or PDF file as it looks: its first page (artboard), by the
/// PDF in it.
pub fn draw_page(path: &Path) -> Result<Page, Error> {
    let bytes = std::fs::read(path).map_err(|source| Error::Io {
        path: path.to_owned(),
        source,
    })?;
    match sniff(&bytes) {
        FileKind::Pdf => pdf::draw::first_page(&bytes),
        _ => read_bytes("", &bytes).map(|_| Page::default()),
    }
}

/// Draws each layer of an Illustrator or PDF file alone, reading the file once: those of its
/// first page, or of page `number` (0 the first) where it has as many. A file without layers
/// has none.
pub fn draw_layers(path: &Path, number: u32) -> Result<Layers, Error> {
    let bytes = std::fs::read(path).map_err(|source| Error::Io {
        path: path.to_owned(),
        source,
    })?;
    match sniff(&bytes) {
        FileKind::Pdf => pdf::draw::layers(&bytes, number as usize),
        _ => Ok(Layers::default()),
    }
}

/// The artwork of a footage item of `path` in layers and paths: its first artboard, or what
/// `layer` has of it; and where the item's upper left corner is on the artboard.
pub fn read_artwork(
    path: &Path,
    layer: Option<&bae_model::art_layer::ArtLayer>,
) -> Result<(Artboard, [f64; 2]), Error> {
    let found = match layer {
        None => {
            let artboards = read_document(path)?.artboards;
            artboards.into_iter().next().map(|a| (a, [0.0; 2]))
        }
        Some(layer) => {
            let bytes = std::fs::read(path).map_err(|source| Error::Io {
                path: path.to_owned(),
                source,
            })?;
            pdf::read_layer(&bytes, layer)?
        }
    };
    found.ok_or_else(|| Error::Malformed("no such artboard or layer".into()))
}

/// Reads a document from memory; `name` becomes the document name.
pub fn read_bytes(name: &str, bytes: &[u8]) -> Result<AiDocument, Error> {
    match sniff(bytes) {
        FileKind::Pdf => pdf::read_pdf(name, bytes),
        FileKind::Bridge => read_bridge(name, bytes),
        FileKind::LegacyAi => Err(Error::Unsupported(
            "Illustrator files saved without PDF compatibility (re-save with \"Create PDF Compatible File\")"
                .into(),
        )),
        FileKind::Unknown => Err(Error::UnknownFormat(name.to_owned())),
    }
}
