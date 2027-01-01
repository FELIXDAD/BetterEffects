//! Layer-space stroke samples shared by the document command and the GPU renderer.
use bae_model::{Time, Value};

pub const ROTO: &str = "ADBE Samurai";
/// Internal effect parameters outside AE's public controls.
pub const STROKES: u32 = 0;
pub const EDGE_STROKES: u32 = 50_005;
pub const SPAN: u32 = 50_001;
pub const FROZEN: u32 = 50_002;
/// Bake stores the signed distance to the outline (32 layer pixels from 0 to
/// 1, more inside), the refine coverage and the distance expected from the
/// frame before in RGB.
pub const BAKE: u32 = 50_003;
/// Comp start, layer start (flicks) and stretch (%) at bake time.
pub const FROZEN_TIMING: u32 = 50_004;
/// [`FROZEN_DISTANCE`] when the frozen matte stores the [`BAKE`] channels as
/// they are now, 2 when it stores those of the engine before, and absent for
/// mattes frozen before that, which store the confidence in alpha.
pub const FROZEN_FORMAT: u32 = 50_006;
pub const FROZEN_DISTANCE: i64 = 3;
/// Layer panel view of the matte, set on the previewed effect only (never
/// stored): [`VIEW_BOUNDARY`] or [`VIEW_OVERLAY`]; absent or 0 renders the
/// matte.
pub const VIEW: u32 = 50_007;
pub const VIEW_BOUNDARY: i64 = 1;
pub const VIEW_OVERLAY: i64 = 2;
/// Alpha Boundary / Overlay colour and the overlay's opacity (`Color`).
pub const VIEW_COLOR: u32 = 50_008;
/// Refine Edge X-ray: the refined region shows its matte in grey (`Bool`).
pub const XRAY: u32 = 50_009;
/// One mode per STROKES segment. Old readers interpret every mode except
/// 1 and 2 as Object Matte (originally 0 or absent).
pub const STROKE_MODES: u32 = 50_010;
pub const SELECTION_BRUSH: f64 = 1.;
pub const QUICK_SELECTION: f64 = 2.;
/// Object Matte with motion constraints.
pub const KEEPS_NEAR: f64 = 3.;
pub const SEGMENT_SHADER: &str = include_str!("segment.wgsl");

const TAG_MASK: u64 = (1 << 20) - 1;
const TRACKING_TAG: u64 = 0xbae18;

/// Only for newly drawn segments. Keep modes 1 and 2 exact for older readers.
/// They copy the signed f64 radius intact when trimming or saving, so the tag
/// stays with its segment. It sits below the precision of the GPU radius.
pub fn stroke_radius(mode: f64, radius: f64) -> f64 {
    if ![SELECTION_BRUSH, QUICK_SELECTION].contains(&mode) {
        return radius;
    }
    let bits = (radius.to_bits() & !TAG_MASK) | TRACKING_TAG;
    let tagged = f64::from_bits(bits);
    if tagged as f32 == radius as f32 {
        tagged
    } else {
        // An exact f32 midpoint rounded down. Put the tag just below it.
        f64::from_bits(bits - (TAG_MASK + 1))
    }
}

/// Untagged Selection Brush and Quick Selection strokes retain their original
/// propagation. Never interpret radius bits on ordinary or refine strokes.
#[inline]
pub fn carries_correction(mode: f64, radius: f64) -> bool {
    mode == KEEPS_NEAR
        || ([SELECTION_BRUSH, QUICK_SELECTION].contains(&mode)
            && radius.to_bits() & TAG_MASK == TRACKING_TAG)
}

/// Consecutive segments preserve pen order and the source time of each seed.
/// Layout: layer time in flicks, signed brush radius, start.xy, end.xy.
pub const SEGMENT_LEN: usize = 6;
pub fn append_stroke(data: &mut Vec<f64>, time: Time, radius: f64, points: &[[f64; 2]]) {
    let Some(first) = points.first() else { return };
    for (start, end) in std::iter::once(first).chain(points).zip(points) {
        data.extend([time.0 as f64, radius, start[0], start[1], end[0], end[1]]);
    }
}

pub fn segments(value: Option<&Value>) -> &[[f64; SEGMENT_LEN]] {
    match value {
        Some(Value::FloatList(data)) => data.as_chunks().0,
        _ => &[],
    }
}

/// Whether a base frame is still selected as in 0.2.17: it has strokes of
/// Object Matte, and none was drawn there since.
pub fn selects_as_before(
    span: Option<&Value>,
    strokes: Option<&Value>,
    modes: Option<&Value>,
) -> bool {
    let modes = match modes {
        Some(Value::FloatList(v)) => v.as_slice(),
        _ => &[],
    };
    spans(span, strokes).iter().any(|span| {
        let mut drawn = (segments(strokes).iter().enumerate())
            .filter(|(_, s)| s[0] as i64 == span.base.0 && s[1] > 0.)
            .map(|(i, _)| modes.get(i).copied().unwrap_or(0.))
            .filter(|mode| [0., KEEPS_NEAR].contains(mode))
            .peekable();
        drawn.peek().is_some() && drawn.all(|mode| mode != KEEPS_NEAR)
    })
}

/// Endpoints of a single span, including the legacy encoding. Multiple
/// independent ranges must be queried with `spans` to preserve their gaps.
pub fn span(value: Option<&Value>) -> Option<[Time; 2]> {
    match value {
        Some(Value::Vec2([a, b])) => Some([Time(*a as i64), Time(*b as i64)]),
        Some(Value::FloatList(data)) if data.len() == 3 => {
            Some([Time(data[0] as i64), Time(data[2] as i64)])
        }
        _ => None,
    }
}

/// Inclusive layer times. An edit on either side of the base travels only
/// away from it. Thus corrections never affect frames already worked on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: Time,
    pub base: Time,
    pub end: Time,
}

impl Span {
    pub fn contains(self, t: Time) -> bool {
        (self.start..=self.end).contains(&t)
    }

    pub fn reaches(self, seed: Time, target: Time) -> bool {
        self.contains(target) && (self.base.min(target)..=self.base.max(target)).contains(&seed)
    }
}

/// Old projects have one pair of endpoints and an implicit first base.
/// New projects store disjoint [start, base, end] triples in time order.
pub fn spans(value: Option<&Value>, strokes: Option<&Value>) -> Vec<Span> {
    if let Some(Value::FloatList(data)) = value {
        return data
            .as_chunks::<3>()
            .0
            .iter()
            .filter_map(|v| {
                let t = Span {
                    start: Time(v[0] as i64),
                    base: Time(v[1] as i64),
                    end: Time(v[2] as i64),
                };
                t.contains(t.base).then_some(t)
            })
            .collect();
    }
    let Some(first) = segments(strokes).first() else {
        return Vec::new();
    };
    let [start, end] = span(value).unwrap_or([Time::MIN, Time::MAX]);
    if start > end {
        return Vec::new();
    }
    // A legacy trim could exclude the seed. Keep its original influence.
    vec![Span {
        start,
        base: Time(first[0] as i64),
        end,
    }]
}

pub fn span_value(spans: &[Span]) -> Value {
    Value::FloatList(
        spans
            .iter()
            .flat_map(|s| [s.start, s.base, s.end].map(|t| t.0 as f64))
            .collect(),
    )
}

/// Sampling policies for reconstructing the transparent part of a layer.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum FillMethod {
    #[default]
    Object,
    Surface,
    EdgeBlend,
}
#[derive(Clone, Copy, Default)]
pub struct FillSettings {
    pub method: FillMethod,
    pub expansion: u32,
    /// Fraction of the local exposure difference to compensate on temporal samples.
    pub lighting: f32,
    /// Return the whole frame with the fill in place (Create Reference
    /// Frame), not the patch alone.
    pub whole_frame: bool,
}
/// Layer attribute (`Bool`) marking a reference frame layer: Content-Aware
/// Fill follows the reference frames above the layer it fills.
pub const REFERENCE_FRAME: &str = "vision:reference_frame";
pub const FILL_SHADER: &str = include_str!("fill.wgsl");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_radii_keep_the_legacy_gpu_width_and_only_new_strokes_are_tagged() {
        let check = |radius: f64| {
            assert_eq!(stroke_radius(KEEPS_NEAR, radius), radius);
            for mode in [SELECTION_BRUSH, QUICK_SELECTION] {
                assert!(!carries_correction(mode, radius));
                let tagged = stroke_radius(mode, radius);
                assert!(carries_correction(mode, tagged));
                assert_eq!(tagged as f32, radius as f32);
                assert_eq!(stroke_radius(mode, tagged), tagged);
                assert!(!carries_correction(0., tagged));
            }
        };
        let mut state = 1_u64;
        for _ in 0..10_000 {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            let exponent = 1022 + state % 12;
            let radius = f64::from_bits((exponent << 52) | (state >> 12));
            check(radius);
            check(-radius);
        }
        for radius in [0.5, 10.5, 1. + f64::from(f32::EPSILON) / 2.] {
            check(radius);
            check(-radius);
        }
    }

    #[test]
    fn one_more_stroke_on_the_base_frame_renews_the_selection() {
        let base = |modes: &[f64], times: &[i64]| {
            let mut data = Vec::new();
            for time in times {
                append_stroke(&mut data, Time(*time), 3., &[[2., 1.]]);
            }
            let modes = Value::FloatList(modes.to_vec());
            selects_as_before(None, Some(&Value::FloatList(data)), Some(&modes))
        };
        assert!(base(&[], &[5]) && base(&[0., 0.], &[5, 5]));
        assert!(!base(&[KEEPS_NEAR], &[5]) && !base(&[0., KEEPS_NEAR], &[5, 5]));
        // A correction on a later frame leaves the first selection as it was; the exact
        // brush and Quick Selection are as ever.
        assert!(base(&[0., KEEPS_NEAR], &[5, 7]));
        assert!(!base(&[], &[]));
        for mode in [SELECTION_BRUSH, QUICK_SELECTION] {
            assert!(!base(&[mode], &[5]));
            assert!(base(&[0., mode], &[5, 5]));
        }
    }

    #[test]
    fn legacy_range_uses_the_first_stroke_as_its_base() {
        let mut data = Vec::new();
        for time in [5, 2, 7] {
            append_stroke(&mut data, Time(time), 3., &[[2., 1.]]);
        }
        let strokes = Value::FloatList(data);
        let legacy = Value::Vec2([1., 9.]);
        let ranges = spans(Some(&legacy), Some(&strokes));
        assert_eq!(ranges.len(), 1);
        let r = ranges[0];
        assert_eq!(r.base, Time(5));
        assert!(r.reaches(Time(5), Time(1)) && r.reaches(Time(5), Time(9)));
        assert!(r.reaches(Time(2), Time(1)) && !r.reaches(Time(2), Time(7)));
        assert!(!r.reaches(Time(7), Time(10)));
        let saved = span_value(&ranges);
        assert_eq!(span(Some(&legacy)), span(Some(&saved)));
        assert_eq!(spans(Some(&saved), Some(&strokes)), ranges);
    }
}
