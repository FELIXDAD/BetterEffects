//! Whether a plug-in that can render on the graphics card does so, or renders on the
//! processor.
//!
//! AE gives such plug-ins the card whatever the project's depth. Here a frame has to go to the
//! plug-in's process and back, which can take longer than the card saves. So BAE finds out: the
//! first frames are rendered both ways. Where the pictures are others, the plug-in makes what it
//! is for only on the card (AI Relight writes an error into its picture on the processor), and
//! the card it is; where they are the same, it is the faster of the two.

use std::collections::HashMap;

use bae_aex_host::ipc::{Depth, Rect};
use bae_model::PrimPath;
use serde::{Deserialize, Serialize};

/// Where a frame is rendered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Processor,
    Card,
    /// On both, to find out which it is to be.
    Both,
}

/// What was found out about a plug-in.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct OnCard {
    /// It renders on the card.
    pub card: bool,
    /// How far the two pictures were apart, 0 to 1.
    pub apart: f32,
    /// Milliseconds of a frame on the processor and on the card.
    pub ms: [f32; 2],
}

/// How far apart the pictures of one frame may be for the plug-in to do the same on both
/// sides: 5 levels of 255 on average. (Those of ProductionCrate's 54 are 0 to 0.1 levels.)
const SAME: f32 = 0.02;

/// How many frames are rendered both ways; the first ones take the plug-in's preparations too
/// and do not count.
const FRAMES: usize = 5;
const FIRST: usize = 2;

/// The card has to be that much faster: it is not only the plug-in's.
const WORTH: f32 = 0.9;

/// Pixels of a frame that says which side is faster: of a small one the way to the plug-in's
/// process and back is most of it.
const LARGE: u64 = 500_000;

/// Frames on the processor after the first time it did not render on the card; twice as many
/// after each further one.
const REST: u32 = 16;
const LONGEST_REST: u32 = 1024;

/// One plug-in's way to the card.
#[derive(Default)]
pub(crate) struct Finding {
    pub(crate) found: Option<OnCard>,
    tried: Vec<[f32; 2]>,
    /// A small frame looked the same on both sides.
    alike: bool,
    /// Its effects that did not render on the card (it can go by a parameter), with the
    /// frames until they are asked again and how many there were this time.
    rest: HashMap<PrimPath, (u32, u32)>,
}

impl Finding {
    pub(crate) fn new(found: Option<OnCard>) -> Self {
        Finding {
            found,
            ..Finding::default()
        }
    }

    /// Where the next frame of `effect`, of `pixels`, is rendered. `forced`: what the user says.
    pub(crate) fn side(&mut self, effect: &PrimPath, pixels: u64, forced: Option<bool>) -> Side {
        if forced == Some(false) {
            return Side::Processor;
        }
        if let Some((left, _)) = self.rest.get_mut(effect)
            && *left > 0
        {
            *left -= 1;
            return Side::Processor;
        }
        match (forced, &self.found) {
            (Some(true), _) => Side::Card,
            (_, Some(found)) if found.card => Side::Card,
            (_, Some(_)) => Side::Processor,
            _ if self.alike && pixels < LARGE => Side::Processor,
            _ => Side::Both,
        }
    }

    /// `effect` did not render on the card.
    pub(crate) fn refused(&mut self, effect: &PrimPath) {
        let (left, length) = self.rest.entry(effect.clone()).or_default();
        *length = (*length * 2).clamp(REST, LONGEST_REST);
        *left = *length;
    }

    /// A frame of `pixels` was rendered both ways, in `ms`; the pictures are `apart`
    /// ([`apart`]). What it is, once that is known.
    pub(crate) fn tried(&mut self, ms: [f32; 2], apart: f32, pixels: u64) -> Option<OnCard> {
        if apart > SAME {
            self.found = Some(OnCard {
                card: true,
                apart,
                ms,
            });
            return self.found;
        }
        if pixels < LARGE {
            self.alike = true;
            return None;
        }
        self.tried.push(ms);
        if self.tried.len() < FRAMES {
            return None;
        }
        let middle = |side: usize| {
            let mut all: Vec<f32> = self.tried[FIRST..].iter().map(|t| t[side]).collect();
            all.sort_by(f32::total_cmp);
            all[all.len() / 2]
        };
        let ms = [middle(0), middle(1)];
        self.tried.clear();
        self.found = Some(OnCard {
            card: ms[1] < ms[0] * WORTH,
            apart,
            ms,
        });
        self.found
    }
}

/// Up to this many pixels across and down are looked at.
const LOOKED_AT: u32 = 96;

/// Some of the pixels of a rendered world at `depth`, straight ARGB from 0 to 1.
///
/// # Safety
/// `at` has the world's rows ([`Depth::world_bytes`] of the size of `output`).
pub(crate) unsafe fn sample(at: *const u8, depth: Depth, output: Rect) -> Vec<[f32; 4]> {
    let (w, h) = (output.width(), output.height());
    let step = |n: u32| n.div_ceil(LOOKED_AT).max(1) as usize;
    let row = depth.row_bytes(w);
    let mut out = Vec::new();
    for y in (0..h).step_by(step(h)) {
        for x in (0..w).step_by(step(w)) {
            // SAFETY: a pixel of the world, as the caller says.
            let pixel = unsafe {
                let p = at.add(y as usize * row + x as usize * depth.pixel_bytes());
                match depth {
                    Depth::Eight => std::array::from_fn(|k| f32::from(p.add(k).read()) / 255.0),
                    Depth::Sixteen => std::array::from_fn(|k| {
                        f32::from(p.cast::<u16>().add(k).read_unaligned()) / 32768.0
                    }),
                    Depth::Float => {
                        std::array::from_fn(|k| p.cast::<f32>().add(k).read_unaligned())
                    }
                    Depth::Card => {
                        std::array::from_fn(|k| p.cast::<f32>().add(3 - k).read_unaligned())
                    }
                }
            };
            out.push(pixel);
        }
    }
    out
}

/// How far two pictures are apart on average, as they are seen: 0 to 1.
pub(crate) fn apart(a: &[[f32; 4]], b: &[[f32; 4]]) -> f32 {
    if a.len() != b.len() {
        return 1.0;
    }
    let seen = |p: &[f32; 4]| {
        let alpha = p[0].clamp(0.0, 1.0);
        [alpha, p[1], p[2], p[3]].map(|v| v.clamp(0.0, 1.0) * alpha)
    };
    let sum: f32 = a
        .iter()
        .zip(b)
        .map(|(a, b)| {
            let (a, b) = (seen(a), seen(b));
            (0..4).map(|k| (a[k] - b[k]).abs()).sum::<f32>() / 4.0
        })
        // (Not a number: nothing anyone sees the same twice.)
        .map(|d| if d.is_finite() { d } else { 1.0 })
        .sum();
    sum / a.len().max(1) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn effect(name: &str) -> PrimPath {
        PrimPath::new(&format!("/comps/c/layers/l/effects/{name}")).unwrap()
    }

    #[test]
    fn a_plug_in_goes_where_its_picture_is_or_where_it_is_faster() {
        let one = effect("one");
        // Another picture: at once, however long it takes and small as it is.
        let mut card_only = Finding::default();
        assert_eq!(card_only.side(&one, 100, None), Side::Both);
        assert!(card_only.tried([10.0, 800.0], 0.06, 100).unwrap().card);
        assert_eq!(card_only.side(&one, LARGE, None), Side::Card);
        assert_eq!(card_only.side(&one, LARGE, Some(false)), Side::Processor);
        // The same picture: the faster, without the first frames.
        for (card_ms, card) in [(40.0, true), (95.0, false), (300.0, false)] {
            let mut finding = Finding::default();
            // (A small one says nothing about that.)
            assert_eq!(finding.tried([1.0, 2.0], 0.001, 100), None);
            assert_eq!(finding.side(&one, 100, None), Side::Processor);
            for n in 0..FRAMES {
                assert_eq!(finding.side(&one, LARGE, None), Side::Both);
                let slow = if n < FIRST { 1000.0 } else { 0.0 };
                let found = finding.tried([100.0, card_ms + slow], 0.001, LARGE);
                assert_eq!(found.is_some(), n + 1 == FRAMES);
            }
            assert_eq!(finding.found.unwrap().card, card, "{card_ms}");
            let side = if card { Side::Card } else { Side::Processor };
            assert_eq!(finding.side(&one, 100, None), side);
        }
    }

    /// One whose settings keep it off the card is asked again now and then, the others of the
    /// plug-in's are not held up by it.
    #[test]
    fn an_effect_that_stays_off_the_card_rests() {
        let (one, two) = (effect("one"), effect("two"));
        let mut finding = Finding::new(Some(OnCard {
            card: true,
            apart: 0.0,
            ms: [2.0, 1.0],
        }));
        for rest in [REST, 2 * REST] {
            assert_eq!(finding.side(&one, LARGE, None), Side::Card);
            finding.refused(&one);
            for _ in 0..rest {
                assert_eq!(finding.side(&one, LARGE, None), Side::Processor);
                assert_eq!(finding.side(&two, LARGE, None), Side::Card);
            }
        }
    }

    #[test]
    fn pictures_are_compared_as_they_are_seen() {
        let output = Rect {
            left: 0,
            top: 0,
            right: 2,
            bottom: 1,
        };
        let eight = [255u8, 255, 0, 51, 0, 9, 9, 9];
        let card = [0.2f32, 0.0, 1.0, 1.0, 0.5, 0.5, 0.5, 0.0];
        // SAFETY: worlds of two pixels.
        let (a, b) = unsafe {
            (
                sample(eight.as_ptr(), Depth::Eight, output),
                sample(card.as_ptr().cast(), Depth::Card, output),
            )
        };
        assert_eq!(b[0], [1.0, 1.0, 0.0, 0.2]);
        assert!(apart(&a, &b) < 1e-6, "{a:?} {b:?}");
        assert!(apart(&a, &[[1.0, 0.0, 0.0, 0.0]; 2]) > SAME);
    }
}
