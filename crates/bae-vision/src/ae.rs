//! Convert AE paint atoms into transient seeds for the existing matte tracker.
//! The project retains the original tdgp bytes for round-trip export.
use crate::{STROKES, append_stroke};
use bae_model::{FrameRate, Value};

/// Render-only marker. Never authored into a project or mixed into frozen data.
pub const IMPORTED: u32 = 50_011;

type Part<'a> = (&'a [u8], &'a [u8]);

/// RIFX children are big endian and padded to even lengths. Each traversal
/// stays within its parent; counts from the file never drive allocations.
fn children(mut bytes: &[u8]) -> impl Iterator<Item = Part<'_>> {
    std::iter::from_fn(move || {
        let tag = bytes.get(..4)?;
        let size = word(bytes, 4)? as usize;
        let body = bytes.get(8..8 + size)?;
        bytes = bytes.get(8 + size + (size & 1)..)?;
        Some((tag, body))
    })
}
fn word(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?))
}
fn scalar(data: &[u8], at: usize) -> Option<f64> {
    let v = f64::from_bits(u64::from_be_bytes(data.get(at..at + 8)?.try_into().ok()?));
    v.is_finite().then_some(v)
}
fn float(data: &[u8], at: usize) -> Option<f64> {
    let v = f32::from_bits(word(data, at)?);
    v.is_finite().then_some(f64::from(v))
}
fn chunk<'a>(bytes: &'a [u8], tag: &[u8]) -> Option<&'a [u8]> {
    children(bytes).find_map(|(t, b)| (t == tag).then_some(b))
}
fn list<'a>(bytes: &'a [u8], kind: &[u8]) -> Option<&'a [u8]> {
    children(bytes).find_map(|(t, b)| {
        if t == b"LIST" {
            b.strip_prefix(kind)
        } else {
            None
        }
    })
}
fn prop<'a>(bytes: &'a [u8], name: &[u8], kind: &[u8]) -> Option<&'a [u8]> {
    let mut selected = false;
    for (t, b) in children(bytes) {
        if t == b"tdmn" {
            selected = b.split(|&x| x == 0).next() == Some(name);
        }
        if selected && t == b"LIST" {
            return b.strip_prefix(kind);
        }
    }
    None
}
fn data<'a>(bytes: &'a [u8], name: &[u8]) -> Option<&'a [u8]> {
    chunk(prop(bytes, name, b"tdbs")?, b"cdat")
}
fn pair(bytes: &[u8], default: [f64; 2]) -> Option<[f64; 2]> {
    if bytes.is_empty() {
        return Some(default);
    }
    Some([scalar(bytes, 0)?, scalar(bytes, 8)?])
}

/// Convert a static AE Paint path from its bounding box into layer pixels.
fn path(atom: &[u8], size: [f64; 2]) -> Option<Vec<[f64; 2]>> {
    let shape = list(
        list(prop(atom, b"ADBE Paint Shape", b"om-s")?, b"omks")?,
        b"shap",
    )?;
    let h = chunk(shape, b"shph")?;
    let low = [float(h, 4)?, float(h, 8)?];
    let extent = [float(h, 12)? - low[0], float(h, 16)? - low[1]];
    let points = list(shape, b"list")?;
    let info = chunk(points, b"lhd3")?;
    let n = word(info, 8)? as usize;
    let bytes = chunk(points, b"ldat")?;
    if n == 0 || !n.is_multiple_of(3) || word(info, 16)? != 8 || n > bytes.len() / 8 {
        return None;
    }
    let tr = prop(atom, b"ADBE Paint Transform", b"tdgp").unwrap_or_default();
    let vector = |name: &[u8], fallback| pair(data(tr, name).unwrap_or_default(), fallback);
    let pos = vector(b"ADBE Paint Position", [0.; 2])?;
    let anchor = vector(b"ADBE Paint Anchor Point", [0.; 2])?;
    let scale = vector(b"ADBE Paint Scale", [100.; 2])?;
    let angle = data(tr, b"ADBE Paint Rotation")
        .and_then(|b| scalar(b, 0))
        .unwrap_or(0.);
    let (sin, cos) = angle.to_radians().sin_cos();
    let point = |i: usize| -> Option<[f64; 2]> {
        let xy = [float(bytes, i * 8)?, float(bytes, i * 8 + 4)?];
        let [x, y] =
            [0, 1].map(|k| (low[k] + extent[k] * xy[k] - anchor[k]) * size[k] * scale[k] * 0.01);
        let p = [
            pos[0] * size[0] + cos * x - sin * y,
            pos[1] * size[1] + sin * x + cos * y,
        ];
        p.iter()
            .all(|v| v.is_finite() && v.abs() < 1e7)
            .then_some(p)
    };
    let mut result = vec![point(0)?];
    for i in (3..n).step_by(3) {
        let p = *result.last()?;
        let (a, b, q) = (point(i - 2)?, point(i - 1)?, point(i)?);
        let dist = |p: [f64; 2], q: [f64; 2]| (p[0] - q[0]).hypot(p[1] - q[1]);
        let steps = if a == p && b == q {
            1
        } else {
            ((dist(p, a) + dist(a, b) + dist(b, q)) / 3.)
                .ceil()
                .clamp(1., 32.) as usize
        };
        for j in 1..=steps {
            let t = j as f64 / steps as f64;
            let u = 1. - t;
            result.push([0, 1].map(|k| {
                u * u * u * p[k] + 3. * t * u * u * a[k] + 3. * t * t * u * b[k] + t * t * t * q[k]
            }));
        }
    }
    Some(result)
}

fn seed(
    atom: &[u8],
    kind: u32,
    size: [f64; 2],
    rate: FrameRate,
    output: &mut Vec<f64>,
) -> Option<()> {
    if !matches!(kind, 5 | 6) {
        return None;
    }
    if chunk(atom, b"tdsb")
        .and_then(|b| word(b, 0))
        .is_some_and(|v| v & 1 == 0)
    {
        return None;
    }
    let dur = data(atom, b"ADBE Paint Duration")?;
    let at = scalar(dur, 0)?;
    if at.abs() > 108_000. {
        return None;
    }
    // AE starts a stroke just before the frame boundary. Quantize to
    // the nearest source frame instead of flooring to the previous one.
    let frame = rate.frame_duration().as_seconds();
    if frame <= 0. {
        return None;
    }
    let time = rate.frame_to_time((at / frame).round() as i64);
    let options = prop(atom, b"ADBE Paint Properties", b"tdgp").unwrap_or_default();
    let diameter = data(options, b"ADBE Paint Diameter")
        .and_then(|b| scalar(b, 0))
        .unwrap_or(13.);
    let radius = diameter.clamp(1., 200.) * 0.5;
    let points = path(atom, size)?;
    append_stroke(
        output,
        time,
        if kind == 5 { radius } else { -radius },
        &points,
    );
    Some(())
}

fn decode(bytes: &[u8], size: [u32; 2], rate: FrameRate) -> Vec<f64> {
    let mut atoms = Vec::new();
    let mut next = false;
    let mut kind = None;
    for (tag, b) in children(bytes) {
        match tag {
            b"tdmn" => {
                next = b.split(|&x| x == 0).next() == Some(b"ADBE Paint Atom");
                kind = None;
            }
            b"pnta" if next => kind = word(b, 0),
            b"LIST" if next => {
                if let (Some(k), Some(body)) = (kind.take(), b.strip_prefix(b"tdgp")) {
                    atoms.push((k, body));
                }
                next = false;
            }
            _ => {}
        }
    }
    let mut strokes = Vec::new();
    // AE lists the most recently painted atom first.
    for (k, body) in atoms.into_iter().rev() {
        seed(body, k, size.map(f64::from), rate, &mut strokes);
    }
    strokes
}

// The bytes are immutable and shared by the Stage. Reuse the last decode
// per evaluator thread, with an exact key and a bounded retention cost.
struct Cached {
    bytes: bae_model::Bytes,
    size: [u32; 2],
    rate: FrameRate,
    samples: Vec<f64>,
}
thread_local! {
    static LAST: std::cell::RefCell<Option<Cached>> = const {std::cell::RefCell::new(None)};
}

fn samples(bytes: &bae_model::Bytes, size: [u32; 2], rate: FrameRate) -> Vec<f64> {
    LAST.with_borrow_mut(|slot| {
        if let Some(c) = slot.as_ref()
            && (size, rate) == (c.size, c.rate)
            && bytes == &c.bytes
        {
            return c.samples.clone();
        }
        let samples = decode(bytes, size, rate);
        if bytes.len() + samples.len() * size_of::<f64>() <= 4 << 20 {
            *slot = Some(Cached {
                bytes: bytes.clone(),
                size,
                rate,
                samples: samples.clone(),
            });
        }
        samples
    })
}

/// Decode only into a render snapshot. Never overwrite strokes authored in BAE.
pub fn apply(
    params: &mut Vec<(u32, Value)>,
    bytes: &bae_model::Bytes,
    size: [u32; 2],
    rate: FrameRate,
) {
    if size.contains(&0)
        || params
            .iter()
            .any(|(id, v)| *id == STROKES && !crate::segments(Some(v)).is_empty())
    {
        return;
    }
    let strokes = samples(bytes, size, rate);
    if strokes.is_empty() {
        return;
    }
    params.retain(|(id, _)| !matches!(*id, STROKES | IMPORTED));
    params.push((STROKES, Value::FloatList(strokes)));
    params.push((IMPORTED, Value::Bool(true)));
    params.sort_by_key(|(id, _)| *id);
}
