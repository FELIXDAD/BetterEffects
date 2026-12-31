//! A small ARGB view of an already mapped output. Padding never becomes
//! part of the picture. The original mapping stays with the encoder.
use super::{MappedFrame, ReadbackFormat};

impl MappedFrame {
    /// A preview for an export monitor, bounded to 128 pixels per side.
    pub fn thumbnail(&self) -> Option<(u32, u32, Vec<u8>)> {
        let image = self.staging.as_ref()?.buffer.get_mapped_range(..).ok()?;
        downsample(
            &image,
            self.width,
            self.height,
            self.padded_bytes_per_row as usize,
            self.format,
        )
    }
}

fn downsample(
    src: &[u8],
    w: u32,
    h: u32,
    stride: usize,
    format: ReadbackFormat,
) -> Option<(u32, u32, Vec<u8>)> {
    let bpp = format.bytes_per_pixel() as usize;
    let active = (w as usize).checked_mul(bpp)?;
    if w == 0
        || h == 0
        || active > stride
        || ((h - 1) as usize)
            .checked_mul(stride)?
            .checked_add(active)?
            > src.len()
    {
        return None;
    }
    let scale = 128.0 / f64::from(w.max(h).max(128));
    let side = |n| (f64::from(n) * scale).round().max(1.0) as u32;
    let (width, height) = (side(w), side(h));
    let mut out = Vec::with_capacity((width * height * 4) as usize);
    let at = |i: u32, n: u32, size: u32| {
        ((u64::from(i * 2 + 1) * u64::from(size)) / u64::from(n * 2)) as usize
    };
    for y in 0..height {
        let row = at(y, height, h) * stride;
        for x in 0..width {
            let begin = row + at(x, width, w) * bpp;
            let p = &src[begin..begin + bpp];
            let byte = |f: f32| (f * 255.).round() as u8;
            let rgba = match format {
                ReadbackFormat::Rgba8 => [p[0], p[1], p[2], p[3]],
                ReadbackFormat::Bgra8 => [p[2], p[1], p[0], p[3]],
                ReadbackFormat::Rgba16Float => std::array::from_fn(|i| {
                    byte(half::f16::from_ne_bytes([p[2 * i], p[2 * i + 1]]).to_f32())
                }),
                ReadbackFormat::Rgba32Float => std::array::from_fn(|i| {
                    byte(f32::from_ne_bytes(p[i * 4..i * 4 + 4].try_into().unwrap()))
                }),
            };
            let [r, g, b, a] = rgba;
            out.extend_from_slice(&[a, r, g, b]);
        }
    }
    Some((width, height, out))
}

#[test]
fn preview_reads_the_output_rows_and_clamps_float_channels() {
    use ReadbackFormat::*;
    let src = [1, 2, 3, 4, 0, 0, 0, 0, 5, 6, 7, 8];
    assert_eq!(
        downsample(&src, 1, 2, 8, Bgra8),
        Some((1, 2, vec![4, 3, 2, 1, 8, 7, 6, 5]))
    );
    assert!(downsample(&src[..11], 1, 2, 8, Rgba8).is_none());
    let rgba = [2.0_f32, -1., 0.5, 1.];
    let full = rgba.map(f32::to_ne_bytes).concat();
    let half = rgba.map(|v| half::f16::from_f32(v).to_ne_bytes()).concat();
    for (bytes, format) in [(full, Rgba32Float), (half, Rgba16Float)] {
        assert_eq!(
            downsample(&bytes, 1, 1, bytes.len(), format),
            Some((1, 1, vec![255, 255, 0, 128]))
        );
    }
    let (w, h, p) = downsample(&vec![1; 1024 * 2], 256, 2, 1024, Rgba8).unwrap();
    assert_eq!((w, h, p.len()), (128, 1, 512));
}
