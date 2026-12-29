//! Writers of the still formats that After Effects has beside PNG, TIFF, JPEG, Targa and
//! OpenEXR: DPX, Photoshop, SGI, Maya IFF and Radiance. As After Effects 26.2.1 writes them; each
//! takes the pixels of a frame, RGBA from the first row on, in the machine's byte order.

/// What the numbers of a frame are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Samples {
    U8,
    U16,
    F32,
}

impl Samples {
    fn bytes(self) -> usize {
        match self {
            Self::U8 => 1,
            Self::U16 => 2,
            Self::F32 => 4,
        }
    }
}

pub(crate) struct Picture<'a> {
    pub pixels: &'a [u8],
    pub width: u32,
    pub height: u32,
    pub samples: Samples,
    pub alpha: bool,
}

impl Picture<'_> {
    fn channels(&self) -> usize {
        if self.alpha { 4 } else { 3 }
    }

    fn row(&self, y: usize) -> &[u8] {
        let length = self.width as usize * 4 * self.samples.bytes();
        &self.pixels[y * length..][..length]
    }

    /// The samples of `channel` in row `y`, the high byte of each first.
    fn plane(&self, y: usize, channel: usize, out: &mut Vec<u8>) {
        let size = self.samples.bytes();
        let pixels = self.row(y).chunks_exact(4 * size);
        match size {
            1 => out.extend(pixels.map(|p| p[channel])),
            2 => out.extend(pixels.flat_map(|p| {
                let at = channel * 2;
                u16::from_ne_bytes([p[at], p[at + 1]]).to_be_bytes()
            })),
            _ => out.extend(pixels.flat_map(|p| {
                let at = channel * 4;
                u32::from_ne_bytes([p[at], p[at + 1], p[at + 2], p[at + 3]]).to_be_bytes()
            })),
        }
    }
}

/// Runs and single values of `line`, `size` bytes each: `out` gets the number and either the one
/// value of a run or all of them; no more than `most` at once.
fn packets(line: &[u8], size: usize, most: usize, mut out: impl FnMut(usize, bool, &[u8])) {
    let mut rest = line;
    while let Some(first) = rest.get(..size) {
        let values = || rest.chunks_exact(size).take(most);
        let same = values().take_while(|v| *v == first).count();
        // Two alike between others are cheaper left with them.
        if same > 2 || same * size == rest.len() {
            out(same, true, first);
            rest = &rest[same * size..];
            continue;
        }
        let mut n = same;
        while n < most && n * size < rest.len() {
            let at = |i: usize| rest.get(i * size..(i + 1) * size);
            if at(n + 2).is_some() && at(n) == at(n + 1) && at(n) == at(n + 2) {
                break;
            }
            n += 1;
        }
        out(n, false, &rest[..n * size]);
        rest = &rest[n * size..];
    }
}

/// Silicon Graphics, run-length coded: a plane after the other, each from its last row on.
pub(crate) fn sgi(picture: &Picture<'_>) -> Vec<u8> {
    let (height, size) = (picture.height as usize, picture.samples.bytes().min(2));
    let mut out = vec![0; 512];
    out[..4].copy_from_slice(&[1, 0xda, 1, size as u8]);
    let sizes = [3, picture.width, picture.height, picture.channels() as u32];
    for (to, n) in out[4..12].as_chunks_mut::<2>().0.iter_mut().zip(sizes) {
        *to = (n as u16).to_be_bytes();
    }
    out[16..20].copy_from_slice(&if size == 1 { 255_u32 } else { 65_535 }.to_be_bytes());
    out[24..37].copy_from_slice(b"BetterEffects");
    // Where each row begins, and how long it is.
    let rows = height * picture.channels();
    out.resize(512 + rows * 8, 0);
    let mut line = Vec::new();
    for row in 0..rows {
        let start = out.len();
        line.clear();
        picture.plane(height - 1 - row % height, row / height, &mut line);
        packets(&line, size, 127, |n, run, values| {
            let head = n as u8 | if run { 0 } else { 0x80 };
            out.extend(std::iter::repeat_n(0, size - 1).chain([head]));
            out.extend(values);
        });
        out.extend(std::iter::repeat_n(0, size));
        let length = out.len() - start;
        for (table, n) in [(0, start), (rows, length)] {
            out[512 + (table + row) * 4..][..4].copy_from_slice(&(n as u32).to_be_bytes());
        }
    }
    out
}

/// Photoshop with the picture alone, not compressed, alpha as a fourth channel.
pub(crate) fn photoshop(picture: &Picture<'_>) -> Vec<u8> {
    let bits = picture.samples.bytes() as u16 * 8;
    let mut out = b"8BPS\0\x01\0\0\0\0\0\0".to_vec();
    out.extend((picture.channels() as u16).to_be_bytes());
    out.extend(picture.height.to_be_bytes());
    out.extend(picture.width.to_be_bytes());
    out.extend(bits.to_be_bytes());
    // RGB, and how it is shown.
    out.extend([0, 3]);
    let shown = match picture.samples {
        Samples::F32 => shown_as_it_is(),
        _ => Vec::new(),
    };
    out.extend((shown.len() as u32).to_be_bytes());
    out.extend(shown);
    let resources: &[u8] = match picture.alpha {
        // The name of the fourth channel.
        true => b"8BIM\x03\xee\0\0\0\0\0\x08\x07Alpha 1",
        false => &[],
    };
    out.extend((resources.len() as u32).to_be_bytes());
    out.extend(resources);
    // No layers; not compressed.
    out.extend([0; 6]);
    out.reserve(picture.pixels.len());
    for channel in 0..picture.channels() {
        for y in 0..picture.height as usize {
            picture.plane(y, channel, &mut out);
        }
    }
    out
}

/// A file of 32 bits has to say how its light is brought down to the screen's (After Effects
/// does not open one without): a straight curve, no exposure, gamma 1.
fn shown_as_it_is() -> Vec<u8> {
    let mut out = b"hdrt".to_vec();
    out.extend(3_u32.to_be_bytes());
    out.extend(0.23_f32.to_be_bytes());
    out.extend(2_u32.to_be_bytes());
    // The curve, by its name and its two points.
    let name = "Linear\0";
    out.extend((name.len() as u32).to_be_bytes());
    out.extend(name.encode_utf16().flat_map(u16::to_be_bytes));
    let points: [u16; 6] = [2, 2, 0, 0, 255, 255];
    out.extend(points.iter().flat_map(|v| v.to_be_bytes()));
    out.extend([1, 1, 0, 0, 0, 0, 0, 0, 0, 0]);
    out.extend(16_f32.to_be_bytes());
    out.extend([0, 0, 0, 1, 0, 0, 0, 0]);
    out.extend(1_f32.to_be_bytes());
    out.extend(b"hdra\0\0\0\x06\0\0\0\0");
    for v in [20_f32, 30.0, 0.0, 0.0, 1.0, 0.0] {
        out.extend(v.to_be_bytes());
    }
    out.extend([0; 2]);
    out
}

/// Radiance: a shared exponent for the three colours, each row coded by its planes.
pub(crate) fn radiance(picture: &Picture<'_>) -> Vec<u8> {
    let (width, height) = (picture.width as usize, picture.height as usize);
    let mut out = b"#?RADIANCE\n# Made with BetterEffects\nFORMAT=32-bit_rle_rgbe\n\n".to_vec();
    out.extend(format!("-Y {height} +X {width}\n").into_bytes());
    let mut planes = vec![Vec::with_capacity(width); 4];
    for y in 0..height {
        planes.iter_mut().for_each(Vec::clear);
        for pixel in picture.row(y).as_chunks::<16>().0 {
            let float = |i: usize| f32::from_ne_bytes([0, 1, 2, 3].map(|k| pixel[i * 4 + k]));
            for (plane, byte) in planes.iter_mut().zip(rgbe([float(0), float(1), float(2)])) {
                plane.push(byte);
            }
        }
        // Only rows of these lengths can be coded.
        if !(8..32_768).contains(&width) {
            (0..width).for_each(|x| out.extend(planes.iter().map(|plane| plane[x])));
            continue;
        }
        out.extend([2, 2, (width >> 8) as u8, width as u8]);
        for plane in &planes {
            packets(plane, 1, 127, |n, run, values| {
                out.push(n as u8 + if run { 128 } else { 0 });
                out.extend(values);
            });
        }
    }
    out
}

fn rgbe(rgb: [f32; 3]) -> [u8; 4] {
    let rgb = rgb.map(|v| if v.is_finite() { v.max(0.0) } else { 0.0 });
    let most = rgb[0].max(rgb[1]).max(rgb[2]);
    if most < 1e-32 {
        return [0; 4];
    }
    // `most` is less than 2 to the power of this, and at least half of it.
    let mut exponent = most.log2().floor() as i32 + 1;
    let scale = |exponent: i32| 256.0 * (-exponent as f32).exp2();
    if most * scale(exponent) >= 256.0 {
        exponent += 1;
    }
    let exponent = exponent.min(127);
    let [r, g, b] = rgb.map(|v| (v * scale(exponent)) as u8);
    [r, g, b, (exponent + 128) as u8]
}

/// Maya IFF: tiles from the lower left corner on, run-length coded where that is shorter.
pub(crate) fn iff(picture: &Picture<'_>) -> Vec<u8> {
    const TILE: usize = 64;
    let (width, height) = (picture.width as usize, picture.height as usize);
    let (size, channels) = (picture.samples.bytes().min(2), picture.channels());
    let starts = |length: usize| (0..length).step_by(TILE);
    let tiles = (starts(width).count() * starts(height).count()) as u16;
    let mut header = Vec::new();
    header.extend(picture.width.to_be_bytes());
    header.extend(picture.height.to_be_bytes());
    // Square pixels; RGB, and alpha; bytes less one; tiles; run-length coded; where it begins.
    let flags = if picture.alpha { 3 } else { 1 };
    header.extend([0, 1, 0, 1, 0, 0, 0, flags, 0, size as u8 - 1]);
    header.extend(tiles.to_be_bytes());
    header.extend([0, 0, 0, 1]);
    header.extend([0; 8]);
    let mut body = b"TBMP".to_vec();
    for bottom in starts(height) {
        let top = height.min(bottom + TILE);
        for left in starts(width) {
            let right = width.min(left + TILE);
            let edges = [left, bottom, right - 1, top - 1];
            let mut tile: Vec<u8> = edges
                .iter()
                .flat_map(|n| (*n as u16).to_be_bytes())
                .collect();
            let raw = (top - bottom) * (right - left) * channels * size;
            let mut plane = Vec::with_capacity(TILE * TILE);
            // All high bytes, then all low ones; alpha, blue, green, red.
            for byte in 0..size {
                for channel in (0..channels).rev() {
                    plane.clear();
                    let at = channel * size
                        + if cfg!(target_endian = "big") {
                            byte
                        } else {
                            size - 1 - byte
                        };
                    for y in bottom..top {
                        let row = &picture.row(height - 1 - y)[left * 4 * size..right * 4 * size];
                        plane.extend(row.chunks_exact(4 * size).map(|pixel| pixel[at]));
                    }
                    packets(&plane, 1, 128, |n, run, values| {
                        tile.push((n as u8 - 1) | if run { 0x80 } else { 0 });
                        tile.extend(values);
                    });
                }
            }
            if tile.len() - 8 >= raw {
                tile.truncate(8);
                for y in bottom..top {
                    let row = &picture.row(height - 1 - y)[left * 4 * size..right * 4 * size];
                    for pixel in row.chunks_exact(4 * size) {
                        for sample in pixel[..channels * size].chunks_exact(size).rev() {
                            match *sample {
                                [low, high] => {
                                    tile.extend(u16::from_ne_bytes([low, high]).to_be_bytes());
                                }
                                _ => tile.extend(sample),
                            }
                        }
                    }
                }
            }
            chunk(&mut body, b"RGBA", &tile);
        }
    }
    let mut image = b"CIMG".to_vec();
    chunk(&mut image, b"TBHD", &header);
    chunk(&mut image, b"FOR4", &body);
    let mut out = Vec::new();
    chunk(&mut out, b"FOR4", &image);
    out
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]) {
    out.extend(kind);
    out.extend((body.len() as u32).to_be_bytes());
    out.extend(body);
    out.resize(out.len().next_multiple_of(4), 0);
}

/// DPX of `bits` (8, 10, 12 or 16) for each of RGB or RGBA; `Samples::U16`.
pub(crate) fn dpx(picture: &Picture<'_>, bits: u8, rate: f32, number: u32) -> Vec<u8> {
    const HEADER: usize = 8192;
    let mut head = vec![0; HEADER];
    let mut put = |at: usize, bytes: &[u8]| head[at..at + bytes.len()].copy_from_slice(bytes);
    let samples = picture.width as usize * picture.channels();
    let row = match bits {
        8 => samples.next_multiple_of(4),
        10 => samples.div_ceil(3) * 4,
        _ => (samples * 2).next_multiple_of(4),
    };
    let size = HEADER + row * picture.height as usize;
    // The file, and its picture: one element, from the upper left corner on.
    put(0, b"SDPX");
    put(4, &(HEADER as u32).to_be_bytes());
    put(8, b"V1.0");
    put(16, &(size as u32).to_be_bytes());
    put(20, &1_u32.to_be_bytes());
    put(24, &1664_u32.to_be_bytes());
    put(28, &384_u32.to_be_bytes());
    put(660, &[255; 4]);
    put(160, b"BetterEffects");
    put(770, &1_u16.to_be_bytes());
    put(772, &picture.width.to_be_bytes());
    put(776, &picture.height.to_be_bytes());
    let white = (1_u32 << bits) - 1;
    put(784 + 4, &0_f32.to_be_bytes());
    put(784 + 8, &white.to_be_bytes());
    put(784 + 12, &2.046_875_f32.to_be_bytes());
    put(
        800,
        &[
            if picture.alpha { 51 } else { 50 },
            0,
            0,
            bits,
            0,
            u8::from(bits % 8 != 0),
        ],
    );
    put(808, &(HEADER as u32).to_be_bytes());
    // Elements that are not there, and what is not known.
    put(852, &[255; 7 * 72]);
    put(1408, &[255; 24]);
    put(1628, &[0, 0, 0, 1, 0, 0, 0, 1]);
    put(1712, &number.to_be_bytes());
    put(1724, &rate.to_be_bytes());
    put(1940, &rate.to_be_bytes());
    let mut out = head;
    out.reserve(size - HEADER);
    let level = |v: u16| ((u64::from(v) * u64::from(white) * 2 + 65_535) / 131_070) as u16;
    for y in 0..picture.height as usize {
        let pixels = picture.row(y).as_chunks::<8>().0.iter();
        let all = pixels.flat_map(|p| p.as_chunks::<2>().0.iter().take(picture.channels()));
        let mut all = all.map(|s| level(u16::from_ne_bytes(*s)));
        let start = out.len();
        match bits {
            8 => out.extend(all.map(|v| v as u8)),
            10 => {
                while let Some(first) = all.next() {
                    let next = [first, all.next().unwrap_or(0), all.next().unwrap_or(0)];
                    let word = next.iter().fold(0, |word, v| word << 10 | u32::from(*v));
                    out.extend((word << 2).to_be_bytes());
                }
            }
            12 => out.extend(all.flat_map(|v| (v << 4).to_be_bytes())),
            _ => out.extend(all.flat_map(u16::to_be_bytes)),
        }
        out.resize(start + row, 0);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: [usize; 2] = [131, 70];

    /// Runs of many lengths and noise between them; 16 bits, and the high bytes of them.
    fn pixels() -> [Vec<u8>; 2] {
        let mut state = 7_u32;
        let mut next = || {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            state >> 16
        };
        let (mut deep, mut run) = (Vec::new(), ([0_u16; 4], 0));
        for _ in 0..SIZE[0] * SIZE[1] {
            if run.1 == 0 {
                run.0 = std::array::from_fn(|_| (next() as u16) << 1 | 1);
                run.1 = [1, 1, 2, 3, 9, 70, 140][next() as usize % 7];
            }
            run.1 -= 1;
            deep.extend(run.0);
        }
        let bytes = deep.iter().map(|v| (v >> 8) as u8).collect();
        [bytes, deep.iter().flat_map(|v| v.to_ne_bytes()).collect()]
    }

    fn picture(pixels: &[Vec<u8>; 2], deep: bool, alpha: bool) -> Picture<'_> {
        Picture {
            pixels: &pixels[usize::from(deep)],
            width: SIZE[0] as u32,
            height: SIZE[1] as u32,
            samples: if deep { Samples::U16 } else { Samples::U8 },
            alpha,
        }
    }

    /// What the file should have for `channel` of the pixel at `x`, `y`, the high byte first.
    fn wanted(p: &Picture<'_>, x: usize, y: usize, channel: usize) -> Vec<u8> {
        let mut plane = Vec::new();
        p.plane(y, channel, &mut plane);
        let size = p.samples.bytes();
        plane[x * size..][..size].to_vec()
    }

    fn be(bytes: &[u8]) -> usize {
        bytes.iter().fold(0, |n, b| n << 8 | usize::from(*b))
    }

    fn each(check: impl Fn(&Picture<'_>)) {
        let pixels = pixels();
        for (deep, alpha) in [(false, false), (false, true), (true, false), (true, true)] {
            check(&picture(&pixels, deep, alpha));
        }
    }

    #[test]
    fn sgi_rows_are_unpacked_again() {
        each(|p| {
            let (file, size) = (sgi(p), p.samples.bytes());
            assert_eq!(file[..4], [1, 0xda, 1, size as u8]);
            let dimensions = [4, 6, 8, 10].map(|at| be(&file[at..at + 2]));
            assert_eq!(dimensions, [3, SIZE[0], SIZE[1], p.channels()]);
            let rows = SIZE[1] * p.channels();
            for row in 0..rows {
                let entry = |table: usize| be(&file[512 + (table + row) * 4..][..4]);
                let mut packed = &file[entry(0)..][..entry(rows)];
                let mut line = Vec::new();
                loop {
                    let head = packed[size - 1];
                    packed = &packed[size..];
                    let n = usize::from(head & 127) * size;
                    if n == 0 {
                        break;
                    }
                    if head & 128 == 0 {
                        line.extend(packed[..size].repeat(n / size));
                        packed = &packed[size..];
                    } else {
                        line.extend(&packed[..n]);
                        packed = &packed[n..];
                    }
                }
                assert!(packed.is_empty());
                let mut plane = Vec::new();
                p.plane(SIZE[1] - 1 - row % SIZE[1], row / SIZE[1], &mut plane);
                assert!(line == plane, "row {row}");
            }
        });
    }

    #[test]
    fn iff_tiles_are_unpacked_again() {
        each(|p| {
            let (file, size, channels) = (iff(p), p.samples.bytes(), p.channels());
            assert_eq!(&file[8..16], b"CIMGTBHD");
            assert_eq!(be(&file[4..8]), file.len() - 8);
            assert_eq!([be(&file[20..24]), be(&file[24..28])], SIZE);
            let tiles = be(&file[38..40]);
            assert_eq!(tiles, 3 * 2);
            let mut rest = &file[64..];
            let mut seen = 0;
            for _ in 0..tiles {
                assert_eq!(&rest[..4], b"RGBA");
                let length = be(&rest[4..8]);
                let tile = &rest[8..8 + length];
                rest = &rest[8 + length.next_multiple_of(4)..];
                let edge = |i: usize| be(&tile[i * 2..i * 2 + 2]);
                let (width, height) = (edge(2) + 1 - edge(0), edge(3) + 1 - edge(1));
                let area = width * height;
                let mut data = tile[8..].to_vec();
                let raw = data.len() == area * channels * size;
                if !raw {
                    let (mut packed, mut out) = (&data[..], Vec::new());
                    while let Some((head, more)) = packed.split_first() {
                        let n = usize::from(head & 127) + 1;
                        let used = if head & 128 == 0 { n } else { 1 };
                        out.extend(more[..used].repeat(n / used));
                        packed = &more[used..];
                    }
                    data = out;
                }
                assert_eq!(data.len(), area * channels * size);
                for i in 0..area {
                    let at = (edge(0) + i % width, SIZE[1] - 1 - edge(1) - i / width);
                    for channel in 0..channels {
                        let back = channels - 1 - channel;
                        let byte = |k: usize| match raw {
                            true => data[(i * channels + back) * size + k],
                            false => data[(k * channels + back) * area + i],
                        };
                        let found: Vec<u8> = (0..size).map(byte).collect();
                        assert_eq!(found, wanted(p, at.0, at.1, channel));
                    }
                }
                seen += area;
            }
            assert!(rest.is_empty() && seen == SIZE[0] * SIZE[1]);
        });
    }

    #[test]
    fn a_photoshop_file_of_floats_says_how_it_is_shown() {
        let shown = shown_as_it_is();
        assert_eq!(
            (shown.len(), &shown[..4], &shown[72..76]),
            (110, &b"hdrt"[..], &b"hdra"[..])
        );
    }
}
