//! Bind the panel and control painters only when the skin changes.
use super::SkinStyle;

pub(crate) fn apply(style: SkinStyle) {
    crate::titlebar::bind_header(style);

    crate::dock::bind_tabs(style);

    crate::dialog::bind_buttons(style);

    crate::widgets::bind_dropdown(style);

    crate::widgets::bind_slider(style);

    crate::widgets::bind_switch(style);
}
