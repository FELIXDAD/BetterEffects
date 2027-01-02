//! Timeline marks. Bake five symmetric profiles once per display scale and
//! palette, then draw the visible halves of a whole row in one textured mesh.

use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Profile {
    Linear,
    Ease,
    Hold,
    Auto,
    Dot,
}

const SHAPES: [Profile; 5] = [
    Profile::Linear,
    Profile::Ease,
    Profile::Hold,
    Profile::Auto,
    Profile::Dot,
];
const SIDE: f32 = 15.0;
const ROWS: usize = 5; // Dim, bright, selected dim/bright, peer tint mask.

impl Profile {
    fn new(interpolation: Interpolation, auto: bool) -> Self {
        match interpolation {
            Interpolation::Linear => Self::Linear,
            Interpolation::Bezier if auto => Self::Auto,
            Interpolation::Bezier => Self::Ease,
            Interpolation::Hold => Self::Hold,
        }
    }

    /// Half-widths of the unselected mark, selected face, surround and
    /// outer contour at distance y from the center, in logical points.
    fn spans(self, y: f32) -> [f32; 4] {
        let arc = |r: f32, d: f32| (r * r - d * d).max(0.).sqrt();
        let cap = |center: f32, radius: f32| {
            if y >= radius {
                0.
            } else {
                center + arc(radius - center, (y - center).max(0.))
            }
        };
        match self {
            Self::Linear => [0.35, 0.28, 1.88, 3.28].map(|r| {
                // A rotated square with rounded tips.
                let tangent = r * std::f32::consts::FRAC_1_SQRT_2;
                if y < tangent {
                    4. + arc(r, y)
                } else if y > 4. + tangent {
                    arc(r, y - 4.)
                } else {
                    4. + 2. * tangent - y
                }
            }),
            Self::Auto => [4.5, 4.4, 5.9, 7.4].map(|r| arc(r, y)),
            Self::Dot => [2.5, 2.84, 4.43, 5.84].map(|r| arc(r, y)),
            Self::Ease if y < 4.25 => [
                lobe(y, 1.5, 4.5, 2.85, 1.1, 4.5),
                lobe(y, 1.5, 4.5, 2.3, 3., 4.25),
                lobe(y, 3.1, 6.1, 1.2, 2.1, 4.25),
                lobe(y, 4.6, 7.5, 0., 1.7, 4.25),
            ],
            Self::Hold | Self::Ease => [cap(4., 4.5), cap(4.25, 4.5), cap(4.2, 6.1), cap(4.2, 7.5)],
        }
    }
}

/// Intersect a scanline with a cubic from the waist to the cap, with
/// vertical tangents at each end. Only evaluated when baking the atlas.
fn lobe(y: f32, waist: f32, cap: f32, a: f32, b: f32, height: f32) -> f32 {
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..10 {
        let t = (lo + hi) * 0.5;
        let u = 1. - t;
        if 3. * t * u * (u * a + t * b) + height * t * t * t < y {
            lo = t;
        } else {
            hi = t;
        }
    }
    let t = (lo + hi) * 0.5;
    waist + (cap - waist) * t * t * (3. - 2. * t)
}

fn atlas(n: usize, bright: Color32, dim: Color32, accent: Color32) -> egui::ColorImage {
    let mut image = egui::ColorImage::filled([SHAPES.len() * n, ROWS * n], Color32::TRANSPARENT);
    let scale = n as f32 / SIDE;
    let mid = n as f32 * 0.5;
    // Integrate horizontal spans, sampling only in the vertical direction.
    const SAMPLES: usize = 8;
    for (col, shape) in SHAPES.into_iter().enumerate() {
        for y in 0..n.div_ceil(2) {
            let spans: [[f32; 4]; SAMPLES] = std::array::from_fn(|i| {
                let dy = (mid - y as f32 - (i as f32 + 0.5) / SAMPLES as f32).abs() / scale;
                shape.spans(dy).map(|w| w * scale)
            });
            for x in 0..n.div_ceil(2) {
                let edge = mid - x as f32 - 1.;
                let mut coverage = [0.; 4];
                // The center pixel on odd grids straddles both halves.
                for span in &spans {
                    for (a, w) in coverage.iter_mut().zip(span) {
                        *a += (w - edge).min(w * 2.).clamp(0., 1.) / SAMPLES as f32;
                    }
                }
                let [fill, face, inner, outer] = coverage;
                let outline = accent.gamma_multiply(outer - inner);
                let body = dim.gamma_multiply(inner);
                let inks = [
                    dim.gamma_multiply(fill),
                    bright.gamma_multiply(fill),
                    body.blend(outline),
                    body.lerp_to_gamma(bright, face).blend(outline),
                    Color32::WHITE.gamma_multiply(fill),
                ];
                for (row, ink) in inks.into_iter().enumerate() {
                    for xx in [x, n - 1 - x] {
                        for yy in [y, n - 1 - y] {
                            image[(col * n + xx, row * n + yy)] = ink;
                        }
                    }
                }
            }
        }
    }
    image
}

#[derive(Clone)]
struct Atlas {
    texture: egui::TextureHandle,
    generation: u64,
    appearance: theme::Appearance,
}

fn texture(p: &egui::Painter, pixels: usize) -> egui::TextureId {
    let ctx = p.ctx();
    let id = Id::new(("timeline.keys", pixels));
    let generation = theme::skin_generation();
    let appearance = theme::appearance();
    if let Some(cached) = ctx.data(|d| d.get_temp::<Atlas>(id))
        && cached.generation == generation
        && cached.appearance == appearance
    {
        return cached.texture.id();
    }
    // Images bypass recoloring of egui's standard mesh by the shell.
    let bright = if theme::active_skin().is_some() {
        theme::shade(color::KEYFRAME)
    } else {
        theme::shade(Color32::from_gray(176))
    };
    let image = atlas(
        pixels,
        bright,
        theme::shade(Color32::from_gray(106)),
        theme::shade(color::ACCENT),
    );
    let texture = ctx.load_texture("timeline.keys", image, egui::TextureOptions::NEAREST);
    let tid = texture.id();
    ctx.data_mut(|d| {
        d.insert_temp(
            id,
            Atlas {
                texture,
                generation,
                appearance,
            },
        )
    });
    tid
}

#[derive(Default)]
pub(super) struct Marks {
    pub(super) tint: Option<Color32>,
    mesh: egui::Mesh,
    pixels: f32,
}

impl Marks {
    pub(super) fn key(
        &mut self,
        p: &egui::Painter,
        center: Pos2,
        key: &Keyframe,
        selected: bool,
        previous: Option<&Keyframe>,
        next: Option<&Keyframe>,
    ) {
        if key.flags.roving {
            self.add(p, center, [(Profile::Dot, true); 2], selected);
            return;
        }
        // Use the actual neighbors, including keys outside the viewport
        // and keys culled at subpixel spacing on dense tracks.
        let auto = key.flags.temporal_auto_bezier;
        let incoming = previous.is_some_and(|k| k.interp_out != Interpolation::Hold);
        let outgoing = next.is_some_and(|k| {
            key.interp_out == Interpolation::Hold || k.interp_in != Interpolation::Hold
        });
        self.add(
            p,
            center,
            [
                (Profile::new(key.interp_in, auto), incoming),
                (Profile::new(key.interp_out, auto), outgoing),
            ],
            selected,
        );
    }

    pub(super) fn summary(&mut self, p: &egui::Painter, center: Pos2) {
        self.add(p, center, [(Profile::Dot, true); 2], false);
    }

    fn add(
        &mut self,
        p: &egui::Painter,
        center: Pos2,
        sides: [(Profile, bool); 2],
        selected: bool,
    ) {
        let scale = p.pixels_per_point();
        if self.pixels == 0. {
            self.pixels = (SIDE * scale).round().clamp(1., 120.);
            self.mesh.texture_id = texture(p, self.pixels as usize);
        }
        let size = self.pixels / scale;
        let min = (center * scale - egui::Vec2::splat(self.pixels * 0.5)).round() / scale;
        let mut tile = |(shape, bright): (Profile, bool), left: f32, right: f32| {
            let col = shape as usize as f32;
            let row = (usize::from(selected) * 2 + usize::from(bright)) as f32;
            let uv = |y: f32| {
                Rect::from_min_max(
                    pos2((col + left) / SHAPES.len() as f32, y / ROWS as f32),
                    pos2((col + right) / SHAPES.len() as f32, (y + 1.) / ROWS as f32),
                )
            };
            let rect =
                Rect::from_min_max(min + vec2(left * size, 0.), min + vec2(right * size, size));
            self.mesh.add_rect_with_uv(rect, uv(row), Color32::WHITE);
            if let Some(tint) = self.tint {
                self.mesh.add_rect_with_uv(rect, uv(4.), tint);
            }
        };
        if sides[0] == sides[1] {
            tile(sides[0], 0., 1.);
        } else {
            // The center column belongs to the outgoing half, also at 2x.
            let split = (7. * self.pixels / SIDE).round() / self.pixels;
            tile(sides[0], 0., split);
            tile(sides[1], split, 1.);
        }
    }

    pub(super) fn paint(self, p: &egui::Painter) {
        if !self.mesh.is_empty() {
            p.add(self.mesh);
        }
    }
}

#[cfg(test)]
mod tests;
