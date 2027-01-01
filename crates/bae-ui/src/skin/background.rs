//! Background preparation and panel painting. The stock path retains the
//! original single opaque rectangles.
use super::SkinStyle;
use crate::theme::color;
use egui::{Color32, ColorImage, Painter, Rect, TextureHandle};
use std::cell::{Cell, RefCell};
use std::sync::Arc;

/// Called off the UI thread after decoding a verified, single-frame image.
/// Three separable boxes share the requested support. Work is linear in
/// the image area and scratch space is a single row or column.
pub fn prepare(mut image: ColorImage, blur: u8) -> ColorImage {
    let [width, height] = image.size;
    if blur == 0 || width == 0 || height == 0 {
        return image;
    }
    let mut line = vec![Color32::TRANSPARENT; width.max(height)];
    for pass in 0..3 {
        let radius = (usize::from(blur.min(32)) + pass) / 3;
        if radius == 0 {
            continue;
        }
        for row in image.pixels.chunks_exact_mut(width) {
            blur_line(row, &mut line[..width], 1, radius);
        }
        for x in 0..width {
            blur_line(&mut image.pixels[x..], &mut line[..height], width, radius);
        }
    }
    image
}

/// Clamp samples at both ends. Average premultiplied channels together so
/// transparent pixels cannot introduce dark fringes.
fn blur_line(pixels: &mut [Color32], line: &mut [Color32], stride: usize, radius: usize) {
    for (i, dst) in line.iter_mut().enumerate() {
        *dst = pixels[i * stride];
    }
    let last = line.len() - 1;
    let count = (2 * radius + 1) as u32;
    let mut sum = [count / 2; 4];
    for i in 0..=2 * radius {
        let pixel = line[i.saturating_sub(radius).min(last)].to_array();
        for (total, sample) in sum.iter_mut().zip(pixel) {
            *total += u32::from(sample);
        }
    }
    for i in 0..line.len() {
        let [r, g, b, a] = sum.map(|v| (v / count) as u8);
        pixels[i * stride] = Color32::from_rgba_premultiplied(r, g, b, a);
        let old = line[i.saturating_sub(radius)].to_array();
        let new = line[(i + radius + 1).min(last)].to_array();
        for j in 0..4 {
            sum[j] = sum[j] - u32::from(old[j]) + u32::from(new[j]);
        }
    }
}

struct Backdrop {
    image: Arc<ColorImage>,
    textures: Vec<(egui::Context, TextureHandle)>,
}

impl Backdrop {
    fn texture(&mut self, ctx: &egui::Context) -> egui::TextureId {
        if let Some((_, texture)) = self.textures.iter().find(|(owner, _)| owner == ctx) {
            return texture.id();
        }
        let texture = ctx.load_texture(
            "skin.background",
            self.image.clone(),
            egui::TextureOptions::LINEAR,
        );
        let id = texture.id();
        self.textures.push((ctx.clone(), texture));
        id
    }
}

type Paint = fn(&Painter, Rect);
thread_local! {
    static BACKDROP: Cell<Paint> = const { Cell::new(solid) };
    static PANEL: Cell<(u8, Color32)> = const { Cell::new((0, color::PANEL)) };
    static INTERIOR: Cell<Paint> = const { Cell::new(opaque) };
    static IMAGE: RefCell<Option<Backdrop>> = const { RefCell::new(None) };
}

/// Bind on a skin change. The stock painters never access the texture cache.
pub(crate) fn apply(style: SkinStyle, image: Option<Arc<ColorImage>>, low_end: bool) {
    let enabled = style.custom && !low_end;
    let opacity = if enabled {
        style.background.opacity
    } else {
        1.
    };
    let radius = style.shape.radius.unwrap_or(0);
    PANEL.set((radius, color::PANEL.gamma_multiply(opacity)));
    INTERIOR.set(if opacity < 1. || radius > 0 {
        |_, _| {}
    } else {
        opaque
    });
    let image = image.filter(|i| enabled && !i.size.contains(&0));
    BACKDROP.set(if image.is_some() { picture } else { solid });
    IMAGE.with_borrow_mut(|current| {
        if let (Some(old), Some(next)) = (&*current, &image)
            && Arc::ptr_eq(&old.image, next)
        {
            return;
        }
        *current = image.map(|image| Backdrop {
            image,
            textures: Vec::new(),
        });
    });
}

fn solid(painter: &Painter, rect: Rect) {
    painter.rect_filled(rect, 0.0, color::APP_BG);
}

fn picture(painter: &Painter, rect: Rect) {
    solid(painter, rect);
    if !rect.is_positive() {
        return;
    }
    IMAGE.with_borrow_mut(|image| {
        let Some(bg) = image else { return };
        // Crop symmetrically to cover the dock without stretching the image.
        let [w, h] = bg.image.size;
        let size = egui::vec2(w as f32, h as f32);
        let scale = (rect.size() / size).max_elem();
        let uv = Rect::from_center_size(egui::pos2(0.5, 0.5), rect.size() / (size * scale));
        painter.image(bg.texture(painter.ctx()), rect, uv, Color32::WHITE);
    });
}

fn opaque(painter: &Painter, rect: Rect) {
    painter.rect_filled(rect, 0.0, color::PANEL);
}

#[inline]
pub fn paint_backdrop(painter: &Painter, rect: Rect) {
    BACKDROP.get()(painter, rect);
}

#[inline]
pub fn paint_panel(painter: &Painter, rect: Rect) {
    let (radius, fill) = PANEL.get();
    painter.rect_filled(rect, radius, fill);
}

/// A panel that also fills its content area must not stack two translucent
/// fills or square off the corners of the dock's panel.
#[inline]
pub fn paint_panel_interior(painter: &Painter, rect: Rect) {
    INTERIOR.get()(painter, rect);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Color32, ColorImage};

    #[test]
    fn skin_background_uploads_once_and_turns_off_on_slow_machines() {
        let ctx = crate::testing::ctx_with_fonts();
        let mut style = crate::theme::skin_style();
        style.custom = true;
        style.background.opacity = 0.8;
        let image = std::sync::Arc::new(ColorImage::filled([8, 4], Color32::BLUE));
        let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(128., 96.));
        let panel = area.shrink(8.);
        let draw = || {
            let mut out = ctx.run_ui(Default::default(), |ui| {
                paint_backdrop(ui.painter(), area);
                paint_panel(ui.painter(), panel);
            });
            let texture = out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Mesh(m) if m.calc_bounds() == area => Some(m.texture_id),
                _ => None,
            });
            let alpha = out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.rect == panel => Some(r.fill.a()),
                _ => None,
            });
            let uploaded = out
                .textures_delta
                .set
                .iter()
                .any(|(id, _)| Some(*id) == texture);
            out.textures_delta.clear();
            (texture, alpha, uploaded)
        };
        apply(style, Some(image.clone()), false);
        let (id, alpha, uploaded) = draw();
        assert!(id.is_some() && uploaded);
        assert_eq!(alpha, Some(204));
        apply(style, Some(image.clone()), false);
        assert_eq!(draw(), (id, alpha, false));
        apply(style, Some(image), true);
        assert_eq!(draw(), (None, Some(255), false));
        apply(crate::theme::skin_style(), None, false);
    }

    #[test]
    fn skin_panel_uses_one_translucent_fill_and_restores_the_stock_interior() {
        let ctx = crate::testing::ctx_with_fonts();
        let area = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(128., 96.));
        let draw = || {
            let mut out = ctx.run_ui(Default::default(), |ui| {
                paint_panel(ui.painter(), area);
                paint_panel_interior(ui.painter(), area);
            });
            out.textures_delta.clear();
            out.shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Rect(r) if r.rect == area => {
                        Some((r.corner_radius.nw, r.fill.a()))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let mut style = crate::theme::skin_style();
        style.custom = true;
        style.shape.radius = Some(6);
        style.background.opacity = 0.8;
        apply(style, None, false);
        assert_eq!(draw(), [(6, 204)]);
        apply(crate::theme::skin_style(), None, false);
        assert_eq!(draw(), [(0, 255), (0, 255)]);
    }

    #[test]
    fn skin_background_blurs_premultiplied_color_once() {
        let mut image = ColorImage::filled([7, 5], Color32::TRANSPARENT);
        image[(3, 2)] = Color32::RED;
        assert_eq!(prepare(image.clone(), 0).pixels, image.pixels);
        let soft = prepare(image, 2);
        let c = soft[(3, 2)];
        assert!(c.r() > 0 && c.r() < 255);
        assert_eq!(c.r(), c.a());
        assert_eq!(soft[(3, 1)], soft[(3, 3)]);
        assert_eq!(soft[(2, 2)], soft[(4, 2)]);
        let solid = ColorImage::filled([1, 2], Color32::BLUE);
        assert_eq!(prepare(solid.clone(), 32).pixels, solid.pixels);
    }
}
