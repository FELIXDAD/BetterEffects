//! Bind the panel and control painters only when the skin changes.
use super::SkinStyle;

pub(crate) fn apply(style: SkinStyle) {
    crate::titlebar::bind_header(style);

    // Tabs

    // Button

    // Dropdown

    // Slider

    // Switch
}
