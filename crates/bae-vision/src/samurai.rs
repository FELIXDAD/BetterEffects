//! AE's version 3 Roto Brush text. Keep the original bytes for writing back,
//! with a small seek table so playback never scans or inflates earlier frames.
use super::Span;
use bae_model::{Bytes, FrameRate, Time, base64_bytes};
use flate2::{Decompress, FlushDecompress, Status};

pub struct Segmentation {
    pub spans: Vec<Span>,
    pub frozen: Option<Bytes>,
    pub damaged: bool,
}

pub struct Matte {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

fn inflate(width: u32, height: u32, encoded: &str) -> Option<Matte> {
    let len = width.checked_mul(height)? as usize;
    if len == 0 || len > 64 * 1024 * 1024 || encoded.len() > 2 * len + 1024 {
        return None;
    }
    let data = base64_bytes::decode(encoded).ok()?;
    let mut z = Decompress::new(true);
    let mut pixels = vec![0; len + 1];
    let status = z
        .decompress(&data, &mut pixels, FlushDecompress::Finish)
        .ok()?;
    if status != Status::StreamEnd
        || z.total_in() != data.len() as u64
        || z.total_out() != len as u64
    {
        return None;
    }
    pixels.truncate(len);
    Some(Matte {
        width,
        height,
        pixels,
    })
}

// Big-endian u32s: text length, width, height, rate numerator and denominator,
// original Utf8, then sorted triples (signed frame, start, end) into that text.
const HEADER: usize = 20;

/// An unreadable table is still a brush, not the newly added empty effect.
/// Preserve its bytes but expose no frames, even if it contains stroke data.
pub fn unavailable(text: &[u8]) -> Bytes {
    let mut bytes = vec![0; HEADER];
    bytes[..4].copy_from_slice(&(text.len() as u32).to_be_bytes());
    bytes.extend(text);
    bytes.into()
}

pub fn parse(text: &[u8], fallback: FrameRate) -> Option<Segmentation> {
    let raw = std::str::from_utf8(text).ok()?;
    let mut fields = raw.trim_end_matches('\0').split(',');
    if fields.next()? != "3" || !fields.next()?.is_empty() {
        return None;
    }
    let count = fields.next()?.parse::<usize>().ok()?;
    let mut ranges = Vec::new();
    for _ in 0..count {
        let base = fields.next()?.parse::<i32>().ok()?;
        let back = fields.next()?.parse::<i32>().ok()?;
        let forward = fields.next()?.parse::<i32>().ok()?;
        if back < 1 || forward < 1 {
            return None;
        }
        ranges.push((
            base.checked_sub(back - 1)?,
            base,
            base.checked_add(forward - 1)?,
        ));
    }
    ranges.sort_unstable();
    if ranges.windows(2).any(|pair| pair[0].2 >= pair[1].0) {
        return None;
    }
    let mut rate = fallback;
    let mut damaged = false;
    let frozen = match fields.next()? {
        "0" => None,
        "1" => {
            let w = fields.next()?.parse::<u32>().ok()?;
            let h = fields.next()?.parse::<u32>().ok()?;
            let den = fields.next()?.parse::<u32>().ok()?;
            let num = fields.next()?.parse::<u32>().ok()?;
            let _created = fields.next()?.parse::<i64>().ok()?;
            let frames = fields.next()?.parse::<usize>().ok()?;
            if w == 0 || h == 0 || w.checked_mul(h)? > 64 * 1024 * 1024 || den == 0 || num == 0 {
                return None;
            }
            rate = FrameRate::new(num, den);
            let mut index = Vec::new();
            // Bound up-front validation on long clips. Every frame is checked
            // again, including its checksum and exact size, when requested.
            let mut budget = 256 * 1024 * 1024u32;
            for _ in 0..frames {
                let frame = fields.next()?.parse::<i32>().ok()?;
                let data = fields.next()?;
                // A cache may still contain frames in a gap between spans.
                let range = ranges.partition_point(|&(_, _, end)| end < frame);
                if ranges.get(range).is_none_or(|&(start, ..)| start > frame) {
                    continue;
                }
                let start = data.as_ptr() as usize - raw.as_ptr() as usize;
                if budget >= w * h {
                    budget -= w * h;
                    damaged |= inflate(w, h, data).is_none();
                }
                index.push((frame, start, start + data.len()));
            }
            if fields.next()? != "0" {
                return None;
            }
            index.sort_unstable();
            if index.windows(2).any(|pair| pair[0].0 == pair[1].0) {
                return None;
            }
            let mut bytes = Vec::new();
            for n in [u32::try_from(text.len()).ok()?, w, h, num, den] {
                bytes.extend(n.to_be_bytes());
            }
            bytes.extend(text);
            for (frame, start, end) in index {
                bytes.extend(frame.to_be_bytes());
                bytes.extend((start as u32).to_be_bytes());
                bytes.extend((end as u32).to_be_bytes());
            }
            Some(bytes.into())
        }
        _ => return None,
    };
    if rate.num == 0 || rate.den == 0 || fields.any(|v| !v.is_empty()) {
        return None;
    }
    let at = |i: i32| rate.frame_to_time(i64::from(i));
    let spans = ranges
        .into_iter()
        .map(|(a, b, c)| Span {
            start: at(a),
            base: at(b),
            end: at(c),
        })
        .collect();
    Some(Segmentation {
        spans,
        frozen,
        damaged,
    })
}

fn word(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

pub fn original(bytes: &[u8]) -> Option<&[u8]> {
    bytes.get(HEADER..)?.get(..word(bytes, 0)? as usize)
}

/// Frames are indexed in layer time, independent of the visible in point.
/// Snap tiny differences between the AE decimal and NTSC time bases.
pub fn frame(bytes: &[u8], time: Time) -> Option<Matte> {
    let raw = original(bytes)?;
    let rate = FrameRate::new(word(bytes, 12)?, word(bytes, 16)?);
    if rate.num == 0 || rate.den == 0 {
        return None;
    }
    let f = time.as_seconds() * rate.as_f64();
    let wanted = if (f - f.round()).abs() < 0.01 {
        f.round()
    } else {
        f.floor()
    };
    let wanted = i32::try_from(wanted as i64).ok()?;
    let (rows, tail) = bytes.get(HEADER + raw.len()..)?.as_chunks::<12>();
    if !tail.is_empty() {
        return None;
    }
    let i = rows
        .binary_search_by_key(&wanted, |row| word(row, 0).unwrap() as i32)
        .ok()?;
    let row = &rows[i];
    let data = raw.get(word(row, 4)? as usize..word(row, 8)? as usize)?;
    inflate(
        word(bytes, 4)?,
        word(bytes, 8)?,
        std::str::from_utf8(data).ok()?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn compressed(data: &[u8]) -> String {
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        z.write_all(data).unwrap();
        base64_bytes::encode(&z.finish().unwrap())
    }

    #[test]
    fn samurai_sparse_frames_and_disjoint_spans_use_layer_time() {
        let a = compressed(&[0, 255, 255, 0]);
        let b = compressed(&[255, 0, 0, 255]);
        let text = format!("3,,2,1,2,2,6,1,2,1,2,2,125,2997,1796630399,3,6,{b},4,{a},1,{a},0,");
        let table = parse(text.as_bytes(), FrameRate::FPS_30).unwrap();
        assert!(!table.damaged);
        let at = |n| FrameRate::new(2997, 125).frame_to_time(n);
        assert_eq!(
            table.spans,
            [
                Span {
                    start: at(0),
                    base: at(1),
                    end: at(2)
                },
                Span {
                    start: at(6),
                    base: at(6),
                    end: at(7)
                },
            ]
        );
        let bytes = table.frozen.unwrap();
        assert_eq!(original(&bytes), Some(text.as_bytes()));
        let first = frame(&bytes, FrameRate::FPS_23_976.frame_to_time(1)).unwrap();
        assert_eq!((first.width, first.height), (2, 2));
        assert_eq!(first.pixels, [0, 255, 255, 0]);
        assert_eq!(frame(&bytes, at(6)).unwrap().pixels, [255, 0, 0, 255]);
        for i in [-1, 0, 2, 4, 8] {
            assert!(frame(&bytes, at(i)).is_none());
        }
    }

    #[test]
    fn samurai_rejects_corrupt_or_oversized_frames() {
        let malformed = [
            "3,,1,",
            "3,,1,0,1,1,1,2,2,1,0,123,0,0,",
            "3,,1,0,1,1,1,65536,65536,1,24,123,0,0,",
            "3,,1,0,1,1,1,2,2,1,24,123,2,0,AA==,0,AA==,0,",
        ];
        for text in malformed {
            assert!(parse(text.as_bytes(), FrameRate::FPS_24).is_none());
            let bytes = unavailable(text.as_bytes());
            assert_eq!(original(&bytes), Some(text.as_bytes()));
            assert!(frame(&bytes, Time::ZERO).is_none());
        }
        let valid = compressed(&[255; 4]);
        for bad in [
            "!".into(),
            compressed(&[0; 3]),
            compressed(&[0; 5]),
            valid[..valid.len() - 4].into(),
        ] {
            let text = format!("3,,1,0,1,2,1,2,2,1,24,123,2,0,{bad},1,{valid},0,");
            let table = parse(text.as_bytes(), FrameRate::FPS_24).unwrap();
            assert!(table.damaged);
            let bytes = table.frozen.unwrap();
            assert!(frame(&bytes, Time::ZERO).is_none());
            assert!(frame(&bytes, FrameRate::FPS_24.frame_duration()).is_some());
        }
    }
}
