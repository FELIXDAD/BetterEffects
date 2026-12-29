//! Whether a plug-in that can render on the graphics card does so, or renders on the
//! processor.
//!
//! AE gives such plug-ins the card whatever the project's depth. Here a frame has to go to the
//! plug-in's process and back, which can take longer than the card saves, and a plug-in does not
//! say when the processor is no good to it: AI Relight writes an error into its picture there.
//! So BAE finds out before the plug-in's first frame, with a picture of its own: both sides
//! render it. All frames come from the side it is then, in previews and exports, here and in
//! the next sessions, until the plug-in's file, the graphics card or its driver is another.

pub use bae_aex_host::let_on_card;

use bae_aex_host::ipc::{Depth, Rect};
use serde::{Deserialize, Serialize};

/// The size of the picture both sides render: large enough for what the way there and back
/// takes to be in proportion.
pub(crate) const PICTURE: [u32; 2] = [1920, 1080];

/// How often each side renders it. The first time takes the plug-in's preparations and does
/// not count, the fastest of the others does.
pub(crate) const TIMES: usize = 3;

/// For how many frames it is put off while neither side renders the picture.
pub(crate) const TRIES: u8 = 3;

/// How much of the processor's time the card may take: about as fast is no reason to use it,
/// or every computer would come to another answer.
const WORTH: f32 = 0.8;

/// What was found out about a plug-in.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct OnCard {
    pub why: Why,
    /// Milliseconds of the picture on the processor and on the card.
    pub ms: [f32; 2],
}

/// Why it renders where it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Why {
    /// On the card: the same picture, and faster.
    Faster,
    /// On the card: another picture, or the only one. AE has it from the card.
    OnlyThere,
    /// On the processor: the same picture, about as fast or faster.
    NotFaster,
    /// On the processor: nothing comes from the card.
    Empty,
    /// On the processor: it failed on the card, now or later.
    Failed,
}

impl OnCard {
    /// It renders on the card.
    pub fn card(&self) -> bool {
        matches!(self.why, Why::Faster | Why::OnlyThere)
    }
}

impl std::fmt::Display for OnCard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let why = match self.why {
            Why::Faster => "graphics card (the same picture, faster)",
            Why::OnlyThere => "graphics card (the processor's picture is another one)",
            Why::NotFaster => "processor (the same picture, the graphics card is not much faster)",
            Why::Empty => "processor (nothing comes from the graphics card)",
            Why::Failed => "processor (it failed on the graphics card)",
        };
        let [processor, card] = self.ms;
        write!(
            f,
            "{why}; {processor:.1} ms on the processor, {card:.1} ms on the graphics card"
        )
    }
}

/// What one side made of the picture.
#[derive(Default)]
pub(crate) struct Tried {
    /// Milliseconds.
    pub(crate) ms: f32,
    /// Some of its pixels ([`sample`]); `None`: it failed.
    pub(crate) pixels: Option<Vec<[f32; 4]>>,
}

/// Where the plug-in renders from now on.
pub(crate) fn decide(processor: &Tried, card: &Tried) -> OnCard {
    let why = match (&processor.pixels, &card.pixels) {
        (_, None) => Why::Failed,
        (None, Some(_)) => Why::OnlyThere,
        (Some(own), Some(theirs)) if !alike(own, theirs) => match is_empty(theirs) {
            true => Why::Empty,
            false => Why::OnlyThere,
        },
        _ if card.ms < processor.ms * WORTH => Why::Faster,
        _ => Why::NotFaster,
    };
    let ms = [processor.ms, card.ms];
    OnCard { why, ms }
}

/// Up to this many pixels across and down are looked at.
const LOOKED_AT: u32 = 128;

/// Some of the pixels of a rendered world at `depth`, straight ARGB from 0 to 1.
pub(crate) fn sample(rows: &[u8], depth: Depth, output: Rect) -> Vec<[f32; 4]> {
    let (w, h) = (output.width(), output.height());
    let step = |n: u32| n.div_ceil(LOOKED_AT).max(1) as usize;
    let row = depth.row_bytes(w);
    let float = |b: &[u8], k: usize| f32::from_ne_bytes(b[4 * k..4 * k + 4].try_into().unwrap());
    let mut out = Vec::new();
    for y in (0..h as usize).step_by(step(h)) {
        for x in (0..w as usize).step_by(step(w)) {
            let p = &rows[y * row + x * depth.pixel_bytes()..];
            out.push(std::array::from_fn(|k| match depth {
                Depth::Eight => f32::from(p[k]) / 255.0,
                Depth::Sixteen => f32::from(u16::from_ne_bytes([p[2 * k], p[2 * k + 1]])) / 32768.0,
                Depth::Float => float(p, k),
                Depth::Card => float(p, 3 - k),
            }));
        }
    }
    out
}

/// A pixel as it is seen: alpha, and the colour as much as that shows of it.
fn seen(p: &[f32; 4]) -> [f32; 4] {
    // (Nothing, too, where it is no number.)
    let whole = |v: f32| if v > 0.0 { v.min(1.0) } else { 0.0 };
    let alpha = whole(p[0]);
    [
        alpha,
        whole(p[1]) * alpha,
        whole(p[2]) * alpha,
        whole(p[3]) * alpha,
    ]
}

/// Whether two pictures are the same to the eye: up to 2 levels of 255 apart on average, and
/// nowhere much. (Those of ProductionCrate's 54 are 0 to 0.1 levels; an error in small letters
/// is in few pixels, but plain there.)
fn alike(a: &[[f32; 4]], b: &[[f32; 4]]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let (mut sum, mut plain) = (0.0, 0);
    for (a, b) in a.iter().zip(b) {
        let (a, b) = (seen(a), seen(b));
        let off = (0..4).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max);
        sum += off;
        plain += usize::from(off > 0.1);
    }
    let of = a.len().max(1) as f32;
    sum / of <= 2.0 / 255.0 && plain as f32 / of <= 0.002
}

/// Whether there is nothing to see: all transparent, or black.
fn is_empty(picture: &[[f32; 4]]) -> bool {
    picture
        .iter()
        .all(|p| seen(p)[1..].iter().all(|v| *v < 1.0 / 255.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GREY: [f32; 4] = [1.0, 0.5, 0.5, 0.5];

    fn tried(ms: f32, pixels: Vec<[f32; 4]>) -> Tried {
        Tried {
            ms,
            pixels: Some(pixels),
        }
    }

    fn why(processor: Tried, card: Tried) -> Why {
        decide(&processor, &card).why
    }

    #[test]
    fn the_same_picture_comes_from_the_card_where_that_is_much_faster() {
        let picture = || vec![GREY; 1000];
        // Rounded elsewhere is the same.
        let near = || vec![[1.0, 0.501, 0.499, 0.5]; 1000];
        for (ms, expected) in [
            (300.0, Why::NotFaster),
            (99.0, Why::NotFaster),
            (81.0, Why::NotFaster),
            (79.0, Why::Faster),
        ] {
            assert_eq!(why(tried(100.0, picture()), tried(ms, near())), expected);
        }
    }

    #[test]
    fn another_picture_comes_from_the_card_unless_there_is_nothing_on_it() {
        let picture = || vec![GREY; 1000];
        // Words of an error, in one pixel of a hundred.
        let mut words = picture();
        (0..10).for_each(|k| words[k * 100] = [1.0; 4]);
        assert_eq!(
            why(tried(1.0, words), tried(800.0, picture())),
            Why::OnlyThere
        );
        for nothing in [[0.0; 4], [0.0, 1.0, 1.0, 1.0], [1.0, 0.0, 0.0, 0.0]] {
            let nothing = || vec![nothing; 1000];
            assert_eq!(
                why(tried(100.0, picture()), tried(1.0, nothing())),
                Why::Empty
            );
            assert_eq!(
                why(tried(100.0, nothing()), tried(200.0, picture())),
                Why::OnlyThere
            );
            // Both: what it draws is not to be seen on this picture.
            let card = tried(1.0, nothing());
            assert_eq!(why(tried(100.0, nothing()), card), Why::Faster);
        }
        // What is no number is nothing.
        let none = vec![[f32::NAN; 4]; 1000];
        assert_eq!(why(tried(1.0, picture()), tried(1.0, none)), Why::Empty);
    }

    #[test]
    fn it_goes_where_it_does_not_fail() {
        let picture = || vec![GREY; 1000];
        let failed = Tried::default;
        assert_eq!(why(tried(100.0, picture()), failed()), Why::Failed);
        assert_eq!(why(failed(), tried(100.0, picture())), Why::OnlyThere);
        assert_eq!(why(failed(), failed()), Why::Failed);
        assert!(!decide(&failed(), &failed()).card());
    }

    #[test]
    fn worlds_of_every_depth_are_read_alike() {
        let output = Rect::sized(2, 1);
        let bytes = |v: &[f32]| v.iter().flat_map(|v| v.to_ne_bytes()).collect::<Vec<u8>>();
        let sixteen = [32768u16, 0, 16384, 32768, 0, 0, 0, 0];
        let worlds = [
            (Depth::Eight, vec![255, 0, 128, 255, 0, 0, 0, 0]),
            (
                Depth::Sixteen,
                sixteen.iter().flat_map(|v| v.to_ne_bytes()).collect(),
            ),
            (
                Depth::Float,
                bytes(&[1.0, 0.0, 0.5, 1.0, 0.0, 0.0, 0.0, 0.0]),
            ),
            (
                Depth::Card,
                bytes(&[1.0, 0.5, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0]),
            ),
        ];
        for (depth, mut rows) in worlds {
            rows.resize(depth.world_bytes(2, 1), 0);
            let read = sample(&rows, depth, output);
            assert!(
                alike(&read, &[[1.0, 0.0, 0.5, 1.0], [0.0; 4]]),
                "{depth:?}: {read:?}"
            );
        }
    }
}
