//! Anonymous, read-only counts for a memory report. Do not copy any project
//! text into this structure, including unrecognized four-character tags.

use super::{DEEPEST, Fields, open_comps::Raw, update::body};

/// All sizes are in bytes. Lists and their children are never added together.
#[derive(Default, serde::Serialize)]
pub struct Inventory {
    file_bytes: usize,
    compositions: usize,
    layers: usize,
    footage_and_solids: usize,
    effects: usize,
    strokes: usize,
    keyframes: u64,
    keyframe_bytes: usize,
    /// Raw effect payload, before the native document encodes its history.
    pub effect_state_bytes: usize,
    largest_image_pixels: u64,
    largest_block_bytes: usize,
}

impl Inventory {
    /// Walk borrowed RIFX slices, without constructing prims or decoding images.
    pub fn measure(file: &[u8]) -> Option<Self> {
        let mut report = Self {
            file_bytes: file.len(),
            ..Self::default()
        };
        report.count(body(file).ok()?, 0, b"Egg!")?;
        Some(report)
    }

    fn count(&mut self, data: &[u8], depth: usize, parent: &[u8]) -> Option<()> {
        if depth > DEEPEST {
            return None;
        }
        let mut chunks = Raw(data);
        for c in chunks.by_ref() {
            if c.tag == b"LIST" {
                let kind = c.data.get(..4)?;
                match kind {
                    b"Layr" => self.layers += 1,
                    b"sspc" => self.effects += 1,
                    b"list" if parent == b"tdbs" => {
                        for key in Raw(&c.data[4..]) {
                            match key.tag {
                                b"lhd3" => self.keyframes += u64::from(Fields(key.data).u32(8)?),
                                b"ldat" => self.keyframe_bytes += key.data.len(),
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
                if kind != b"btdk" && !(depth == 0 && kind == b"LRdr") {
                    self.count(&c.data[4..], depth + 1, kind)?;
                    continue;
                }
            }
            self.largest_block_bytes = self.largest_block_bytes.max(c.data.len());
            let fields = Fields(c.data);
            let pixels = match c.tag {
                b"cdta" => {
                    self.compositions += 1;
                    u64::from(fields.u16(140)?) * u64::from(fields.u16(142)?)
                }
                b"sspc" if parent == b"Pin " => {
                    self.footage_and_solids += 1;
                    u64::from(fields.u32(30)?) * u64::from(fields.u32(34)?)
                }
                b"pnta" => {
                    self.strokes += 1;
                    0
                }
                b"sdat" => {
                    self.effect_state_bytes += c.data.len();
                    0
                }
                _ => 0,
            };
            self.largest_image_pixels = self.largest_image_pixels.max(pixels);
        }
        chunks.0.is_empty().then_some(())
    }
}
