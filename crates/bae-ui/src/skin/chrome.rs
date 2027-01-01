//! Bind the panel and control painters only when the skin changes.
use super::SkinStyle;

pub(crate) fn apply(style: SkinStyle) {
    crate::titlebar::bind_header(style);

    crate::dock::bind_tabs(style);

    // Button

    // Dropdown

    // Slider

    // Switch
}
