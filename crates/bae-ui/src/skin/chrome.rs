//! Bind the panel and control painters only when the skin changes.
use super::SkinStyle;

pub(crate) fn apply(style: SkinStyle) {
    let _ = style;
    // Header

    // Tabs

    // Button

    crate::widgets::bind_dropdown(style);

    // Slider

    // Switch
}
