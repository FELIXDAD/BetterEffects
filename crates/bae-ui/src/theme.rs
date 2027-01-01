//! Theme tokens for the AE-style dark UI.
//!
//! Colors were measured from After Effects 2026 (default brightness) on macOS and are
//! stored as the raw display values, so the shell looks the same when shown side by side.
//! Metrics are in egui points (1 pt = 2 px on a Retina display).
//!
//! The UI always paints with these tokens. Preferences ▸ Appearance ▸ Skin and
//! Color Theme recolor the tessellated frame ([`apply_appearance`]): a skin
//! ([`crate::skin`]) maps every token to its own color for the same role.

use crate::skin::SkinStyle;
pub use crate::skin::background::{paint_backdrop, paint_panel};
pub use crate::skin::metrics::finish_skin;
use egui::{Color32, Context, FontData, FontDefinitions, FontFamily, FontId, Galley, TextStyle};

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub mod color {
    use super::rgb;
    use egui::Color32;

    /// Gaps between panels and the window background.
    pub const APP_BG: Color32 = rgb(0x00, 0x00, 0x00);
    pub const TITLE_BAR: Color32 = rgb(0x22, 0x28, 0x2b);
    /// The line under AE's title bar.
    pub const TITLE_LINE: Color32 = rgb(0x23, 0x23, 0x23);
    /// A floating panel window's title bar (AE 26.2.1 on macOS).
    pub const FLOATING_BAR: Color32 = rgb(0x2c, 0x2a, 0x2b);
    /// The line around a floating panel window drawn inside the app window, and
    /// its shadow: what the system draws around a window of its own (the shadow
    /// is blue enough to stay dark in the light theme).
    pub const FLOATING_EDGE: Color32 = rgb(0x6a, 0x6a, 0x6b);
    pub const FLOATING_SHADOW: Color32 = Color32::from_rgba_premultiplied(0, 0, 7, 0xa0);
    pub const TITLE_TEXT: Color32 = rgb(0x9e, 0xa4, 0xa7);
    /// 1px highlight along the top edge of the title bar.
    pub const TITLE_HIGHLIGHT: Color32 = rgb(0x4d, 0x54, 0x57);
    pub const TRAFFIC_CLOSE: Color32 = rgb(0xff, 0x5c, 0x5f);
    pub const TRAFFIC_MIN: Color32 = rgb(0xfa, 0xc8, 0x00);
    pub const TRAFFIC_ZOOM: Color32 = rgb(0x34, 0xc7, 0x59);
    pub const TRAFFIC_IDLE: Color32 = rgb(0x5a, 0x5d, 0x5e);
    pub const PANEL: Color32 = rgb(0x1d, 0x1d, 0x1d);
    /// Darker wells: search fields, dropdowns, list separators.
    pub const FIELD: Color32 = rgb(0x0e, 0x0e, 0x0e);
    pub const FIELD_BORDER: Color32 = rgb(0x30, 0x30, 0x30);
    /// Lines between rows: AE's #0e0e0e, one level bluer so skins can tell
    /// them from wells (invisible).
    pub const SEPARATOR: Color32 = rgb(0x0e, 0x0e, 0x0f);
    pub const DIVIDER: Color32 = rgb(0x3a, 0x3a, 0x3a);
    pub const TEXT: Color32 = rgb(0xb1, 0xb1, 0xb1);
    pub const TEXT_STRONG: Color32 = rgb(0xd1, 0xd1, 0xd1);
    pub const TEXT_DIM: Color32 = rgb(0x80, 0x80, 0x80);
    pub const TEXT_DISABLED: Color32 = rgb(0x5a, 0x5a, 0x5a);
    pub const ICON: Color32 = rgb(0xb1, 0xb1, 0xb1);
    pub const ICON_DIM: Color32 = rgb(0x7a, 0x7a, 0x7a);
    /// Focus border, hot text, current-time indicator, links.
    pub const ACCENT: Color32 = rgb(0x40, 0x96, 0xf3);
    pub const ACCENT_DIM: Color32 = rgb(0x28, 0x59, 0xa8);
    pub const ACCENT_HOVER: Color32 = rgb(0x6c, 0xae, 0xf6);
    /// 1pt border of the focused panel frame.
    pub const FOCUS: Color32 = rgb(0x40, 0x96, 0xf3);
    /// The current-time indicator: AE's accent, one level bluer so skins can
    /// give it its own color (invisible).
    pub const PLAYHEAD: Color32 = rgb(0x40, 0x96, 0xf4);
    /// Text and icons on [`TOOL_SELECTED`] and default buttons: white with a
    /// trace of blue, far enough from white for skins to tell them apart
    /// even while a dialog fades in (invisible on the blue).
    pub const ON_ACCENT: Color32 = rgb(0xfa, 0xfa, 0xff);
    /// AE's frame count under the Timeline's current time.
    pub const ACCENT_DARK: Color32 = rgb(0x1a, 0x66, 0xc0);
    /// Gray rule under hot text fields in the Properties panel.
    pub const UNDERLINE: Color32 = rgb(0x6a, 0x6a, 0x6a);
    /// Keyframe navigator diamond when the playhead is not on a key.
    pub const KEY_OFF: Color32 = rgb(0x8c, 0x8c, 0x8c);
    pub const FIELD_HOVER: Color32 = rgb(0x16, 0x16, 0x16);
    /// Empty switch cells in the timeline.
    pub const SWITCH_BG: Color32 = rgb(0x0e, 0x0e, 0x0e);
    /// Underline of the active tab and active tab text.
    pub const TAB_ACTIVE: Color32 = rgb(0xd0, 0xd0, 0xd0);
    /// Reserved source tokens, painted only when the skin supplies an override.
    pub const SKIN_HEADER_FILL: Color32 = rgb(0x01, 0x37, 0xfd);
    pub const SKIN_TAB_INK: Color32 = rgb(0xfd, 0x37, 0x01);
    pub const TAB_INACTIVE: Color32 = rgb(0xb0, 0xb0, 0xb0);
    pub const TAB_CLOSE: Color32 = rgb(0x96, 0x96, 0x96);
    /// Separator before the tab overflow chevron.
    pub const TAB_SEPARATOR: Color32 = rgb(0x4b, 0x4b, 0x4b);
    /// The drop zone under the pointer while a panel is dragged, over
    /// [`DROP_ZONE_IDLE`] (AE 26.2.1: the blue-violet center, #35354c over
    /// a #262626 panel).
    pub const DROP_ZONE: Color32 = Color32::from_rgba_premultiplied(0x05, 0x05, 0x1e, 0x40);
    /// The wash over the panel group under a dragged panel (AE 26.2.1:
    /// #262626 shows as #3f3f3f).
    pub const DROP_ZONE_IDLE: Color32 = Color32::from_rgba_premultiplied(0x1c, 0x1c, 0x1c, 0x1c);
    /// The diagonals and the center outline of the drop zones.
    pub const DROP_ZONE_LINE: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 0x40);
    /// A window's docking zone along an edge (AE 26.2.1: a green strip,
    /// #355048 over a #1d1d1d panel).
    pub const DROP_ZONE_EDGE: Color32 = Color32::from_rgba_premultiplied(0x26, 0x41, 0x39, 0x80);
    /// Background of the selected tool in the toolbar.
    pub const TOOL_SELECTED: Color32 = rgb(0x2f, 0x6a, 0xdf);
    pub const BUTTON_ON: Color32 = rgb(0x3d, 0x3d, 0x3d);
    pub const HOVER: Color32 = rgb(0x2a, 0x2a, 0x2a);
    pub const TIMELINE_BG: Color32 = rgb(0x26, 0x26, 0x26);
    pub const ROW: Color32 = rgb(0x30, 0x30, 0x30);
    /// Selected rows and on toggles: AE's #4b4b4b, one level bluer so skins
    /// can tell selection from the borders AE draws in the same gray
    /// (invisible).
    pub const ROW_SELECTED: Color32 = rgb(0x4b, 0x4b, 0x4c);
    /// Dark text on light colors (labels, collaborators' colors).
    pub const PANEL_DARK_TEXT: Color32 = rgb(0x1e, 0x1e, 0x1e);
    /// AE 26's light field behind a selected item's name: body text gray,
    /// one level redder so skins can give it its own color (invisible).
    pub const NAME_FIELD: Color32 = rgb(0xb2, 0xb1, 0xb1);
    /// A selected item's name on [`NAME_FIELD`]: [`PANEL_DARK_TEXT`], one
    /// level bluer (invisible).
    pub const NAME_TEXT: Color32 = rgb(0x1e, 0x1e, 0x1f);
    /// A guide layer's mark in the timeline: the turquoise of guides.
    pub const GUIDE_LAYER: Color32 = rgb(0x45, 0xcb, 0xc3);
    pub const NAVIGATOR: Color32 = rgb(0x65, 0x66, 0x66);
    pub const WORK_AREA: Color32 = rgb(0x5e, 0x5f, 0x5f);
    pub const CACHE_GREEN: Color32 = rgb(0x10, 0xbf, 0x20);
    /// Keyframes that are not selected: AE's #b1b1b1 (body text), one level
    /// bluer so skins can color them apart (invisible).
    pub const KEYFRAME: Color32 = rgb(0xb1, 0xb1, 0xb2);
}

/// AE's default label colors (Edit > Preferences > Labels), as shown on screen.
pub const LABELS: [(&str, Color32); 17] = [
    ("None", rgb(0x3a, 0x3a, 0x3a)),
    ("Red", rgb(0xa7, 0x41, 0x3d)),
    ("Yellow", rgb(0xd6, 0xcd, 0x5a)),
    ("Aqua", rgb(0xa5, 0xc6, 0xc2)),
    ("Pink", rgb(0xdc, 0xb9, 0xc5)),
    ("Lavender", rgb(0xa5, 0xa6, 0xc7)),
    ("Peach", rgb(0xde, 0xbf, 0x9f)),
    ("Sea Foam", rgb(0xb0, 0xc3, 0xb0)),
    ("Blue", rgb(0x6b, 0x7c, 0xd9)),
    ("Green", rgb(0x52, 0x9c, 0x4e)),
    ("Purple", rgb(0x86, 0x37, 0x93)),
    ("Orange", rgb(0xde, 0x8f, 0x2b)),
    ("Brown", rgb(0x77, 0x47, 0x30)),
    ("Fuchsia", rgb(0xe5, 0x71, 0xcf)),
    ("Cyan", rgb(0x45, 0x9d, 0xa0)),
    ("Sandstone", rgb(0xa1, 0x92, 0x76)),
    ("Dark Green", rgb(0x2c, 0x43, 0x2c)),
];

const fn default_label_colors() -> [Color32; 17] {
    let mut out = [Color32::BLACK; 17];
    let mut i = 0;
    while i < 17 {
        out[i] = LABELS[i].1;
        i += 1;
    }
    out
}

/// AE's default colors of labels 1–16 (index 0, None, is not a color).
pub fn default_labels() -> [Color32; 16] {
    std::array::from_fn(|i| LABELS[i + 1].1)
}

/// Label `index`'s color before the user changes it: the skin's own, or AE's.
pub fn default_label_color(index: usize) -> Color32 {
    match (index, active_skin()) {
        (1..=16, Some(skin)) => skin.skin.labels[index - 1],
        _ => LABELS.get(index).unwrap_or(&LABELS[0]).1,
    }
}

/// Label colors in use (Preferences > Labels; [`set_label_colors`]).
static LABEL_COLORS: std::sync::RwLock<[Color32; 17]> =
    std::sync::RwLock::new(default_label_colors());
/// Label names the user changed (Preferences > Labels); `None`: the default.
static LABEL_NAMES: std::sync::RwLock<[Option<String>; 17]> =
    std::sync::RwLock::new([const { None }; 17]);

/// Uses `colors` for labels 0..=16 from now on (index 0, None, stays fixed).
pub fn set_label_colors(colors: [Color32; 17]) {
    let mut table = LABEL_COLORS.write().unwrap();
    *table = colors;
    table[0] = LABELS[0].1;
}

/// Uses `names` for labels (`None` or the English default: the translated default).
pub fn set_label_names(names: [Option<String>; 17]) {
    *LABEL_NAMES.write().unwrap() = names;
}

/// Color of label `index` (Preferences > Labels).
pub fn label_color(index: usize) -> Color32 {
    let table = LABEL_COLORS.read().unwrap();
    table.get(index).copied().unwrap_or(table[0])
}

/// Name of label `index` as shown (the user's name or the translated default).
pub fn label_name(index: usize) -> String {
    let names = LABEL_NAMES.read().unwrap();
    match names.get(index).and_then(Option::as_ref) {
        Some(name) => name.clone(),
        None => crate::i18n::tr(LABELS.get(index).map_or(LABELS[0].0, |l| l.0)).to_owned(),
    }
}

/// Layer bar color in the timeline (AE 26): the label color pulled toward the
/// timeline background, the label color itself when the layer is selected
/// (Red: #753737, selected #a94747).
pub fn layer_bar_color(label: usize, selected: bool) -> Color32 {
    let c = label_color(label);
    if selected {
        return brighten(c, 2);
    }
    // With a skin, mixed into the skin's time graph; a mix that comes out
    // gray is left to the skin's mapping (it would map it again).
    let mix = skin_style().timeline.bar_mix;
    if let Some(skin) = active_skin() {
        let mixed = lerp(skin.skin.colors.surface, c, mix);
        let (max, min) = (
            mixed.r().max(mixed.g()).max(mixed.b()),
            mixed.r().min(mixed.g()).min(mixed.b()),
        );
        if max - min > 6 {
            return mixed;
        }
    }
    lerp(color::TIMELINE_BG, c, mix)
}

pub fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// Brightness offset like AE's "User Interface Colors > Brightness" slider.
pub fn brighten(c: Color32, amount: i16) -> Color32 {
    let f = |x: u8| (x as i16 + amount).clamp(0, 255) as u8;
    Color32::from_rgba_unmultiplied(f(c.r()), f(c.g()), f(c.b()), c.a())
}

/// Preferences > Appearance > Color Theme (AE 26: Darkest, Dark, Light). The
/// theme tokens are measured from Darkest; every color the UI draws goes
/// through [`adjust`] (the shell applies it to the tessellated frame,
/// [`apply_appearance`]), so the tokens stay constants.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Appearance {
    /// AE 26's default; the measured tokens as they are.
    #[default]
    Darkest,
    /// Grays lifted (panels about #323232).
    Dark,
    /// Grays inverted to a light UI with dark text.
    Light,
}

impl Appearance {
    /// From the stored option value (`darkest`, `dark`, `light`).
    pub fn from_id(id: &str) -> Self {
        match id {
            "dark" => Appearance::Dark,
            "light" => Appearance::Light,
            _ => Appearance::Darkest,
        }
    }
}

static GRADIENTS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

pub(crate) fn set_gradients(enabled: bool) {
    GRADIENTS.store(enabled, std::sync::atomic::Ordering::Relaxed);
}

/// Surface of a panel header or title bar. AE 26 draws them flat even with
/// Use Gradients on (measured: tab rows #1d1d1d top to bottom), so the
/// preference only reaches buttons.
pub(crate) fn bar_fill(painter: &egui::Painter, rect: egui::Rect, base: Color32) {
    painter.rect_filled(rect, 0.0, title_gray(base, appearance()));
}

/// `c` as drawn in appearance `a` on a title bar: AE's macOS title bar
/// grays are tinted, and Light remaps only plain grays, so there they
/// become the gray of the same luma and turn light with the rest of the
/// chrome (they stayed dark over the light workbench).
pub(crate) fn title_gray(c: Color32, a: Appearance) -> Color32 {
    if a != Appearance::Light {
        return c;
    }
    let luma = 0.2126 * f32::from(c.r()) + 0.7152 * f32::from(c.g()) + 0.0722 * f32::from(c.b());
    let v = luma.round() as u8;
    Color32::from_rgba_premultiplied(v, v, v, c.a())
}

static APPEARANCE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Preferences > Appearance > Accessibility Color Contrast (AE 26: off by default).
static ACCESSIBLE_CONTRAST: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Turns Accessibility Color Contrast on or off from the next frame on.
pub fn set_accessible_contrast(enabled: bool) {
    ACCESSIBLE_CONTRAST.store(enabled, std::sync::atomic::Ordering::Relaxed);
}

/// Whether Accessibility Color Contrast is on.
pub fn accessible_contrast() -> bool {
    ACCESSIBLE_CONTRAST.load(std::sync::atomic::Ordering::Relaxed)
}

/// Border of fields, dropdowns and buttons: AE's dim #303030, or #8d8d8d with
/// Accessibility Color Contrast on (measured in AE 26.2).
pub fn field_border() -> Color32 {
    if accessible_contrast() {
        rgb(0x8d, 0x8d, 0x8d)
    } else {
        color::FIELD_BORDER
    }
}

/// Keeps egui's own widgets (buttons, text fields, combo boxes) on
/// [`field_border`]. Call once per frame before drawing.
pub fn sync_contrast(ui: &mut egui::Ui) {
    let border = field_border();
    if ui.visuals().widgets.inactive.bg_stroke.color == border {
        return;
    }
    ui.ctx()
        .all_styles_mut(|style| style.visuals.widgets.inactive.bg_stroke.color = border);
    ui.visuals_mut().widgets.inactive.bg_stroke.color = border;
}

/// The skin in use and its mapping ([`set_skin`]).
#[derive(Debug)]
pub struct ActiveSkin {
    pub skin: crate::skin::Skin,
    pub look: crate::skin::Look,
}

static SKIN: std::sync::RwLock<Option<std::sync::Arc<ActiveSkin>>> = std::sync::RwLock::new(None);
static SKIN_GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

type BindStyle = fn(SkinStyle);

thread_local! {
    // The workbench and its floating windows draw on the UI thread. A Copy
    // snapshot lets a widget read one field without locking the palette.
    pub(crate) static LOW_END: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static STYLE: std::cell::Cell<SkinStyle> = const { std::cell::Cell::new(SkinStyle::CLASSIC) };
    static BINDINGS: std::cell::RefCell<Vec<BindStyle>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Resolved drawing values on this UI thread.
#[inline]
pub fn skin_style() -> SkinStyle {
    STYLE.get()
}

/// Register a workspace's built-in painters. A skin can select a drawing
/// style but cannot register code.
pub fn on_skin_style_change(bind: BindStyle) {
    BINDINGS.with_borrow_mut(|bindings| {
        if !bindings.iter().any(|b| std::ptr::fn_addr_eq(*b, bind)) {
            bindings.push(bind);
        }
    });
    bind(skin_style());
}

fn bind_style(style: SkinStyle) {
    STYLE.set(style);
    crate::skin::chrome::apply(style);
    let image = active_skin().and_then(|s| s.skin.resources.background.clone());
    crate::skin::background::apply(style, image, LOW_END.get());
    BINDINGS.with_borrow(|bindings| {
        for bind in bindings {
            bind(style);
        }
    });
}

/// Temporarily override widget metrics without touching global preferences.
/// Useful for isolated previews and tests.
pub fn with_skin_style<T>(style: SkinStyle, draw: impl FnOnce() -> T) -> T {
    struct Restore(SkinStyle);
    impl Drop for Restore {
        fn drop(&mut self) {
            bind_style(self.0);
        }
    }
    let _restore = Restore(skin_style());
    bind_style(style);
    draw()
}

/// Use opaque panels without a texture on the low performance tier.
/// Called at device creation and on preference changes, never during paint.
pub fn set_skin_low_end(low: bool) {
    if LOW_END.replace(low) != low {
        bind_style(skin_style());
    }
}

/// Draws the UI in `skin` from the next frame on; `None` (or the Classic
/// skin): AE's colors, with Color Theme.
pub fn set_skin(skin: Option<crate::skin::Skin>) {
    let skin = skin.filter(|s| s.id != crate::skin::ADOBE);
    let style = skin
        .as_ref()
        .map_or(SkinStyle::CLASSIC, crate::skin::Skin::style);
    let mut current = SKIN
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if current.as_ref().map(|a| &a.skin) == skin.as_ref() {
        drop(current);
        if skin_style() != style {
            bind_style(style);
        }
        return;
    }
    let resources = skin.as_ref().map(|s| s.resources.clone());
    *current = skin.map(|skin| {
        std::sync::Arc::new(ActiveSkin {
            look: crate::skin::Look::new(&skin),
            skin,
        })
    });
    SKIN_GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    drop(current);
    crate::icons::bind(resources.as_deref());
    bind_style(style);
}

/// The skin in use; `None`: the Classic skin.
pub fn active_skin() -> Option<std::sync::Arc<ActiveSkin>> {
    SKIN.read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

/// Changes on every [`set_skin`] that changes the skin.
pub fn skin_generation() -> u64 {
    SKIN_GENERATION.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether the UI is light (dark text on light panels): a light skin, or
/// the Classic skin's Light theme. The native title bar and menus follow.
pub fn is_light() -> bool {
    match active_skin() {
        Some(skin) => skin.skin.light,
        None => appearance() == Appearance::Light,
    }
}

/// `c` (premultiplied) as the UI draws it now: the skin's color for it, or
/// AE's with Color Theme. For colors drawn outside egui's own meshes (icons,
/// native menus, the window background).
pub fn shade(c: Color32) -> Color32 {
    match active_skin() {
        Some(skin) => skin.look.map(c),
        None => adjust(c, appearance()),
    }
}

/// A text token as drawn now, including Accessibility Color Contrast.
pub fn shade_text(c: Color32) -> Color32 {
    let accessible = accessible_contrast();
    match active_skin() {
        Some(skin) if accessible => skin.look.map_with(c, contrast_text_gray),
        Some(skin) => skin.look.map(c),
        None => adjust_text(c, appearance(), accessible),
    }
}

/// Keep the measured blue selection background, with ink that survives
/// the color transformation applied to both list and text selections.
pub(crate) fn selection_colors(a: Appearance, custom: bool) -> (Color32, Color32) {
    if custom {
        (color::ACCENT_DIM, color::TEXT_STRONG)
    } else {
        (
            color::ACCENT,
            match a {
                Appearance::Darkest => color::TEXT_STRONG,
                Appearance::Dark => color::FIELD,
                Appearance::Light => Color32::WHITE,
            },
        )
    }
}

pub fn sync_skin(ui: &mut egui::Ui) {
    let (fill, ink) = match active_skin() {
        Some(active) => {
            crate::skin::metrics::sync(ui, Some(&active.skin));
            selection_colors(appearance(), true)
        }
        None => selection_colors(appearance(), false),
    };
    let selection = ui.visuals().selection;
    if selection.bg_fill == fill && selection.stroke.color == ink {
        return;
    }
    if fill == color::ACCENT {
        crate::skin::metrics::sync(ui, None);
    }
    let apply = |v: &mut egui::Visuals| {
        v.selection.bg_fill = fill;
        v.selection.stroke.color = ink;
    };
    ui.ctx().all_styles_mut(|style| apply(&mut style.visuals));
    apply(ui.visuals_mut());
}

/// The default appearance skips recoloring entirely. Custom skins and
/// other appearances must see the distinct token before mapping to ink.
pub fn on_accent() -> Color32 {
    if appearance() == Appearance::Darkest && active_skin().is_none() {
        Color32::WHITE
    } else {
        color::ON_ACCENT
    }
}

/// A 1×1 white texture: meshes drawn with it keep their colors whatever the
/// skin or Color Theme (only egui's own texture is recolored). For content
/// colors: a solid's swatch, the Color Picker's field, a skin's preview.
pub fn true_color_texture(ctx: &Context) -> egui::TextureId {
    let id = egui::Id::new("bae.true-color");
    if let Some(texture) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return texture.id();
    }
    let texture = ctx.load_texture(
        "bae.true-color",
        egui::ColorImage::filled([1, 1], Color32::WHITE),
        egui::TextureOptions::NEAREST,
    );
    let tid = texture.id();
    ctx.data_mut(|d| d.insert_temp(id, texture));
    tid
}

/// An empty mesh for content colors ([`true_color_texture`]); its vertices are
/// [`true_color_vertex`]s (`Mesh::colored_vertex` is for egui's own texture).
pub fn true_color_mesh(ctx: &Context) -> egui::Mesh {
    egui::Mesh::with_texture(true_color_texture(ctx))
}

/// A vertex of a [`true_color_mesh`].
pub fn true_color_vertex(pos: egui::Pos2, color: Color32) -> egui::epaint::Vertex {
    egui::epaint::Vertex {
        pos,
        uv: egui::pos2(0.5, 0.5),
        color,
    }
}

/// Fills `rect` with `color` as it is, unchanged by the skin
/// ([`true_color_texture`]).
pub fn paint_true_color(painter: &egui::Painter, rect: egui::Rect, color: Color32) {
    let texture = true_color_texture(painter.ctx());
    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    painter.image(texture, rect, uv, color);
}

/// Uses `a` from the next frame on.
pub fn set_appearance(a: Appearance) {
    APPEARANCE.store(a as u8, std::sync::atomic::Ordering::Relaxed);
}

/// The Color Theme in use: the Classic skin's; with another skin the UI is
/// painted in Darkest's tokens and the skin recolors them, so Darkest.
pub fn appearance() -> Appearance {
    if SKIN
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_some()
    {
        return Appearance::Darkest;
    }
    match APPEARANCE.load(std::sync::atomic::Ordering::Relaxed) {
        1 => Appearance::Dark,
        2 => Appearance::Light,
        _ => Appearance::Darkest,
    }
}

/// `c` (premultiplied) as drawn with appearance `a`: only grays change; accent,
/// label and image colors keep their values.
pub fn adjust(c: Color32, a: Appearance) -> Color32 {
    adjust_text(c, a, false)
}

/// A text token as displayed in the workbench, including accessible contrast.
pub fn adjust_text(c: Color32, a: Appearance, accessible: bool) -> Color32 {
    // Tinted icons go through this path even when apply_appearance skips
    // the frame. Leave their measured off-white unchanged in that case.
    if a == Appearance::Darkest && !accessible {
        return c;
    }
    // These role colors are deliberately close to gray. The built-in
    // appearances must keep their meaning just as a custom skin does.
    if c == color::ON_ACCENT
        || (c.a() < 255 && c.b() == c.a() && c.r() == c.g() && c.r() < c.b() && c.b() - c.r() <= 5)
    {
        return Color32::from_white_alpha(c.a());
    }
    if a == Appearance::Light {
        if c == color::ROW_SELECTED {
            return Color32::from_gray(240);
        }
        if c == crate::dialog::OK_HOVER {
            return Color32::from_rgb(0x0e, 0x61, 0xcb);
        }
    }
    map_gray(c, |g| {
        theme_gray(if accessible { contrast_text_gray(g) } else { g }, a)
    })
}

/// A Darkest gray as drawn with appearance `a`.
fn theme_gray(v: f32, a: Appearance) -> f32 {
    match a {
        Appearance::Darkest => v,
        Appearance::Dark => v + (255.0 - v) * 0.09,
        Appearance::Light => 240.0 - v * 0.8,
    }
}

/// Text gray with Accessibility Color Contrast on, as AE 26 draws it: body
/// text #b0 becomes #eb, strong text #d0 white; dim and disabled text (#6a
/// and below) stay.
fn contrast_text_gray(v: f32) -> f32 {
    const DIM: f32 = 106.0;
    const BODY: (f32, f32) = (176.0, 235.0);
    const STRONG: f32 = 208.0;
    if v <= DIM {
        v
    } else if v <= BODY.0 {
        DIM + (v - DIM) * (BODY.1 - DIM) / (BODY.0 - DIM)
    } else {
        (BODY.1 + (v - BODY.0) * (255.0 - BODY.1) / (STRONG - BODY.0)).min(255.0)
    }
}

/// Applies `f` to `c` (premultiplied) when it is a gray; other colors stay.
fn map_gray(c: Color32, f: impl Fn(f32) -> f32) -> Color32 {
    let alpha = c.a();
    if alpha == 0 {
        return c;
    }
    let un = |v: u8| (f32::from(v) * 255.0 / f32::from(alpha)).min(255.0);
    let (r, g, b) = (un(c.r()), un(c.g()), un(c.b()));
    if r.max(g).max(b) - r.min(g).min(b) > 6.0 {
        return c;
    }
    let q = |v: f32| (f(v) * f32::from(alpha) / 255.0).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_premultiplied(q(r), q(g), q(b), alpha)
}

/// Applies the skin, or the current [`Appearance`], and Accessibility Color
/// Contrast to a tessellated frame. Only meshes drawn with egui's own texture
/// (shapes and text) change; images, icons (tinted when drawn, `icons`) and
/// the viewer are left alone. The Classic skin's Darkest without accessible
/// contrast (AE's default) is drawn as measured.
pub fn apply_appearance(prims: &mut [egui::ClippedPrimitive]) {
    let skin = active_skin();
    let a = appearance();
    let accessible = accessible_contrast();
    if skin.is_none() && a == Appearance::Darkest && !accessible {
        return;
    }
    recolor(prims, skin.as_ref().map(|s| &s.look), a, accessible);
}

fn recolor(
    prims: &mut [egui::ClippedPrimitive],
    look: Option<&crate::skin::Look>,
    a: Appearance,
    accessible: bool,
) {
    // Adjacent antialiased vertices alternate between the same solid and
    // transparent colors. Keep both, and reuse them across glyphs and rows.
    // The full RGBA key guards collisions. Transparent maps to itself.
    let mut cache = [[(Color32::TRANSPARENT, Color32::TRANSPARENT); 256]; 2];
    for prim in prims {
        if let egui::epaint::Primitive::Mesh(mesh) = &mut prim.primitive
            && mesh.texture_id == egui::TextureId::default()
        {
            for v in &mut mesh.vertices {
                // Glyphs sample the font atlas; shapes use its white texel.
                let text = accessible && v.uv != egui::epaint::WHITE_UV;
                let rgba = u32::from_le_bytes(v.color.to_array());
                let index = (rgba.wrapping_mul(0x9e37_79b9) >> 24) as usize;
                let entry = &mut cache[usize::from(text)][index];
                if entry.0 != v.color {
                    let to = match look {
                        Some(look) if text => look.map_with(v.color, contrast_text_gray),
                        Some(look) => look.map(v.color),
                        None => adjust_text(v.color, a, text),
                    };
                    *entry = (v.color, to);
                }
                v.color = entry.1;
            }
        }
    }
}

#[cfg(test)]
#[test]
fn skin_color_cache_keeps_text_alpha_and_collisions_distinct() {
    let look = crate::skin::Look::new(crate::skin::preset("nord").unwrap());
    for skin in [None, Some(&look)] {
        let mut mesh = egui::epaint::Mesh::default();
        let mut expected = Vec::new();
        for gray in 0..=255 {
            for alpha in [0, 112, 255] {
                let c = Color32::from_rgba_unmultiplied(gray, gray, gray, alpha);
                for text in [false, true, false] {
                    mesh.vertices.push(egui::epaint::Vertex {
                        pos: egui::Pos2::ZERO,
                        uv: if text {
                            egui::pos2(0.5, 0.5)
                        } else {
                            egui::epaint::WHITE_UV
                        },
                        color: c,
                    });
                    expected.push(match skin {
                        Some(look) if text => look.map_with(c, contrast_text_gray),
                        Some(look) => look.map(c),
                        None => adjust_text(c, Appearance::Light, text),
                    });
                }
            }
        }
        let mut frame = [egui::ClippedPrimitive {
            clip_rect: egui::Rect::EVERYTHING,
            primitive: egui::epaint::Primitive::Mesh(mesh),
        }];
        recolor(&mut frame, skin, Appearance::Light, true);
        let egui::epaint::Primitive::Mesh(actual) = &frame[0].primitive else {
            unreachable!()
        };
        assert!(actual.vertices.iter().map(|v| v.color).eq(expected));
    }
}

pub mod metrics {
    pub const TITLE_BAR_H: f32 = 24.0;
    pub const TOOLBAR_H: f32 = 40.0;
    pub const PANEL_GAP: f32 = 4.0;
    pub const TOOLBAR_GAP: f32 = 2.0;
    /// Tab row of a panel frame; also the header of the expanded panel in a stack.
    pub const TAB_BAR_H: f32 = 28.0;
    /// Header of a collapsed panel in a stacked frame.
    pub const STACK_HEADER_H: f32 = 24.0;
    /// Title bar of a floating panel window drawn inside the app window
    /// (AE 26.2.1 on macOS: 25 pt).
    pub const FLOATING_TITLE_H: f32 = 25.0;
    /// How far the shadow of such a window reaches.
    pub const FLOATING_SHADOW: u8 = 24;
    /// Width of the drop zones' lines.
    pub const DROP_ZONE_LINE: f32 = 1.0;
    /// Width of the marker showing where a dropped tab goes.
    pub const DROP_MARKER: f32 = 2.0;
    /// Inner margin of panels laid out as forms (Render Queue, …), the
    /// inset of the Preview and Timeline controls.
    pub const PANEL_PADDING: f32 = 8.0;
    /// AE uses Adobe Clean; SF at 11.5pt matches its text widths within ~1%.
    pub const FONT_SIZE: f32 = 11.5;
    pub const CONTROL_RADIUS: u8 = 3;
    pub const SMALL_FONT_SIZE: f32 = 10.5;
}

pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

/// Distance from the top of a single-line galley to its text baseline,
/// so text can be placed on baselines measured from AE.
pub fn baseline_offset(galley: &Galley) -> f32 {
    galley
        .rows
        .first()
        .and_then(|r| r.row.glyphs.first().map(|g| r.pos.y + g.pos.y))
        .unwrap_or(galley.size().y * 0.8)
}

/// Top of a single-line label whose visible glyphs share the control strip's
/// center. Keep the fractional origin until epaint snaps it to device pixels.
pub fn strip_top(galley: &Galley, center: f32) -> f32 {
    let ink = galley.mesh_bounds;
    center
        - if ink.is_positive() {
            ink.center().y
        } else {
            galley.size().y * 0.5
        }
}

/// A non-interactive control-strip label with the same accessibility as `Ui::label`.
pub fn strip_label(ui: &mut egui::Ui, text: egui::RichText) -> egui::Response {
    let (mut at, galley, response) = egui::Label::new(text).extend().layout_in_ui(ui);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Label, ui.is_enabled(), galley.text())
    });
    at.y = strip_top(&galley, ui.max_rect().center().y);
    ui.painter().galley(at, galley, ui.visuals().text_color());
    response
}

/// Paint a control-strip label. Preserve its layout width and horizontal anchor.
pub fn strip_text(
    p: &egui::Painter,
    pos: egui::Pos2,
    anchor: egui::Align2,
    text: &str,
    font: FontId,
    color: Color32,
) -> egui::Rect {
    let galley = p.layout_no_wrap(text.to_owned(), font, color);
    let mut at = anchor.anchor_size(pos, galley.size()).min;
    at.y = strip_top(&galley, pos.y);
    let rect = egui::Rect::from_min_size(at, galley.size());
    p.galley(at, galley, color);
    rect
}

pub fn body() -> FontId {
    font(skin_style().font.size)
}

pub fn small() -> FontId {
    font(skin_style().font.small)
}

/// One UI font found on the system: the egui font name, the file's bytes (memory
/// mapped, alive for the process) and the face index in the file.
#[derive(Clone, Copy, Debug)]
pub struct SystemFont {
    pub name: &'static str,
    pub family: &'static str,
    pub data: &'static [u8],
    pub index: u32,
    /// A variable font's `wght` for this face (`None`: the face as it is).
    pub weight: Option<f32>,
    y_offset_factor: f32,
}

/// The UI's fonts, in fallback order. Nothing is bundled (egui's own fonts are off):
///
/// 1. `ui-text`: the system UI font (SF on macOS, Segoe UI on Windows);
/// 2. `ui-cjk`: the Simplified Chinese UI font (PingFang SC, Microsoft YaHei);
/// 3. `ui-ja`: the Japanese font (Hiragino Sans, Yu Gothic / Meiryo) for kana and
///    punctuation the Chinese font lacks on some systems (`・`);
/// 4. `ui-ko`: the Korean font (Apple SD Gothic Neo, Malgun Gothic) for Hangul;
/// 5. `ui-symbols`: the platform symbol font (Apple Symbols, Segoe UI Symbol) for
///    arrows, marks and the missing-glyph box `◻`.
///
/// Found through fontique, the font database bae-text and parley use, once per process.
pub fn system_ui_fonts() -> &'static [SystemFont] {
    &found_fonts().ui
}

/// The fonts found on this system.
struct Found {
    /// [`system_ui_fonts`].
    ui: Vec<SystemFont>,
    /// Those of [`Face`].
    plain: Vec<SystemFont>,
}

fn found_fonts() -> &'static Found {
    static FONTS: std::sync::OnceLock<Found> = std::sync::OnceLock::new();
    FONTS.get_or_init(find_system_ui_fonts)
}

/// Starts [`system_ui_fonts`] on a background thread, so the font lookup (about 20 ms:
/// fontique scans the installed fonts) overlaps startup work such as creating the GPU
/// device instead of delaying the first frame.
pub fn prefetch_system_ui_fonts() {
    let _ = std::thread::Builder::new()
        .name("bae-ui-fonts".into())
        .spawn(|| {
            system_ui_fonts();
        });
}

fn find_system_ui_fonts() -> Found {
    let started = std::time::Instant::now();
    let fonts = find_system_ui_fonts_uncached();
    let families: Vec<&str> = fonts.ui.iter().map(|f| f.family).collect();
    tracing::info!(
        "UI fonts: {} ({:.1} ms)",
        families.join(", "),
        started.elapsed().as_secs_f64() * 1e3
    );
    fonts
}

#[cfg(target_os = "linux")]
fn desktop_font() -> Option<String> {
    // GTK uses a Pango description, KDE a comma-delimited QFont.
    fn family(text: &str) -> Option<String> {
        let name = text.trim().trim_matches(['\'', '"']);
        let name = name.split(',').next()?.trim();
        let name = match name.rsplit_once(' ') {
            Some((name, size)) if size.parse::<f32>().is_ok() => name.trim_end(),
            _ => name,
        };
        (!name.is_empty()).then(|| name.to_owned())
    }

    let desktop = std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .to_lowercase();
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::home_dir().map(|d| d.join(".config")));
    let setting = |file: &str, key: &str| {
        let contents = std::fs::read_to_string(config.as_ref()?.join(file)).ok()?;
        contents.lines().find_map(|line| {
            let (field, value) = line.split_once('=')?;
            (field.trim() == key).then(|| family(value)).flatten()
        })
    };
    if desktop.contains("kde")
        && let Some(name) = setting("kdeglobals", "font")
    {
        return Some(name);
    }
    if (desktop.contains("gnome") || desktop.contains("unity"))
        && let Ok(result) = std::process::Command::new("gsettings")
            .args(["get", "org.gnome.desktop.interface", "font-name"])
            .output()
        && result.status.success()
        && let Some(name) = family(&String::from_utf8_lossy(&result.stdout))
    {
        return Some(name);
    }
    setting("gtk-4.0/settings.ini", "gtk-font-name")
        .or_else(|| setting("gtk-3.0/settings.ini", "gtk-font-name"))
}

fn find_system_ui_fonts_uncached() -> Found {
    use fontique::{
        Collection, CollectionOptions, FallbackKey, FamilyId, GenericFamily, Language, Script,
        SourceCache,
    };
    let mut collection = Collection::new(CollectionOptions {
        shared: false,
        system_fonts: true,
    });
    let mut cache = SourceCache::default();
    let ui: Vec<FamilyId> = collection
        .generic_families(GenericFamily::SystemUi)
        .collect();
    let zh = Language::parse("zh-Hans").ok();
    let cjk: Vec<FamilyId> = collection
        .fallback_families(FallbackKey::new(Script::from_bytes(*b"Hani"), zh.as_ref()))
        .collect();
    let named = |collection: &mut Collection, names: &[&str]| {
        names
            .iter()
            .find_map(|n| collection.family_by_name(n).map(|f| f.id()))
    };
    let ui = ui
        .first()
        .copied()
        .or_else(|| named(&mut collection, &["SF Pro", "Helvetica Neue", "Segoe UI"]));
    #[cfg(target_os = "linux")]
    let ui = desktop_font()
        .and_then(|family| named(&mut collection, &[&family]))
        .or_else(|| {
            named(
                &mut collection,
                &["Inter", "Noto Sans", "Ubuntu", "Cantarell", "DejaVu Sans"],
            )
        })
        .or(ui);
    let cjk = cjk.first().copied().or_else(|| {
        named(
            &mut collection,
            &["PingFang SC", "Microsoft YaHei UI", "Microsoft YaHei"],
        )
    });
    #[cfg(target_os = "linux")]
    let cjk = named(
        &mut collection,
        &[
            "Noto Sans CJK SC",
            "Noto Sans SC",
            "Source Han Sans SC",
            "Source Han Sans CN",
            "思源黑体",
            "WenQuanYi Micro Hei",
            "WenQuanYi Zen Hei",
        ],
    )
    .or(cjk);
    let ja_locale = Language::parse("ja").ok();
    let japanese: Vec<FamilyId> = collection
        .fallback_families(FallbackKey::new(
            Script::from_bytes(*b"Hira"),
            ja_locale.as_ref(),
        ))
        .collect();
    // The first Japanese fallback that is not the Chinese font already chosen.
    let japanese = japanese
        .iter()
        .copied()
        .find(|id| Some(*id) != cjk)
        .or_else(|| {
            named(
                &mut collection,
                &["Hiragino Sans", "Yu Gothic UI", "Meiryo UI", "Meiryo"],
            )
            .filter(|id| Some(*id) != cjk)
        });
    let ko_locale = Language::parse("ko").ok();
    let korean: Vec<FamilyId> = collection
        .fallback_families(FallbackKey::new(
            Script::from_bytes(*b"Hang"),
            ko_locale.as_ref(),
        ))
        .collect();
    let korean = korean
        .iter()
        .copied()
        .find(|id| Some(*id) != cjk && Some(*id) != japanese)
        .or_else(|| named(&mut collection, &["Apple SD Gothic Neo", "Malgun Gothic"]))
        .filter(|id| Some(*id) != cjk && Some(*id) != japanese);
    // Ubuntu and Noto Sans CJK lack the small triangles used in UI labels.
    #[cfg(target_os = "linux")]
    let symbols = named(&mut collection, &["DejaVu Sans"]).filter(|id| Some(*id) != ui);
    #[cfg(not(target_os = "linux"))]
    let symbols = named(&mut collection, &["Apple Symbols", "Segoe UI Symbol"]);

    let mut out = Vec::new();
    for (name, id) in [
        ("ui-text", ui),
        (CJK_TEXT, cjk),
        ("ui-ja", japanese),
        ("ui-ko", korean),
        ("ui-symbols", symbols),
    ] {
        #[cfg(target_os = "linux")]
        if name == "ui-symbols" && id.is_none() {
            continue;
        }
        let Some(family) = id.and_then(|id| collection.family(id)) else {
            tracing::warn!("no system font for {name}");
            continue;
        };
        let Some(font) = family.default_font() else {
            continue;
        };
        let Some(blob) = font.load(Some(&mut cache)) else {
            tracing::warn!("cannot load the system font {} for {name}", family.name());
            continue;
        };
        // The UI keeps its fonts for the life of the process.
        let blob: &'static fontique::Blob<u8> = Box::leak(Box::new(blob));
        out.push(SystemFont {
            name,
            family: Box::leak(family.name().to_owned().into_boxed_str()),
            data: blob.data(),
            index: font.index(),
            weight: None,
            y_offset_factor: 0.0,
        });
    }
    // The semibold faces of the UI and Chinese fonts (AE's bold labels): a
    // static Semibold / Bold face (Segoe UI Semibold, PingFang SC Semibold,
    // Hiragino Sans GB W6, Microsoft YaHei UI Bold), or the variable font at
    // wght 600 (SF Pro). The Chinese fallback may lack one (Heiti SC).
    #[cfg(target_os = "linux")]
    let bold_cjk = cjk;
    #[cfg(not(target_os = "linux"))]
    let bold_cjk = named(
        &mut collection,
        &[
            "PingFang SC",
            "Hiragino Sans GB",
            "Microsoft YaHei UI",
            "Microsoft YaHei",
        ],
    )
    .or(cjk);
    for (name, id) in [(BOLD_TEXT, ui), (BOLD_CJK, bold_cjk)] {
        let Some(family) = id.and_then(|id| collection.family(id)) else {
            continue;
        };
        let Some(font) = family.match_font(
            fontique::FontWidth::NORMAL,
            fontique::FontStyle::Normal,
            fontique::FontWeight::SEMI_BOLD,
            false,
        ) else {
            continue;
        };
        let weight = if font.weight().value() >= 550.0 {
            None
        } else if font.has_weight_axis() {
            Some(600.0)
        } else {
            continue;
        };
        let Some(blob) = font.load(Some(&mut cache)) else {
            continue;
        };
        let blob: &'static fontique::Blob<u8> = Box::leak(Box::new(blob));
        out.push(SystemFont {
            name,
            family: Box::leak(family.name().to_owned().into_boxed_str()),
            data: blob.data(),
            index: font.index(),
            weight,
            y_offset_factor: 0.0,
        });
    }
    for face in &mut out {
        face.y_offset_factor = ink_offset(face, face.data).unwrap_or_default();
    }
    let mut plain = Vec::new();
    for face in [Face::Arial, Face::Tahoma, Face::Trebuchet] {
        let family = named(&mut collection, face.families());
        let family = family.and_then(|id| collection.family(id));
        let font = family.as_ref().and_then(|family| {
            let (width, style) = (fontique::FontWidth::NORMAL, fontique::FontStyle::Normal);
            family.match_font(width, style, fontique::FontWeight::NORMAL, false)
        });
        let Some((font, blob)) = font.and_then(|f| Some((f, f.load(Some(&mut cache))?))) else {
            continue;
        };
        let blob: &'static fontique::Blob<u8> = Box::leak(Box::new(blob));
        plain.push(SystemFont {
            name: face.name(),
            family: face.families()[0],
            data: blob.data(),
            index: font.index(),
            weight: None,
            y_offset_factor: 0.0,
        });
    }
    Found { ui: out, plain }
}

/// epaint centres each fallback's line box in the row. Move the ink to that
/// same centre. Font coordinates point up, epaint's offset points down.
fn ink_offset(face: &SystemFont, bytes: &[u8]) -> Option<f32> {
    use skrifa::{
        FontRef, MetadataProvider,
        instance::{LocationRef, Size},
    };

    let sample = match face.name {
        "ui-text" | BOLD_TEXT => 'H',
        // In light faces the enclosing box of 国 can stop short of the
        // main strokes. Use the full centre stem for running text and
        // the heavy enclosure for the heavier face.
        CJK_TEXT => '中',
        BOLD_CJK => '国',
        "ui-ja" => 'あ',
        "ui-ko" => '한',
        _ => return None,
    };
    let font = FontRef::from_index(bytes, face.index).ok()?;
    let glyph = font.charmap().map(sample)?;
    let size = Size::unscaled();
    // Match epaint: default line metrics, outlines at the chosen weight.
    let m = font.metrics(size, LocationRef::default());
    let location = font.axes().location(face.weight.map(|w| ("wght", w)));
    let ink = font.glyph_metrics(size, &location).bounds(glyph)?;
    if m.units_per_em == 0 || ink.y_max <= ink.y_min {
        return None;
    }
    let baseline = m.ascent + m.descent - m.leading;
    Some((ink.y_max + ink.y_min - baseline) / (2.0 * f32::from(m.units_per_em)))
}

const BOLD_TEXT: &str = "ui-text-bold";
const CJK_TEXT: &str = "ui-cjk";
const BOLD_CJK: &str = "ui-cjk-bold";
/// The egui family of [`bold`].
const BOLD_FAMILY: &str = "ui-bold";
const SMALL_TITLE_FAMILY: &str = "ui-small-dialog-title";

/// The fonts of windows that are laid out with them, beside the UI's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    /// Nearly everything.
    Arial,
    /// The name of a picture, above it.
    Tahoma,
    /// A few letters on a button.
    Trebuchet,
}

impl Face {
    fn name(self) -> &'static str {
        match self {
            Face::Arial => "face-arial",
            Face::Tahoma => "face-tahoma",
            Face::Trebuchet => "face-trebuchet",
        }
    }

    /// It, and what is alike where the system does not have it.
    fn families(self) -> &'static [&'static str] {
        match self {
            Face::Arial => &["Arial", "Liberation Sans"],
            Face::Tahoma => &["Tahoma", "DejaVu Sans"],
            Face::Trebuchet => &["Trebuchet MS", "Fira Sans"],
        }
    }
}

/// `face` at `size`; the UI's font where the system has nothing like it.
pub fn face(ctx: &Context, face: Face, size: f32) -> FontId {
    let family = FontFamily::Name(face.name().into());
    match ctx.fonts(|f| f.definitions().families.contains_key(&family)) {
        true => FontId::new(size, family),
        false => font(size),
    }
}

/// The UI font's semibold weight at `size` (AE's bold labels), when the
/// system has one and `ctx` uses the UI fonts.
pub fn bold(ctx: &Context, size: f32) -> Option<FontId> {
    named_font(ctx, size, BOLD_FAMILY)
}

fn named_font(ctx: &Context, size: f32, name: &'static str) -> Option<FontId> {
    let family = FontFamily::Name(name.into());
    ctx.fonts(|f| f.definitions().families.contains_key(&family))
        .then(|| FontId::new(size, family))
}

/// At 100% and 125% on Windows, YaHei Bold closes up dense strokes in
/// 14.4 pt titles. Keep the Latin weight and use the regular CJK fallback.
pub(crate) fn dialog_title_font(ctx: &Context, size: f32) -> FontId {
    if cfg!(windows)
        && size * ctx.pixels_per_point() < 20.0
        && let Some(title) = named_font(ctx, size, SMALL_TITLE_FAMILY)
    {
        return title;
    }
    bold(ctx, size).unwrap_or_else(|| font(size))
}

/// Installs [`ui_font_definitions`] in `ctx`.
pub fn install_fonts(ctx: &Context) {
    ctx.set_fonts(ui_font_definitions());
}

/// [`system_ui_fonts`] as egui's proportional and monospace families (the UI's
/// monospace text also uses the system UI font, as AE does).
pub fn ui_font_definitions() -> FontDefinitions {
    ui_fonts(system_ui_fonts())
}

fn ui_fonts(faces: &[SystemFont]) -> FontDefinitions {
    let mut defs = FontDefinitions::empty();
    let mut names = Vec::new();
    let mut bold = Vec::new();
    let mut latin_origin = 0.0;
    for font in faces {
        let mut data = FontData::from_static(font.data);
        data.index = font.index;
        // Keep the full measured slope at every weight. epaint snaps the
        // baseline and the glyph origin separately. When the body face is
        // already within one pixel at 1x, align that origin just inside the
        // half-pixel boundary. This bias is in points, so it never grows
        // with the font size or erases a large title's correction.
        data.tweak.y_offset_factor = font.y_offset_factor;
        let body = font.y_offset_factor * metrics::FONT_SIZE;
        let edge = 0.5 - egui::emath::GUI_ROUNDING;
        let mut origin = body.clamp(-edge, edge);
        if matches!(font.name, "ui-text" | BOLD_TEXT) {
            latin_origin = origin;
        }
        if body.abs() < 1.0 {
            // On fractional Windows scales a nearly aligned fallback can
            // snap one pixel later than the primary face. Share the body
            // origin when the measured corrections point the same way.
            if cfg!(windows) && font.name == CJK_TEXT && body * latin_origin > 0.0 {
                origin = latin_origin;
            }
            data.tweak.y_offset = origin - body;
        }
        // A large correction can round against the baseline. Move the
        // difference into the fallback's line metrics before layout, keeping
        // the primary face's 1x origin and the full measured correction.
        #[cfg(windows)]
        if body.abs() >= 1.0 && matches!(font.name, CJK_TEXT | BOLD_CJK) {
            data.tweak.y_offset_factor = latin_origin / metrics::FONT_SIZE;
            data.baseline_shift_factor = font.y_offset_factor - data.tweak.y_offset_factor;
            if font.name == BOLD_CJK {
                // Small CJK glyphs use whole pixel sizes. Anchor the bold face
                // at the snapped body size so the next size up does not shift
                // the title by an extra pixel at 100%.
                data.tweak.y_offset =
                    latin_origin - metrics::FONT_SIZE.round() * data.tweak.y_offset_factor;
            }
        }
        #[cfg(windows)]
        if matches!(font.name, CJK_TEXT | BOLD_CJK) {
            data.snap_small_glyphs = true;
        }
        if let Some(w) = font.weight {
            data.tweak.coords = egui::epaint::text::VariationCoords::new([(b"wght", w)]);
        }
        defs.font_data.insert(font.name.to_owned(), data.into());
        if matches!(font.name, BOLD_TEXT | BOLD_CJK) {
            bold.push(font.name.to_owned());
        } else {
            names.push(font.name.to_owned());
        }
    }
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        defs.families.insert(family, names.clone());
    }
    for font in &found_fonts().plain {
        let mut data = FontData::from_static(font.data);
        data.index = font.index;
        // (Fitted to the pixels, thin strokes of theirs are gone: the N of Trebuchet's.)
        data.tweak.hinting = Some(false);
        defs.font_data.insert(font.name.to_owned(), data.into());
        // (What it has no letters for.)
        let family = std::iter::once(font.name.to_owned()).chain(names.iter().cloned());
        defs.families
            .insert(FontFamily::Name(font.name.into()), family.collect());
    }
    if bold.iter().any(|n| n == BOLD_TEXT) {
        bold.extend(names.iter().cloned());
        if cfg!(windows) && names.iter().any(|n| n == CJK_TEXT) {
            let title = bold.iter().filter(|n| *n != BOLD_CJK).cloned().collect();
            defs.families
                .insert(FontFamily::Name(SMALL_TITLE_FAMILY.into()), title);
        }
        defs.families
            .insert(FontFamily::Name(BOLD_FAMILY.into()), bold);
    }
    defs
}

/// Apply the AE dark look to egui's built-in widgets.
pub fn apply(ctx: &Context) {
    install_fonts(ctx);
    crate::clicks::configure(ctx, None);
    ctx.options_mut(|o| {
        // One palette whatever the system's theme: the other appearances are
        // drawn by mapping its grays (`apply_appearance`).
        o.theme_preference = egui::ThemePreference::Dark;
        // The workspace saves unclaimed zoom shortcuts as interface size steps.
        o.zoom_with_keyboard = false;
        // The shell sets the native window theme from the workbench
        // appearance; egui would hand it back to the system's on the first
        // pass (a dark title bar over Light on a dark-mode Mac).
        o.sync_window_theme = false;
    });
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Small, small()),
            (TextStyle::Body, body()),
            (TextStyle::Button, body()),
            (TextStyle::Heading, font(13.0)),
            (TextStyle::Monospace, FontId::monospace(11.0)),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(6.0, 4.0);
        style.spacing.button_padding = egui::vec2(6.0, 2.0);
        style.spacing.interact_size.y = 18.0;
        style.spacing.menu_margin = egui::Margin::same(4);
        style.interaction.selectable_labels = false;
        let v = &mut style.visuals;
        *v = egui::Visuals::dark();
        v.panel_fill = color::PANEL;
        v.window_fill = color::PANEL;
        v.extreme_bg_color = color::FIELD;
        v.faint_bg_color = color::ROW;
        v.override_text_color = Some(color::TEXT);
        v.selection.bg_fill = color::ACCENT;
        v.selection.stroke.color = color::TEXT_STRONG;
        v.hyperlink_color = color::ACCENT;
        v.window_stroke = egui::Stroke::new(1.0, color::DIVIDER);
        v.window_corner_radius = egui::CornerRadius::same(4);
        v.menu_corner_radius = egui::CornerRadius::same(4);
        v.popup_shadow = egui::Shadow::NONE;
        v.window_shadow = egui::Shadow::NONE;
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = color::PANEL;
        w.noninteractive.fg_stroke.color = color::TEXT;
        w.noninteractive.bg_stroke.color = color::DIVIDER;
        w.inactive.bg_fill = color::FIELD;
        w.inactive.weak_bg_fill = color::FIELD;
        w.inactive.fg_stroke.color = color::TEXT;
        w.inactive.bg_stroke = egui::Stroke::new(1.0, color::FIELD_BORDER);
        w.hovered.bg_fill = color::HOVER;
        w.hovered.weak_bg_fill = color::HOVER;
        w.hovered.fg_stroke.color = color::TEXT_STRONG;
        w.hovered.bg_stroke = egui::Stroke::new(1.0, color::DIVIDER);
        w.active.bg_fill = color::BUTTON_ON;
        w.active.weak_bg_fill = color::BUTTON_ON;
        w.active.fg_stroke.color = color::TEXT_STRONG;
        for s in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            s.corner_radius = egui::CornerRadius::same(metrics::CONTROL_RADIUS);
        }
    });
}

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::mixed_label;

#[cfg(all(test, any(windows, target_os = "macos", target_os = "linux")))]
mod tests;

#[cfg(test)]
#[test]
fn small_dialog_titles_keep_latin_weight_and_follow_display_scale() {
    let ctx = crate::testing::ctx_with_fonts();
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let mut input = egui::RawInput::default();
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(scale);
        let mut output = ctx.run_ui(input, |_| {
            let title = dialog_title_font(&ctx, 14.4);
            let usual = bold(&ctx, 14.4).unwrap_or_else(|| font(14.4));
            assert_eq!(title.size, usual.size);
            ctx.fonts(|f| {
                let defs = f.definitions();
                if cfg!(windows)
                    && scale <= 1.25
                    && defs.font_data.contains_key(CJK_TEXT)
                    && defs.font_data.contains_key(BOLD_TEXT)
                {
                    let faces = &defs.families[&title.family];
                    assert_eq!(faces[0], BOLD_TEXT);
                    assert!(faces.iter().any(|n| n == CJK_TEXT));
                    assert!(!faces.iter().any(|n| n == BOLD_CJK));
                } else {
                    assert_eq!(title, usual);
                }
            });
        });
        output.textures_delta.clear();
    }
}

#[cfg(test)]
#[test]
fn accessible_contrast_brightens_text_like_ae() {
    let gray = |v: f32| contrast_text_gray(v).round() as u8;
    // AE 26.2 with Accessibility Color Contrast on: body text #b0 -> #eb,
    // strong text #d0 -> #ff, dim text #6a unchanged.
    assert_eq!(gray(176.0), 0xeb);
    assert_eq!(gray(208.0), 0xff);
    assert_eq!(gray(106.0), 0x6a);
    assert_eq!(gray(29.0), 29);
    for theme in [Appearance::Darkest, Appearance::Dark, Appearance::Light] {
        let difference = |accessible| {
            let text = if accessible {
                contrast_text_gray(177.0)
            } else {
                177.0
            };
            (theme_gray(text, theme) - theme_gray(29.0, theme)).abs()
        };
        assert!(difference(true) > difference(false), "{theme:?}");
        assert_eq!(adjust(Color32::RED, theme), Color32::RED);
    }
    assert_eq!(adjust(color::PANEL, Appearance::Darkest), color::PANEL);
}

#[cfg(test)]
#[test]
fn the_native_window_theme_is_left_to_the_shell() {
    let ctx = Context::default();
    apply(&ctx);
    // egui would hand the window back to the system's theme on the first
    // pass: a dark title bar over the Light appearance on a dark-mode Mac.
    let input = egui::RawInput {
        system_theme: Some(egui::Theme::Light),
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |_| {});
    out.textures_delta.clear();
    let commands = out
        .viewport_output
        .get(&egui::ViewportId::ROOT)
        .map(|v| v.commands.clone())
        .unwrap_or_default();
    assert!(
        !commands
            .iter()
            .any(|c| matches!(c, egui::ViewportCommand::SetTheme(_))),
        "{commands:?}"
    );
    // One palette whatever the system's theme.
    assert_eq!(ctx.theme(), egui::Theme::Dark);
}

#[cfg(test)]
#[test]
fn the_title_bar_turns_light_with_the_light_appearance() {
    let bar = |a| adjust(title_gray(color::TITLE_BAR, a), a);
    // Darkest keeps AE's measured tint.
    assert_eq!(bar(Appearance::Darkest), color::TITLE_BAR);
    let light = bar(Appearance::Light);
    assert!(light.r() > 0xc0, "{light:?}");
    assert!(
        light.r() == light.g() && light.g() == light.b(),
        "{light:?}"
    );
}
