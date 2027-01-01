//! The saved Warp Stabilizer solution. Measured on self-made 26.2.1 projects.
//! Changing only Smoothness changes Mesh and Crop but leaves StrF identical.
//! Keep the original compressed state for interchange, including the track data.
use crate::{Bytes, Time, Value};
use flate2::read::ZlibDecoder;
use std::{
    collections::VecDeque,
    io::{self, Read},
    sync::Mutex,
};

/// Smoothness at import. Only present for a usable solution.
pub const ORIGINAL: &str = "stabilizer:originalSmoothness";
/// Evaluated only. Neither is written to the project as an effect parameter.
pub const STATE: u32 = 9004;
pub const SOURCE_TIME: u32 = 9005;

#[derive(Debug)]
pub struct Frame {
    pub size: [u32; 2],
    pub grid: [u32; 2],
    pub corners: [[f64; 2]; 4],
    pub max_shift: f64,
    pub origin: [f64; 2],
    pub crop: [[f32; 2]; 2],
    pub compact: bool,
    data: Bytes,
}

const HEADER: usize = 120;

impl Frame {
    pub fn offsets(&self) -> &[u8] {
        &self.data[HEADER..]
    }

    /// One immutable frame shared by the evaluator and GPU passes. The
    /// compact representation is private to the renderer, never serialized.
    pub fn from_value(value: &Value) -> Option<Self> {
        let Value::Bytes(data) = value else {
            return None;
        };
        let mut r = &data[..];
        let size = [number(&mut r)?, number(&mut r)?];
        let grid = [number(&mut r)?, number(&mut r)?];
        if !grid.iter().all(|n| (2..=1024).contains(n))
            || !size.iter().all(|n| (2..=300_000).contains(n))
        {
            return None;
        }
        let mut corners = [[0.; 2]; 4];
        for value in corners.iter_mut().flatten() {
            *value = f64::from_le_bytes(take(&mut r)?);
        }
        let max_shift = f64::from_le_bytes(take(&mut r)?);
        let origin = [
            f64::from_le_bytes(take(&mut r)?),
            f64::from_le_bytes(take(&mut r)?),
        ];
        let mut crop = [[0.; 2]; 2];
        for value in crop.iter_mut().flatten() {
            *value = f32::from_le_bytes(take(&mut r)?);
        }
        let pairs = grid[0] as usize * grid[1] as usize;
        let compact = r.len() == pairs * 4;
        if (!compact && r.len() != pairs * 8)
            || !max_shift.is_finite()
            || !corners
                .iter()
                .flatten()
                .chain(&origin)
                .all(|n| n.is_finite())
            || !crop.iter().flatten().all(|n| n.is_finite())
        {
            return None;
        }
        Some(Self {
            size,
            grid,
            corners,
            max_shift,
            origin,
            crop,
            compact,
            data: data.clone(),
        })
    }
}

#[derive(Debug)]
struct Solution {
    start: Time,
    step: Time,
    frames: Vec<Bytes>,
    bytes: usize,
}

impl Solution {
    fn at(&self, source: Time) -> Value {
        let index = source.0.saturating_sub(self.start.0).max(0) / self.step.0;
        Value::Bytes(self.frames[(index as usize).min(self.frames.len() - 1)].clone())
    }
}

const MAX_MESH: usize = 192 << 20;
const MAX_TRACKS: usize = 256 << 20;

/// The stage and any render snapshots of it own these solutions. Closing the
/// project drops them with its last reader. No global keeps the project alive.
#[derive(Debug, Default)]
pub struct Cache(Mutex<VecDeque<(Bytes, Solution)>>);

impl crate::Stage {
    pub fn saved_stabilization(&self) -> &std::sync::Arc<Cache> {
        self.stabilization.get_or_init(Default::default)
    }
}

impl Cache {
    pub fn frame(&self, state: &Value, source: Time) -> Option<Value> {
        let Value::Bytes(data) = state else {
            return None;
        };
        {
            let mut recent = self.0.lock().ok()?;
            if let Some(i) = recent.iter().position(|(key, _)| key == data) {
                recent.swap(0, i);
                return Some(recent[0].1.at(source));
            }
        }
        let solution = read(data)?;
        let result = solution.at(source);
        let mut recent = self.0.lock().ok()?;
        if recent.iter().any(|(key, _)| key == data) {
            return Some(result);
        }
        recent.push_front((data.clone(), solution));
        let mut total = 0;
        let keep = recent
            .iter()
            .take(8)
            .take_while(|(_, s)| {
                total += s.bytes;
                total <= MAX_MESH
            })
            .count();
        recent.truncate(keep.max(1));
        Some(result)
    }
}

fn take<const N: usize>(r: &mut impl Read) -> Option<[u8; N]> {
    let mut buf = [0; N];
    r.read_exact(&mut buf).ok()?;
    Some(buf)
}

fn number(r: &mut impl Read) -> Option<u32> {
    Some(u32::from_be_bytes(take(r)?))
}

fn read(data: &[u8]) -> Option<Solution> {
    let mut block = data;
    if u32::from_le_bytes(take(&mut block)?) != 16 || u32::from_le_bytes(take(&mut block)?) != 1 {
        return None;
    }
    take::<8>(&mut block)?;
    let len = usize::try_from(u64::from_le_bytes(take(&mut block)?)).ok()?;
    let mut z = ZlibDecoder::new(block.get(..len)?);
    let r = &mut z;
    if &take::<4>(r)? != b"Stab" {
        return None;
    }
    let size = [number(r)?, number(r)?];
    let aspect = [number(r)?, number(r)?];
    let count = number(r)? as usize;
    take::<4>(r)?;
    let tracks = number(r)? as usize;
    let chars = u64::from_be_bytes(take(r)?);
    if !size.iter().all(|n| (2..=300_000).contains(n))
        || aspect.contains(&0)
        || !(1..=200_000).contains(&count)
        || chars > 32768
    {
        return None;
    }
    let mut json = vec![0; chars as usize * 2];
    r.read_exact(&mut json).ok()?;
    let text: String = char::decode_utf16(
        json.as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(u16::from_be_bytes),
    )
    .collect::<Result<_, _>>()
    .ok()?;
    let meta: serde_json::Value = serde_json::from_str(&text).ok()?;
    let time = |key: &str| {
        let t = meta.get(key)?;
        let scale = t["scale"].as_u64()?;
        if scale == 0 {
            return None;
        }
        Some(Time::from_seconds(
            t["value"].as_i64()? as f64 / scale as f64,
        ))
    };
    let start = time("StartTime")?;
    let step = time("StepTime")?;
    take::<24>(r)?;
    if step.0 <= 0 || &take::<4>(r)? != b"Guid" {
        return None;
    }
    take::<20>(r)?;
    if &take::<4>(r)? != b"Solv" {
        return None;
    }
    take::<20>(r)?;
    if &take::<4>(r)? != b"Mesh" {
        return None;
    }
    let grid = [number(r)?, number(r)?];
    if !grid.iter().all(|n| (2..=1024).contains(n)) {
        return None;
    }
    let length = grid[0] as usize * grid[1] as usize * 8;
    let bytes = (length + HEADER)
        .checked_mul(count)?
        .checked_add(data.len())?;
    let skip = tracks.checked_mul(count)?.checked_mul(12)?;
    if bytes > MAX_MESH || skip > MAX_TRACKS {
        return None;
    }
    let mut frames = Vec::with_capacity(count);
    let mut offsets = vec![0; length];
    let mut origin = [f64::INFINITY; 2];
    for _ in 0..count {
        let mut corners = [[0.; 2]; 4];
        for corner in &mut corners {
            for axis in 0..2 {
                let v = f64::from_le_bytes(take(r)?);
                if !v.is_finite() || v.abs() > 1e7 {
                    return None;
                }
                origin[axis] = origin[axis].min(v);
                corner[axis] = v;
            }
        }

        r.read_exact(&mut offsets).ok()?;
        let max_shift = offsets
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&v| i32::from_le_bytes(v).unsigned_abs())
            .max()? as f64
            / 256.;
        if max_shift > 300_000. {
            return None;
        }
        // Keep 1/256-pixel offsets exact. A pure projective solve has no
        // residuals; most other meshes fit two signed coordinates per word.
        let compact = max_shift < 128.;
        let (shape, capacity) = if max_shift == 0. {
            ([2u32, 2], 16)
        } else {
            (grid, if compact { length / 2 } else { length })
        };
        let mut frame = Vec::with_capacity(HEADER + capacity);
        for n in size.into_iter().chain(shape) {
            frame.extend(n.to_be_bytes());
        }
        for v in corners.into_iter().flatten() {
            frame.extend(v.to_le_bytes());
        }
        frame.extend(max_shift.to_le_bytes());
        frame.resize(HEADER, 0);
        if max_shift == 0. {
            frame.resize(HEADER + 16, 0);
        } else if compact {
            for pair in offsets.as_chunks::<4>().0 {
                frame.extend_from_slice(&pair[..2]);
            }
        } else {
            frame.extend_from_slice(&offsets);
        }
        frames.push(frame);
    }
    if &take::<4>(r)? != b"MtoN" {
        return None;
    }
    take::<8>(r)?;
    if &take::<4>(r)? != b"StrF" {
        return None;
    }
    take::<4>(r)?;
    if io::copy(&mut Read::take(&mut *r, skip as u64), &mut io::sink()).ok()? != skip as u64
        || &take::<5>(r)? != b"Crop\x01"
        || number(r)? as usize != count
    {
        return None;
    }
    take::<16>(r)?;
    for frame in &mut frames {
        frame[88..96].copy_from_slice(&origin[0].to_le_bytes());
        frame[96..104].copy_from_slice(&origin[1].to_le_bytes());
        let mut crop = [[0.; 2]; 2];
        for (i, value) in crop.iter_mut().flatten().enumerate() {
            *value = f32::from_le_bytes(take(r)?);
            frame[104 + 4 * i..108 + 4 * i].copy_from_slice(&value.to_le_bytes());
            if !value.is_finite() || value.abs() > 1e7 {
                return None;
            }
        }
        if (0..2).any(|axis| crop[1][axis] - crop[0][axis] < 1.) {
            return None;
        }
    }
    if &take::<4>(r)? != b"CPup" {
        return None;
    }
    let bytes = frames
        .iter()
        .map(|b| b.capacity() + size_of::<Bytes>() + 64)
        .sum::<usize>();
    let frames = frames.into_iter().map(Bytes::from).collect();
    Some(Solution {
        start,
        step,
        frames,
        bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_samples_follow_media_time_in_either_direction() {
        let start = Time::from_seconds(0.25);
        let step = Time::from_seconds(1. / 24.);
        let solution = Solution {
            start,
            step,
            frames: (0..36).map(|i| Bytes::from(vec![i])).collect(),
            bytes: 0,
        };
        // Layer time has already been stretched, trimmed or remapped by
        // the evaluator. Neither the proxy frame rate nor the comp rate enters.
        for (ticks, frame) in [
            (6., 6.),
            (18., 18.),
            (4.5, 4.),
            (0., 0.),
            (-1., 0.),
            (48., 35.),
        ] {
            let time = start + Time::from_seconds(ticks / 24.);
            assert_eq!(solution.at(time), Value::Bytes(vec![frame as u8].into()));
        }
    }

    #[test]
    fn invalid_or_truncated_analysis_is_not_a_saved_solution() {
        let mut state = [0; 31];
        state[0] = 16;
        state[4] = 1;
        state[16..24].copy_from_slice(&u64::MAX.to_le_bytes());
        assert!(read(&state).is_none());
        state[16..24].copy_from_slice(&7u64.to_le_bytes());
        assert!(read(&state).is_none());
    }

    /// A generated minute at 24 fps. The solved grid and the number of tracked
    /// features, rather than the resolution alone, determine the block size.
    #[test]
    #[ignore = "one-minute 4K memory and decode measurement"]
    fn minute_of_saved_stabilization() {
        use flate2::{Compression, write::ZlibEncoder};
        use std::{io::Write, sync::Arc, time::Instant};

        let mut z = ZlibEncoder::new(Vec::new(), Compression::fast());
        z.write_all(b"Stab").unwrap();
        for x in [3840u32, 2160, 1, 1, 1440, 0, 500] {
            z.write_all(&x.to_be_bytes()).unwrap();
        }
        let times = r#"{"StartTime":{"scale":1,"value":0},"StepTime":{"scale":24,"value":1}}"#;
        z.write_all(&(times.len() as u64).to_be_bytes()).unwrap();
        for c in times.encode_utf16() {
            z.write_all(&c.to_be_bytes()).unwrap();
        }
        z.write_all(&[0; 4]).unwrap();
        for tag in [b"Guid", b"Solv", b"Mesh"] {
            z.write_all(&[0; 20]).unwrap();
            z.write_all(tag).unwrap();
        }
        for n in [64u32, 36] {
            z.write_all(&n.to_be_bytes()).unwrap();
        }
        let mut step = Vec::new();
        for i in 0i32..1440 {
            step.clear();
            let dx = f64::from(i % 17);
            for v in [dx, 0., 3839. + dx, 0., dx, 2159., 3839. + dx, 2159.] {
                step.extend(v.to_le_bytes());
            }
            for j in 0..64 * 36 {
                step.extend(((j * 3 + i * 7) % 1021 - 510).to_le_bytes());
                step.extend(((j * 11 - i * 13) % 991 - 495).to_le_bytes());
            }
            z.write_all(&step).unwrap();
        }
        z.write_all(b"MtoN").unwrap();
        z.write_all(&[0; 8]).unwrap();
        z.write_all(b"StrF").unwrap();
        z.write_all(&[0; 4]).unwrap();
        let mut n = 1u32;
        for _ in 0..1440 {
            step.clear();
            for _ in 0..1500 {
                n = n.wrapping_mul(1664525).wrapping_add(1013904223);
                step.extend((n >> 16).to_le_bytes());
            }
            z.write_all(&step).unwrap();
        }
        z.write_all(b"Crop\x01").unwrap();
        z.write_all(&1440u32.to_be_bytes()).unwrap();
        z.write_all(&[0; 16]).unwrap();
        for _ in 0..1440 {
            for x in [20f32, 10., 3819., 2149.] {
                z.write_all(&x.to_le_bytes()).unwrap();
            }
        }
        z.write_all(b"CPup").unwrap();
        let z = z.finish().unwrap();
        let mut block = vec![0; 24];
        block[0] = 16;
        block[4] = 1;
        block[16..24].copy_from_slice(&(z.len() as u64).to_le_bytes());
        block.extend(z);
        block.extend([0; 7]);
        let stage = crate::Stage::new();
        let cache = stage.saved_stabilization();
        let weak = Arc::downgrade(cache);
        for instance in 0..8 {
            block[8] = instance;
            let input = Value::Bytes(block.clone().into());
            let start = Instant::now();
            let first = cache.frame(&input, Time::ZERO).unwrap();
            if instance == 0 {
                eprintln!(
                    "3840x2160 1440 frames first inflate and pack {:?}, compressed {} bytes",
                    start.elapsed(),
                    block.len()
                );
            }
            let frame = Frame::from_value(&first).unwrap();
            assert!(frame.compact);
            assert_eq!(frame.offsets().len(), 64 * 36 * 4);
            assert_eq!(frame.corners[3], [3839., 2159.]);
        }
        let reader = stage.reading_copy();
        {
            let entries = cache.0.lock().unwrap();
            assert_eq!(entries.len(), 8);
            let compressed: usize = entries.iter().map(|(key, _)| key.len()).sum();
            let layouts: usize = entries.iter().map(|(_, s)| s.bytes).sum();
            eprintln!(
                "8 stabilizers compressed {compressed} bytes, decoded allocation estimate {layouts} bytes"
            );
        }
        drop(stage);
        assert!(weak.upgrade().is_some());
        drop(reader);
        assert!(weak.upgrade().is_none());
        eprintln!("cache released with final reader");
    }
}
