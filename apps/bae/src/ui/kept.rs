//! A window's picture that stays, so that only what changed of it is drawn: without a
//! graphics card the processor draws the window and the frames of a comp, one after the
//! other, and the whole window took it so long that next to nothing was left for them (a
//! comp that drew 4 frames a second showed one in ten).

use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher as _};

use egui::epaint::{ClippedPrimitive, Primitive};
use rustc_hash::FxHasher;

/// A part of the window, in pixels: from, and to.
pub(super) type Area = [i32; 4];

/// One mesh of the window: all that says how it looks, and where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Piece {
    pub looks: u64,
    pub area: Area,
}

/// More parts than this are drawn as fewer, larger ones: whatever reaches into several is
/// drawn once for each.
const PARTS: usize = 4;

/// What the pictures of the window's textures are now: a number that changes with them.
pub(super) type Versions = HashMap<egui::TextureId, u64>;

fn meet(a: Area, b: Area) -> Area {
    [
        a[0].max(b[0]),
        a[1].max(b[1]),
        a[2].min(b[2]),
        a[3].min(b[3]),
    ]
}

fn join(a: Area, b: Area) -> Area {
    [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[2].max(b[2]),
        a[3].max(b[3]),
    ]
}

/// Its pixels.
pub(super) fn size(a: Area) -> i64 {
    i64::from((a[2] - a[0]).max(0)) * i64::from((a[3] - a[1]).max(0))
}

/// The pieces of `jobs` in a window of `window` pixels.
pub(super) fn pieces(
    jobs: &[ClippedPrimitive],
    ppp: f32,
    window: [u32; 2],
    versions: &Versions,
) -> Vec<Piece> {
    let all = [0, 0, window[0] as i32, window[1] as i32];
    jobs.iter()
        .enumerate()
        .map(|(n, job)| {
            let mut looks = FxHasher::default();
            let bounds = match &job.primitive {
                Primitive::Mesh(mesh) => {
                    mesh.texture_id.hash(&mut looks);
                    versions.get(&mesh.texture_id).hash(&mut looks);
                    looks.write(bytemuck::cast_slice(&mesh.indices));
                    looks.write(bytemuck::cast_slice(&mesh.vertices));
                    mesh.calc_bounds()
                }
                // (Nothing says what it draws: it is another one each time.)
                Primitive::Callback(callback) => {
                    static TIMES: std::sync::atomic::AtomicU64 =
                        std::sync::atomic::AtomicU64::new(0);
                    let time = TIMES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    (n, time).hash(&mut looks);
                    callback.rect
                }
            };
            let clip = job.clip_rect;
            for side in [clip.min.x, clip.min.y, clip.max.x, clip.max.y] {
                side.to_bits().hash(&mut looks);
            }
            let seen = clip.intersect(bounds);
            let area = match seen.is_positive() {
                // (A pixel more: how edges are rounded is the GPU's business.)
                true => meet(
                    all,
                    [
                        (seen.min.x * ppp).floor() as i32 - 1,
                        (seen.min.y * ppp).floor() as i32 - 1,
                        (seen.max.x * ppp).ceil() as i32 + 1,
                        (seen.max.y * ppp).ceil() as i32 + 1,
                    ],
                ),
                false => [0; 4],
            };
            Piece {
                looks: looks.finish(),
                area,
            }
        })
        .collect()
}

/// Where the window looks different with the pieces `now` than with those `before`. Pieces
/// that are in both, in the same order, are drawn the same; all others are looked at with
/// everything that is over and under them.
pub(super) fn changed(before: &[Piece], now: &[Piece]) -> Vec<Area> {
    let mut at: HashMap<u64, VecDeque<usize>> = HashMap::new();
    for (i, piece) in before.iter().enumerate() {
        at.entry(piece.looks).or_default().push_back(i);
    }
    let mut stays: HashSet<usize> = HashSet::new();
    let (mut next, mut out) = (0, Vec::new());
    for piece in now {
        let same = at.get_mut(&piece.looks).and_then(|places| {
            while places.front().is_some_and(|i| *i < next) {
                places.pop_front();
            }
            places.pop_front()
        });
        match same {
            Some(i) => {
                stays.insert(i);
                next = i + 1;
            }
            None => out.push(piece.area),
        }
    }
    let gone = before
        .iter()
        .enumerate()
        .filter(|(i, _)| !stays.contains(i));
    out.extend(gone.map(|(_, piece)| piece.area));
    fewer(out)
}

/// The same places as at most [`PARTS`]: those are put together that grow least by it.
fn fewer(mut areas: Vec<Area>) -> Vec<Area> {
    areas.retain(|a| size(*a) > 0);
    // (Hundreds of small ones: a list that scrolls.)
    if areas.len() > 64 {
        return vec![areas.into_iter().reduce(join).expect("more than one")];
    }
    loop {
        let mut best: Option<(i64, usize, usize)> = None;
        for i in 0..areas.len() {
            for j in i + 1..areas.len() {
                let more = size(join(areas[i], areas[j])) - size(areas[i]) - size(areas[j]);
                if best.is_none_or(|b| more < b.0) {
                    best = Some((more, i, j));
                }
            }
        }
        match best {
            Some((more, i, j)) if more <= 0 || areas.len() > PARTS => {
                let other = areas.swap_remove(j);
                areas[i] = join(areas[i], other);
            }
            _ => return areas,
        }
    }
}

/// `jobs` as they are drawn in `part` alone, on `ground`.
pub(super) fn within(
    part: Area,
    jobs: &[ClippedPrimitive],
    pieces: &[Piece],
    ppp: f32,
    ground: egui::Color32,
) -> Vec<ClippedPrimitive> {
    let rect = egui::Rect::from_min_max(
        egui::pos2(part[0] as f32 / ppp, part[1] as f32 / ppp),
        egui::pos2(part[2] as f32 / ppp, part[3] as f32 / ppp),
    );
    let mut mesh = egui::Mesh::default();
    mesh.add_colored_rect(rect, ground);
    let mut out = vec![ClippedPrimitive {
        clip_rect: rect,
        primitive: Primitive::Mesh(mesh),
    }];
    for (job, piece) in jobs.iter().zip(pieces) {
        if size(meet(part, piece.area)) > 0 {
            out.push(ClippedPrimitive {
                clip_rect: job.clip_rect.intersect(rect),
                primitive: job.primitive.clone(),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(looks: u64, area: Area) -> Piece {
        Piece { looks, area }
    }

    #[test]
    fn only_what_is_not_the_same_as_before_is_drawn_again() {
        let [a, b, c] = [
            piece(1, [0, 0, 100, 100]),
            piece(2, [10, 10, 20, 20]),
            piece(3, [50, 50, 60, 60]),
        ];
        assert!(changed(&[a, b, c], &[a, b, c]).is_empty());
        // Another picture in the same place, one that moved, one that is gone.
        assert_eq!(changed(&[a, b, c], &[a, piece(9, b.area), c]), [b.area]);
        let moved = piece(8, [12, 10, 22, 20]);
        assert_eq!(changed(&[a, b, c], &[a, moved, c]), [[10, 10, 22, 20]]);
        assert_eq!(changed(&[a, b, c], &[a, b]), [c.area]);
        // The same pieces in another order: what was under is over now.
        let areas = changed(&[a, b, c], &[a, c, b]);
        assert!(
            areas.contains(&b.area) || areas.contains(&c.area),
            "{areas:?}"
        );
        // One of two that look the same is gone.
        assert_eq!(changed(&[b, b, c], &[b, c]).len(), 1);
    }

    #[test]
    fn many_places_become_a_few() {
        let spots = |n: i32| {
            (0..n)
                .map(|i| [i * 10, 0, i * 10 + 2, 2])
                .collect::<Vec<_>>()
        };
        assert_eq!(fewer(spots(3)).len(), 3);
        for n in [9, 200] {
            let parts = fewer(spots(n));
            assert!(parts.len() <= PARTS);
            let whole = parts.into_iter().reduce(join).unwrap();
            assert_eq!(whole, [0, 0, n * 10 - 8, 2]);
        }
        assert_eq!(
            fewer(vec![[0, 0, 9, 9], [2, 2, 4, 4], [5, 5, 5, 9]]),
            [[0, 0, 9, 9]]
        );
    }
}
