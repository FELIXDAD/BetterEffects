//! Colors and sizes taken from the Blender 5.1 Default theme export and a
//! factory-startup screenshot at the same window size. Only applied while the
//! Blender workspace is showing.

use egui::{Color32, Context, CornerRadius, FontId, Id, Stroke, TextStyle, vec2};

pub const TOP_H: f32 = 32.0;

/// Title bar plus the thin strip under it, one Blender top bar.
pub fn top_bar_height() -> f32 {
    if bae_ui::titlebar::height() > 0.0 {
        TOP_H
    } else {
        32.0
    }
}

pub fn backdrop(painter: &egui::Painter, rect: egui::Rect) {
    // Factory viewport is one flat mid-gray. A vertical gradient reads as a
    // dark, slightly green centre once the axes are drawn on it.
    painter.rect_filled(rect, 0.0, VIEW);
}
pub const HEADER: f32 = 24.0;
/// Outliner row. Same 22 px the rows already used.
pub const ROW: f32 = 22.0;
pub const FONT: f32 = 12.0;
pub const STATUS: f32 = 20.0;
pub const PLAYHEAD: Color32 = Color32::from_rgb(56, 146, 255);
pub const TOOL_W: f32 = 42.0;
pub const PROPS_TAB: f32 = 33.0;
pub const NUM_H: f32 = 20.0;
pub const RADIUS: u8 = 4;

pub const TOP: Color32 = Color32::from_rgb(24, 24, 24);
pub const HEADER_BG: Color32 = Color32::from_rgb(40, 40, 40);
pub const PROPS: Color32 = Color32::from_rgb(61, 61, 61);
pub const OUTLINER: Color32 = Color32::from_rgb(36, 36, 36);
pub const NUM: Color32 = Color32::from_rgb(84, 84, 84);
pub const NUM_EDGE: Color32 = Color32::from_rgb(61, 61, 61);
pub const TAB_ON: Color32 = Color32::from_rgb(58, 58, 58);
pub const TEXT: Color32 = Color32::from_rgb(230, 230, 230);
pub const TEXT_DIM: Color32 = Color32::from_rgb(152, 152, 152);
/// Active object. Measured off the factory outline, lighter than pure red.
pub const ORANGE: Color32 = Color32::from_rgb(232, 146, 68);
/// Active tool, overlay and solid-shading buttons.
pub const BLUE: Color32 = Color32::from_rgb(66, 120, 196);
pub const OUTLINER_SEL: Color32 = Color32::from_rgb(51, 77, 128);
pub const AXIS_X: Color32 = Color32::from_rgb(255, 51, 82);
pub const AXIS_Y: Color32 = Color32::from_rgb(139, 220, 0);
pub const AXIS_Z: Color32 = Color32::from_rgb(40, 144, 255);
pub const VIEW: Color32 = Color32::from_rgb(63, 63, 63);
/// Floor lines as they read on the flat gray, before distance fade.
pub const GRID: Color32 = Color32::from_rgb(148, 148, 148);
pub const GRID_SOFT: Color32 = Color32::from_rgb(118, 118, 118);

const THEMED: &str = "blend.themed";

/// Patch egui widgets to the Blender grays, or put the AE theme back.
/// Fonts are installed only on the way out (`theme::apply`).
pub fn sync(ctx: &Context, blender: bool) {
    let was = ctx.data(|d| d.get_temp::<bool>(Id::new(THEMED)).unwrap_or(false));
    if blender {
        apply(ctx);
        if !was {
            ctx.data_mut(|d| d.insert_temp(Id::new(THEMED), true));
        }
    } else if was {
        bae_ui::theme::apply(ctx);
        ctx.data_mut(|d| d.insert_temp(Id::new(THEMED), false));
    }
}

fn apply(ctx: &Context) {
    ctx.all_styles_mut(|style| {
        style
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(FONT));
        style
            .text_styles
            .insert(TextStyle::Button, FontId::proportional(FONT));
        style
            .text_styles
            .insert(TextStyle::Small, FontId::proportional(11.0));
        style.spacing.item_spacing = vec2(4.0, 2.0);
        style.spacing.button_padding = vec2(6.0, 2.0);
        style.spacing.interact_size.y = NUM_H;
        let v = &mut style.visuals;
        v.panel_fill = PROPS;
        v.window_fill = OUTLINER;
        v.extreme_bg_color = NUM;
        v.faint_bg_color = HEADER_BG;
        v.override_text_color = Some(TEXT);
        v.selection.bg_fill = OUTLINER_SEL;
        v.selection.stroke.color = TEXT;
        v.popup_shadow = egui::epaint::Shadow::NONE;
        v.window_shadow = egui::epaint::Shadow::NONE;
        v.window_corner_radius = CornerRadius::same(6);
        v.menu_corner_radius = CornerRadius::same(6);
        v.window_stroke = Stroke::new(1.0, TOP);
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = PROPS;
        w.noninteractive.fg_stroke.color = TEXT;
        w.inactive.bg_fill = NUM;
        w.inactive.weak_bg_fill = NUM;
        w.inactive.fg_stroke.color = TEXT;
        w.inactive.bg_stroke = Stroke::new(1.0, NUM_EDGE);
        w.hovered.bg_fill = Color32::from_rgb(96, 96, 96);
        w.hovered.weak_bg_fill = Color32::from_rgb(96, 96, 96);
        w.hovered.fg_stroke.color = TEXT;
        w.hovered.bg_stroke = Stroke::new(1.0, NUM_EDGE);
        w.active.bg_fill = TAB_ON;
        w.active.weak_bg_fill = TAB_ON;
        w.active.fg_stroke.color = TEXT;
        for s in [
            &mut w.noninteractive,
            &mut w.inactive,
            &mut w.hovered,
            &mut w.active,
            &mut w.open,
        ] {
            s.corner_radius = CornerRadius::same(RADIUS);
        }
    });
}
