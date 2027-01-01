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

#[derive(Clone)]
pub struct Frame {
    pub size: [u32; 2],
    pub grid: [u32; 2],
    /// Top left and right, then bottom left and right, in pixel centres.
    pub corners: [[f64; 2]; 4],
    /// Little-endian pairs of signed displacements at 1/256 pixel.
    pub offsets: Bytes,
    pub max_shift: f64,
    /// Top left of the union over the entire solved sequence.
    pub origin: [f64; 2],
    /// Inclusive corners relative to that origin.
    pub crop: [[f32; 2]; 2],
}

struct Solution {
    start: Time,
    step: Time,
    frames: Vec<Frame>,
    bytes: usize,
}

impl Solution {
    fn at(&self, source: Time) -> &Frame {
        let index = source.0.saturating_sub(self.start.0).max(0) / self.step.0;
        &self.frames[(index as usize).min(self.frames.len() - 1)]
    }
}

// Bounds on retained data and decompression work for an untrusted file.
const MAX_MESH: usize = 192 << 20;
const MAX_TRACKS: usize = 256 << 20;
type Cached = (Bytes, Solution);
static RECENT: Mutex<VecDeque<Cached>> = Mutex::new(VecDeque::new());

/// Only a stabilizer with saved state visits the cache. Cloning the current
/// frame shares its buffer. Do not retain a second copy in the stage.
pub fn frame(state: &Value, source: Time) -> Option<Frame> {
    let Value::Bytes(data) = state else {
        return None;
    };
    {
        let mut recent = RECENT.lock().ok()?;
        if let Some(i) = recent.iter().position(|(key, _)| key == data) {
            recent.swap(0, i);
            return Some(recent[0].1.at(source).clone());
        }
    }
    let solution = read(data)?;
    let result = solution.at(source).clone();
    let mut recent = RECENT.lock().ok()?;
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
    let bytes = (length + size_of::<Frame>())
        .checked_mul(count)?
        .checked_add(data.len())?;
    let skip = tracks.checked_mul(count)?.checked_mul(12)?;
    if bytes > MAX_MESH || skip > MAX_TRACKS {
        return None;
    }
    let mut frames = Vec::new();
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
        let mut offsets = vec![0; length];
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
        frames.push(Frame {
            size,
            grid,
            corners,
            offsets: offsets.into(),
            max_shift,
            origin,
            crop: [[0.; 2]; 2],
        });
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
        frame.origin = origin;
        for value in frame.crop.iter_mut().flatten() {
            *value = f32::from_le_bytes(take(r)?);
            if !value.is_finite() || value.abs() > 1e7 {
                return None;
            }
        }
        if (0..2).any(|axis| frame.crop[1][axis] - frame.crop[0][axis] < 1.) {
            return None;
        }
    }
    if &take::<4>(r)? != b"CPup" {
        return None;
    }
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
            frames: (0..36)
                .map(|i| Frame {
                    size: [640, 360],
                    grid: [2, 2],
                    offsets: Bytes::default(),
                    origin: [0.; 2],
                    max_shift: 0.,
                    crop: [[0.; 2]; 2],
                    corners: [[f64::from(i), 0.]; 4],
                })
                .collect(),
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
            assert_eq!(solution.at(time).corners[0][0], frame);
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
}
