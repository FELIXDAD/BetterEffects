//! A matte that several layers of a comp use. Each asks for the part of it that it covers, and
//! as those are hardly ever the same rectangle, the effects of the matte drew once for each
//! layer. Where the layers lie over one another, one picture for all of them is less to draw
//! (#2763); where they are far apart, or few, each still has its own.
//!
//! Only in previews: an export stays the same to the last bit.

use super::cover::shows;
use super::*;

/// The parts of mattes that several layers of a comp take theirs from.
pub(super) struct Shared {
    /// The comp: it stays where it is while its layers are planned.
    comp: *const RenderComp,
    /// By the matte's index.
    parts: Vec<(usize, IRect)>,
}

impl Default for Shared {
    fn default() -> Self {
        Self {
            comp: std::ptr::null(),
            parts: Vec::new(),
        }
    }
}

impl Shared {
    /// What is drawn of matte `index` of `comp` for a layer that needs `needed` of it.
    pub fn part(&self, comp: &RenderComp, index: usize, needed: IRect) -> Option<IRect> {
        let mut parts = self.parts.iter().filter(|(matte, _)| *matte == index);
        let (_, part) = parts.next().filter(|_| std::ptr::eq(self.comp, comp))?;
        part.contains(&needed).then_some(*part)
    }
}

/// One rectangle for all of `parts`, if that is clearly less to draw than each for itself, and
/// takes no more than twice the memory of the largest. (Four fifths: with less to gain the
/// pictures of layers that move against one another change their size in every frame for
/// nothing. As measured by who reported it, not on our computers yet.)
fn joined(parts: &mut Vec<IRect>) -> Option<IRect> {
    // (The same rectangle is one picture as it is.)
    parts.sort_unstable_by_key(|r| (r.x0, r.y0, r.x1, r.y1));
    parts.dedup();
    let all = parts.iter().fold(IRect::EMPTY, |all, r| all.union(r));
    let (sum, most) = (parts.iter()).fold((0, 0), |(sum, most), r| {
        (sum + r.area(), r.area().max(most))
    });
    (parts.len() > 1 && all.area() * 5 <= sum * 4 && all.area() <= most * 2).then_some(all)
}

impl Builder<'_, '_> {
    /// The mattes in `comp`, of which `region` is drawn, that are drawn once for several
    /// layers. `hidden`: the layers nothing shows of ([`cover::Cover::hidden`]).
    #[inline(never)]
    pub(super) fn shared_mattes(
        &mut self,
        comp: &RenderComp,
        hidden: &[bool],
        region: IRect,
        scale: f64,
    ) -> Shared {
        let preview = self.purpose == crate::RenderPurpose::Preview;
        let mut parts = Vec::new();
        if preview && !self.whole_layers && crate::testing::shown_as_read() {
            let mut users: Vec<(usize, usize)> = (comp.layers.iter().enumerate())
                .filter(|(i, l)| shows(l) && !hidden[*i] && !l.adjustment && l.opacity > 0.0)
                .filter_map(|(i, l)| Some((l.track_matte.as_ref()?.layer, i)))
                .collect();
            users.sort_unstable();
            for users in users.chunk_by(|a, b| a.0 == b.0).filter(|u| u.len() > 1) {
                let matte = users[0].0;
                let Some(layer) = comp.layers.get(matte).filter(|l| l.active) else {
                    continue;
                };
                // (Without effects there is little to draw twice. Those whose parts are no
                // better than the same are asked for what each layer covers.)
                let effects = self.plan_effects(layer);
                if effects.is_empty() || in_parts(&effects).is_none() {
                    continue;
                }
                let mut covered: Vec<_> = (users.iter())
                    .filter_map(|(_, i)| self.matte_part(comp, &comp.layers[*i], region, scale))
                    .collect();
                parts.extend(joined(&mut covered).map(|part| (matte, part)));
            }
        }
        Shared { comp, parts }
    }

    /// What `layer` asks of its matte for `region`, as far as is known before it is planned: a
    /// plain picture that is not turned, whose effects draw nothing around it.
    fn matte_part(
        &mut self,
        comp: &RenderComp,
        layer: &RenderLayer,
        region: IRect,
        scale: f64,
    ) -> Option<IRect> {
        let bare = RenderLayer {
            effects: Vec::new(),
            ..layer.clone()
        };
        let placed = self.placed(&bare, scale)?;
        // (Whether it is one whose extent is known.)
        placed.extent(&bare)?;
        if !layer.effects.is_empty() && self.draws_around(comp, layer, &placed, scale) {
            return None;
        }
        let content = Rect::from_size(f64::from(placed.size[0]), f64::from(placed.size[1]));
        let at = placement(comp, layer, &[], &content, scale);
        let (part, ..) = placed_bounds(&at, units(&content, scale), region, scale)?;
        (!part.is_empty()).then_some(part)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_are_joined_where_that_is_less_to_draw() {
        let at = |x: i32, y: i32| IRect::new(x, y, x + 100, y + 50);
        let joined = |parts: &[IRect]| joined(&mut parts.to_vec());
        assert_eq!(joined(&[at(0, 0)]), None);
        assert_eq!(joined(&[at(0, 0), at(0, 0)]), None, "one picture as it is");
        assert_eq!(
            joined(&[at(0, 0), at(10, 5)]),
            Some(IRect::new(0, 0, 110, 55))
        );
        assert_eq!(joined(&[at(0, 0), at(70, 0)]), None, "hardly less");
        assert_eq!(joined(&[at(0, 0), at(300, 200)]), None, "far apart");
        // Less to draw, but more than twice the memory of one.
        let row: Vec<_> = (0..12).map(|i| at(i * 12, 0)).collect();
        assert_eq!(joined(&row), None);
        assert_eq!(joined(&row[..8]), Some(IRect::new(0, 0, 184, 50)));
    }
}
