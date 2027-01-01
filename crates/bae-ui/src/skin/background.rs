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
