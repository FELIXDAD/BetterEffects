//! Background preparation and panel painting. The stock path retains the
//! original single opaque rectangles.
use super::SkinStyle;
use crate::theme::color;
use egui::{ColorImage, Painter, Rect};
use std::sync::Arc;

/// Called off the UI thread after decoding a verified image.
pub fn prepare(image: ColorImage, _blur: u8) -> ColorImage {
    image
}

/// Bind the background once on a skin change.
pub(crate) fn apply(_style: SkinStyle, _image: Option<Arc<ColorImage>>, _low_end: bool) {}

#[inline]
pub fn paint_backdrop(painter: &Painter, rect: Rect) {
    painter.rect_filled(rect, 0.0, color::APP_BG);
}

#[inline]
pub fn paint_panel(painter: &Painter, rect: Rect) {
    painter.rect_filled(rect, 0.0, color::PANEL);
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
            let out = ctx.run_ui(Default::default(), |ui| {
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
            (texture, alpha, uploaded)
        };
        apply(style, Some(image.clone()), false);
        let (id, alpha, uploaded) = draw();
        assert!(id.is_some() && uploaded);
        assert_eq!(alpha, Some(204));
        assert_eq!(draw(), (id, alpha, false));
        apply(style, Some(image), true);
        assert_eq!(draw(), (None, Some(255), false));
        apply(crate::theme::skin_style(), None, false);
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
