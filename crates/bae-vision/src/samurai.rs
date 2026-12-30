//! Index the original version 3 Roto Brush text without copying its payload.
//! A render snapshot owns just the compressed plane at its layer time.
use super::Span;
use bae_model::{Bytes, FrameRate, Time, base64_bytes};
use flate2::{Decompress, FlushDecompress, Status};

#[derive(Debug)]
pub(super) struct Segmentation {
    pub spans: Vec<Span>,
    pub frozen: Option<Frozen>,
}

#[derive(Debug)]
pub(super) struct Frozen {
    width: u32,
    height: u32,
    rate: FrameRate,
    rows: Vec<(i32, usize, usize)>,
}

pub struct Matte {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// A single snapshot plane. The size is checked before allocating and the
/// inflater must consume exactly one complete stream of the expected length.
pub fn frame(bytes: &[u8]) -> Option<Matte> {
    let width = u32::from_be_bytes(bytes.get(..4)?.try_into().ok()?);
    let height = u32::from_be_bytes(bytes.get(4..8)?.try_into().ok()?);
    let data = bytes.get(8..)?;
    let len = width.checked_mul(height)? as usize;
    if len == 0 || len > 64 * 1024 * 1024 || data.len() > 2 * len + 1024 {
        return None;
    }
    let mut z = Decompress::new(true);
    let mut pixels = vec![0; len + 1];
    let status = z
        .decompress(data, &mut pixels, FlushDecompress::Finish)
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

pub(super) fn parse(raw: &str, fallback: FrameRate) -> Option<Segmentation> {
    let mut fields = raw.trim_end_matches('\0').split(',');
    if fields.next()? != "3" || !fields.next()?.is_empty() {
        return None;
    }
    let count = fields.next()?.parse::<usize>().ok()?;
    if count > 65_536 {
        return None;
    }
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
    let frozen = match fields.next()? {
        // Non-frozen records can carry a trailing cache descriptor.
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
            if frames > 1_000_000 {
                return None;
            }
            for _ in 0..frames {
                let frame = fields.next()?.parse::<i32>().ok()?;
                let data = fields.next()?;
                // A cache may still contain frames in a gap between spans.
                let range = ranges.partition_point(|&(_, _, end)| end < frame);
                if ranges.get(range).is_none_or(|&(start, ..)| start > frame) {
                    continue;
                }
                let start = data.as_ptr() as usize - raw.as_ptr() as usize;
                index.push((frame, start, start + data.len()));
            }
            if fields.next()? != "0" {
                return None;
            }
            index.sort_unstable();
            if index.windows(2).any(|pair| pair[0].0 == pair[1].0) {
                return None;
            }
            Some(Frozen {
                width: w,
                height: h,
                rate,
                rows: index,
            })
        }
        _ => return None,
    };
    if rate.num == 0 || rate.den == 0 || (frozen.is_some() && fields.any(|v| !v.is_empty())) {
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
    Some(Segmentation { spans, frozen })
}

impl Frozen {
    /// Snap the small difference between AE decimal and NTSC time bases.
    fn number(&self, time: Time) -> i64 {
        let f = time.as_seconds() * self.rate.as_f64();
        let wanted = if (f - f.round()).abs() < 0.01 {
            f.round()
        } else {
            f.floor()
        };
        wanted as i64
    }

    pub fn frame_time(&self, time: Time) -> Time {
        self.rate.frame_to_time(self.number(time))
    }

    pub fn packet(&self, text: &str, time: Time) -> Option<Bytes> {
        let wanted = i32::try_from(self.number(time)).ok()?;
        let i = self.rows.binary_search_by_key(&wanted, |row| row.0).ok()?;
        let (_, start, end) = self.rows[i];
        let encoded = text.get(start..end)?;
        if encoded.len() > 2 * (self.width * self.height) as usize + 1024 {
            return None;
        }
        let data = base64_bytes::decode(encoded).ok()?;
        let mut bytes = Vec::with_capacity(data.len() + 8);
        bytes.extend(self.width.to_be_bytes());
        bytes.extend(self.height.to_be_bytes());
        bytes.extend(data);
        Some(bytes.into())
    }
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
        let table = parse(&text, FrameRate::FPS_30).unwrap();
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
        let index = table.frozen.unwrap();
        let at_time = |time| frame(&index.packet(&text, time)?);
        let first = at_time(FrameRate::FPS_23_976.frame_to_time(1)).unwrap();
        assert_eq!((first.width, first.height), (2, 2));
        assert_eq!(first.pixels, [0, 255, 255, 0]);
        assert_eq!(at_time(at(6)).unwrap().pixels, [255, 0, 0, 255]);
        for i in [-1, 0, 2, 4, 8] {
            assert!(at_time(at(i)).is_none());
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
            assert!(parse(text, FrameRate::FPS_24).is_none());
        }
        let valid = compressed(&[255; 4]);
        for bad in [
            "!".into(),
            compressed(&[0; 3]),
            compressed(&[0; 5]),
            valid[..valid.len() - 4].into(),
        ] {
            let text = format!("3,,1,0,1,2,1,2,2,1,24,123,2,0,{bad},1,{valid},0,");
            let table = parse(&text, FrameRate::FPS_24).unwrap();
            let index = table.frozen.unwrap();
            let at_time = |time| frame(&index.packet(&text, time)?);
            assert!(at_time(Time::ZERO).is_none());
            assert!(at_time(FrameRate::FPS_24.frame_duration()).is_some());
        }
    }
}
