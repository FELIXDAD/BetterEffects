//! Interface size is relative to each display's scale. Window sizes here are
//! in system points, before egui's extra zoom.
use super::{Kind, Preferences, schema, tr};
use bae_prefs::keys::INTERFACE_SIZE;
use egui::{Context, Shape, Vec2};

pub const MIN_WINDOW: [f64; 2] = [640., 400.];

fn steps() -> impl DoubleEndedIterator<Item = (u16, &'static str)> {
    let options = match schema::find(INTERFACE_SIZE).map(|p| p.kind) {
        Some(Kind::Choice { options, .. }) => options,
        _ => &[],
    };
    options
        .iter()
        .filter_map(|o| Some((o.value.parse().ok()?, o.value)))
}

impl super::SettingsDialog {
    /// Step from the requested value, even while a small window displays a
    /// lower one. Only the size goes to disk, not other pending edits.
    pub fn step_interface_size(
        &mut self,
        store: &bae_prefs::PrefsStore,
        command: &str,
        zoom: f32,
    ) -> std::io::Result<Option<&'static str>> {
        use crate::action::ids;
        let saved = store.current();
        let source = if self.is_open() { self.draft() } else { &saved };
        let current = source
            .str(INTERFACE_SIZE)
            .parse::<u16>()
            .unwrap_or_else(|_| (zoom * 100.).round() as u16);
        let value = match command {
            ids::INTERFACE_AUTO => "auto",
            ids::INTERFACE_LARGER | ids::INTERFACE_SMALLER => {
                let next = if command == ids::INTERFACE_LARGER {
                    steps().find(|&(n, _)| n > current)
                } else {
                    steps().rfind(|&(n, _)| n < current)
                };
                let Some((_, value)) = next else {
                    return Ok((command == ids::INTERFACE_LARGER)
                        .then(|| tr("Interface size is already at its maximum.")));
                };
                value
            }
            _ => return Ok(None),
        };
        if self.is_open() {
            self.set(INTERFACE_SIZE, value);
        }
        let mut prefs = (*saved).clone();
        prefs.set(INTERFACE_SIZE, value);
        store.set(prefs)?;
        Ok(None)
    }
}

/// Called on opening, resizing, changing displays and editing preferences.
pub fn apply_interface_size(ctx: &Context, prefs: &Preferences, size: Vec2) -> Option<String> {
    if size.x <= 0. || size.y <= 0. {
        return None; // Minimized.
    }
    let wanted = prefs.str(INTERFACE_SIZE).parse::<u16>().unwrap_or(100);
    let [w, h] = MIN_WINDOW;
    let limit = (size.x / w as f32).min(size.y / h as f32) * 100.;
    let applied = if wanted <= 100 || wanted as f32 <= limit + 0.001 {
        wanted
    } else {
        steps()
            .rfind(|&(n, _)| n <= wanted && n as f32 <= limit + 0.001)
            .map_or(100, |(n, _)| n)
    };
    let zoom = f32::from(applied) / 100.;
    if zoom != ctx.zoom_factor() {
        if zoom != 1. && ctx.plugin_opt::<PixelBorders>().is_none() {
            ctx.add_plugin(PixelBorders);
        }
        // The shell restores floating positions before egui's first pass.
        // Set the initial scale now. Later changes use egui's deferred zoom
        // so an in-progress pass never mixes coordinate systems.
        if ctx.cumulative_pass_nr() == 0 {
            ctx.options_mut(|options| options.zoom_factor = zoom);
        } else {
            ctx.set_zoom_factor(zoom);
        }
    }
    let limited = (wanted != applied).then_some((wanted, applied));
    let key = egui::Id::new("interface-size-limit");
    let previous = ctx.data_mut(|d| d.remove_temp::<(u16, u16)>(key));
    if let Some(pair) = limited {
        ctx.data_mut(|d| d.insert_temp(key, pair));
        if limited != previous {
            return Some(
                tr("This window fits up to {size}%. Enlarge it to use the selected size.")
                    .replace("{size}", &applied.to_string()),
            );
        }
    }
    None
}

// egui snaps the edges of straight lines and rectangles, but a fractional
// stroke width still feathers one edge. Leave paths and artwork alone.
struct PixelBorders;
impl egui::Plugin for PixelBorders {
    fn debug_name(&self) -> &'static str {
        "PixelBorders"
    }

    fn output_hook(&mut self, ctx: &Context, output: &mut egui::FullOutput) {
        let ppp = output.pixels_per_point;
        if ppp.fract() == 0. || ctx.zoom_factor() == 1. {
            return;
        }
        let width = ppp.round().max(1.) / ppp;
        for shape in &mut output.shapes {
            let stroke = match &mut shape.shape {
                Shape::Rect(r) => &mut r.stroke,
                Shape::LineSegment {
                    points: [a, b],
                    stroke,
                } if a.x == b.x || a.y == b.y => stroke,
                _ => continue,
            };
            if stroke.width == 1. {
                stroke.width = width;
            }
        }
    }
}
