//! GIF89a. Each frame has a local adaptive palette, with entry zero reserved
//! for transparency. Dispose to background before drawing the next full frame.
use super::*;
use crate::{EncodeOutput, EncodeSettings, Encoder, EncoderFormat, VideoCodec};
use std::io::{BufWriter, Write};

pub(crate) struct Format;
impl EncoderFormat for Format {
    fn id(&self) -> &str {
        "gif"
    }
    fn supports(&self, s: &EncodeSettings) -> bool {
        matches!(s.codec, VideoCodec::Gif { .. })
    }
    fn create(&self, s: &EncodeSettings) -> Result<Box<dyn Encoder>, MediaError> {
        let VideoCodec::Gif { plays, dither } = s.codec else {
            return Err(MediaError::Unsupported("GIF".into()));
        };
        let path = &s.path;
        check_dimensions(path, s.width.into(), s.height.into())?;
        let rate = s.frame_rate;
        if s.width.max(s.height) > 65535
            || u64::from(rate.num) > 100 * u64::from(rate.den)
            || 100 * u64::from(rate.den) > 65535 * u64::from(rate.num)
        {
            return Err(MediaError::Unsupported(
                "GIF dimensions or frame delay".into(),
            ));
        }
        let mut size = [0; 4];
        size[..2].copy_from_slice(&(s.width as u16).to_le_bytes());
        size[2..].copy_from_slice(&(s.height as u16).to_le_bytes());
        let start = || -> std::io::Result<_> {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let mut out = BufWriter::new(std::fs::File::create(path)?);
            out.write_all(b"GIF89a")?;
            out.write_all(&size)?;
            out.write_all(&[0x70, 0, 0])?;
            if plays != 1 {
                out.write_all(b"!\xff\x0bNETSCAPE2.0\x03\x01")?;
                out.write_all(&plays.saturating_sub(1).to_le_bytes())?;
                out.write_all(&[0])?;
            }
            Ok(out)
        };
        let out = start().map_err(|e| MediaError::write(path, e))?;
        Ok(Box::new(Writer {
            out,
            settings: s.clone(),
            size,
            frames: 0,
            dither,
        }))
    }
}

struct Writer {
    out: BufWriter<std::fs::File>,
    settings: EncodeSettings,
    size: [u8; 4],
    frames: u64,
    dither: bool,
}
impl Encoder for Writer {
    fn settings(&self) -> &EncodeSettings {
        &self.settings
    }
    fn frames_written(&self) -> u64 {
        self.frames
    }
    fn input_format(&self) -> Option<(PixelFormat, AlphaMode)> {
        Some((
            PixelFormat::Rgba8,
            if self.settings.has_alpha() {
                AlphaMode::Straight
            } else {
                AlphaMode::Opaque
            },
        ))
    }
    fn push_frame(&mut self, frame: &CpuFrame) -> Result<(), MediaError> {
        let s = &self.settings;
        if (frame.width, frame.height) != (s.width, s.height)
            || frame.data.len() != frame.expected_len()
        {
            return Err(MediaError::Unsupported("bad GIF frame".into()));
        }
        let (format, alpha) = self.input_format().unwrap();
        let pixels = crate::export::convert_frame_cow(frame, format, alpha);
        let (palette, indices) =
            quantize(&pixels.data, s.width as usize, self.dither, s.has_alpha());
        let bytes = weezl::encode::Encoder::new(BitOrder::Lsb, 8)
            .encode(&indices)
            .map_err(|_| MediaError::Unsupported("GIF LZW".into()))?;
        // Round endpoints, not each delay, so fractional rates don't drift.
        let rate = s.frame_rate;
        let clock = |i: u64| {
            (u128::from(i) * 100 * u128::from(rate.den) + u128::from(rate.num / 2))
                / u128::from(rate.num)
        };
        let delay = (clock(self.frames + 1) - clock(self.frames)) as u16;
        let out = &mut self.out;
        let mut write = || -> std::io::Result<()> {
            out.write_all(&[0x21, 0xf9, 4, 9])?;
            out.write_all(&delay.to_le_bytes())?;
            out.write_all(&[0, 0, 0x2c, 0, 0, 0, 0])?;
            out.write_all(&self.size)?;
            out.write_all(&[0x87])?;
            out.write_all(palette.as_flattened())?;
            out.write_all(&[8])?;
            for block in bytes.chunks(255) {
                out.write_all(&[block.len() as u8])?;
                out.write_all(block)?;
            }
            out.write_all(&[0])
        };
        write().map_err(|e| MediaError::write(&s.path, e))?;
        self.frames += 1;
        Ok(())
    }
    fn finish(mut self: Box<Self>) -> Result<EncodeOutput, MediaError> {
        let path = &self.settings.path;
        self.out
            .write_all(b";")
            .and_then(|_| self.out.flush())
            .map_err(|e| MediaError::write(path, e))?;
        Ok(EncodeOutput {
            files: vec![path.clone()],
            frames: self.frames,
            stats: crate::EncodeStats {
                bytes: self.bytes_written(),
                threads: 1,
                ..Default::default()
            },
        })
    }
    fn abort(self: Box<Self>) {
        let path = self.settings.path.clone();
        drop(self);
        let _ = std::fs::remove_file(path);
    }
}

type Palette = [[u8; 3]; 256];

/// Median cut on occupied 5:5:5 cells, averaging the original 8-bit values.
/// Keep a fixed dither pattern in screen space to avoid temporal noise.
fn quantize(data: &[u8], width: usize, dither: bool, alpha: bool) -> (Palette, Vec<u8>) {
    let pixels = data.as_chunks::<4>().0;
    let key = |i: usize, p: &[u8; 4], dither: bool| {
        const BAYER: [i16; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
        let offset = if dither {
            BAYER[(i / width % 4) * 4 + i % width % 4] - 8
        } else {
            0
        };
        let q = |x: u8| ((i16::from(x) + offset).clamp(0, 255) as usize) >> 3;
        (q(p[0]) << 10) | (q(p[1]) << 5) | q(p[2])
    };
    let mut hist = vec![[0u64; 4]; 32768];
    let mut cells = Vec::new();
    let mut collect = |dither: bool, cells: &mut Vec<usize>| {
        if dither {
            hist.fill([0; 4]);
        }
        for (i, p) in pixels.iter().enumerate() {
            if alpha && p[3] < 128 {
                continue;
            }
            let cell = key(i, p, dither);
            let bin = &mut hist[cell];
            if bin[3] == 0 {
                cells.push(cell);
            }
            for c in 0..3 {
                bin[c] += u64::from(p[c]);
            }
            bin[3] += 1;
        }
    };
    collect(false, &mut cells);
    let dither = dither && cells.len() > 255;
    if dither {
        cells.clear();
        collect(true, &mut cells);
    }
    let mut palette = [[0; 3]; 256];
    let mut lut = vec![0u8; 32768];
    let mut boxes = vec![cells.as_mut_slice()];
    while boxes.len() < 255 {
        let Some((at, _)) = boxes
            .iter()
            .enumerate()
            .filter(|(_, b)| b.len() > 1)
            .max_by_key(|(_, b)| b.len())
        else {
            break;
        };
        let b = boxes.swap_remove(at);
        let channel = |i: usize, shift: u32| (i >> shift) & 31;
        let shift = [10, 5, 0]
            .into_iter()
            .max_by_key(|&s| {
                let mut range = (31, 0);
                for &i in b.iter() {
                    let c = channel(i, s);
                    range = (range.0.min(c), range.1.max(c));
                }
                range.1 - range.0
            })
            .unwrap();
        let mid = b.len() / 2;
        b.select_nth_unstable_by_key(mid, |&i| channel(i, shift));
        let (l, r) = b.split_at_mut(mid);
        boxes.extend([l, r]);
    }
    for (n, b) in boxes.into_iter().enumerate() {
        let mut sum = [0u64; 4];
        for &i in b.iter() {
            lut[i] = (n + 1) as u8;
            for (s, v) in sum.iter_mut().zip(hist[i]) {
                *s += v;
            }
        }
        if sum[3] != 0 {
            palette[n + 1] = std::array::from_fn(|c| ((sum[c] + sum[3] / 2) / sum[3]) as u8);
        }
    }
    let indices = pixels
        .iter()
        .enumerate()
        .map(|(i, p)| {
            if alpha && p[3] < 128 {
                0
            } else {
                lut[key(i, p, dither)]
            }
        })
        .collect();
    (palette, indices)
}
