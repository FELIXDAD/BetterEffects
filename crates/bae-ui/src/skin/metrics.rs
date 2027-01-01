//! Bind visual metrics once per window and skin change. Text locations and
//! hit boxes are laid out with the system face. A replacement face can only
//! use space that was already reserved for that particular label.
use super::{Density, Skin, SkinStyle};
use crate::theme;
use egui::{Context, FontData, FontFamily, FontId, Galley, Shape, Style, TextStyle, Ui};
use std::sync::Arc;

const FAMILY: &str = "bae-skin-face";
type Finish = fn(&Context);

thread_local! {
    static FINISH: std::cell::Cell<Finish> = const { std::cell::Cell::new(|_| {}) };
}

/// No extra condition on a stock frame. The bound pass is empty until a
/// skin actually requests an installed family.
pub fn finish_skin(ctx: &Context) {
    FINISH.get()(ctx);
}

fn configure(style: &mut Style, s: SkinStyle, animation: f32) {
    let v = &mut style.visuals;
    let radius = s.shape.radius;
    v.window_corner_radius = egui::CornerRadius::same(radius.unwrap_or(4));
    v.menu_corner_radius = v.window_corner_radius;
    v.window_stroke.width = s.shape.border;
    let shadow = s.shape.shadow.unwrap_or(0);
    v.popup_shadow = if shadow == 0 {
        egui::Shadow::NONE
    } else {
        egui::Shadow {
            offset: [0, (shadow / 4) as i8],
            blur: shadow,
            spread: 0,
            color: egui::Color32::from_black_alpha(96),
        }
    };
    v.window_shadow = v.popup_shadow;
    let w = &mut v.widgets;
    for widget in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        widget.corner_radius = egui::CornerRadius::same(radius.unwrap_or(3));
    }
    w.inactive.bg_stroke.width = s.shape.border;
    w.hovered.bg_stroke.width = s.shape.border;
    style.spacing.item_spacing = match s.shape.density {
        Density::Standard => egui::vec2(6., 4.),
        Density::Compact => egui::vec2(4., 2.),
        Density::Roomy => egui::vec2(8., 6.),
    };
    style.spacing.interact_size.y = s.parts.control_height.unwrap_or(18.);
    for (key, size) in [
        (TextStyle::Small, s.font.small),
        (TextStyle::Body, s.font.size),
        (TextStyle::Button, s.font.size),
    ] {
        style.text_styles.insert(key, FontId::proportional(size));
    }
    style.animation_time = if s.motion.enabled {
        animation / s.motion.speed
    } else {
        0.
    };
}

#[derive(Clone, Copy)]
struct Window {
    generation: u64,
    animation: f32,
    alternate: bool,
}

/// Called on the existing custom color path or when restoring the original
/// selection colors. No new per-frame storage lookup for Classic.
pub(crate) fn sync(ui: &mut Ui, skin: Option<&Skin>) {
    let id = egui::Id::new("bae.skin.metrics");
    let previous = ui.ctx().data(|d| d.get_temp::<Window>(id));
    let generation = theme::skin_generation();
    if previous.is_some_and(|s| s.generation == generation) {
        return;
    }
    let animation = previous.map_or(ui.style().animation_time, |s| s.animation);
    let extra = skin.and_then(|s| s.extension.as_ref());
    let style = extra.map_or(SkinStyle::CLASSIC, |e| e.style);
    let alternate = extra.is_some_and(|e| e.family != "system" && install(ui.ctx(), &e.family));
    if !alternate && previous.is_some_and(|s| s.alternate) {
        theme::install_fonts(ui.ctx());
    }
    if previous.is_some_and(|s| s.alternate) {
        ui.ctx()
            .data_mut(|d| d.remove::<LabelCache>(egui::Id::new(FAMILY)));
    }
    FINISH.set(if alternate { fit_labels } else { |_| {} });
    ui.ctx().data_mut(|d| {
        d.insert_temp(
            id,
            Window {
                generation,
                animation,
                alternate,
            },
        )
    });
    ui.ctx()
        .all_styles_mut(|current| configure(current, style, animation));
    configure(ui.style_mut(), style, animation);
    if alternate {
        ui.ctx().request_repaint();
    }
}

fn install(ctx: &Context, name: &str) -> bool {
    use fontique::{Collection, CollectionOptions};
    let mut system = Collection::new(CollectionOptions {
        shared: false,
        system_fonts: true,
    });
    let Some(family) = system.family_by_name(name) else {
        return false;
    };
    let Some(font) = family.default_font() else {
        return false;
    };
    let Some(blob) = font.load(None) else {
        return false;
    };
    let mut data = FontData::from_owned(blob.data().to_vec());
    data.index = font.index();
    let mut defs = theme::ui_font_definitions();
    let mut fallback = defs.families[&FontFamily::Proportional].clone();
    fallback.insert(0, FAMILY.into());
    defs.font_data.insert(FAMILY.into(), data.into());
    defs.families
        .insert(FontFamily::Name(FAMILY.into()), fallback);
    ctx.set_fonts(defs);
    true
}

fn fits(original: &Galley, candidate: &Galley) -> bool {
    !candidate.elided
        && original.rows.len() == candidate.rows.len()
        && candidate.size().x <= original.size().x
        && candidate.size().y <= original.size().y
}

/// Egui reuses a galley for identical jobs until the font atlas changes.
/// Holding the original for one pass keeps its address unique, including
/// while a new atlas or a different display scale is taking effect.
#[derive(Clone)]
struct FittedLabel {
    _original: Arc<Galley>,
    replacement: Option<Arc<Galley>>,
    used: bool,
}

#[derive(Clone, Default)]
struct LabelCache(std::collections::HashMap<usize, FittedLabel>);

impl LabelCache {
    fn get(
        &mut self,
        original: &Arc<Galley>,
        layout: impl FnOnce() -> Arc<Galley>,
    ) -> Option<Arc<Galley>> {
        let key = Arc::as_ptr(original) as usize;
        if let Some(label) = self.0.get_mut(&key) {
            label.used = true;
            return label.replacement.clone();
        }
        let candidate = layout();
        let replacement = fits(original, &candidate).then_some(candidate);
        if self.0.len() < 4096 {
            self.0.insert(
                key,
                FittedLabel {
                    _original: original.clone(),
                    replacement: replacement.clone(),
                    used: true,
                },
            );
        }
        replacement
    }

    fn finish(&mut self) {
        self.0.retain(|_, entry| std::mem::take(&mut entry.used));
    }
}

fn fit_labels(ctx: &Context) {
    let alternate = FontFamily::Name(FAMILY.into());
    // set_fonts takes effect at the start of the next pass.
    if !ctx.fonts(|f| f.definitions().families.contains_key(&alternate)) {
        return;
    }
    let id = egui::Id::new(FAMILY);
    let mut labels = ctx
        .data_mut(|d| d.remove_temp::<LabelCache>(id))
        .unwrap_or_default();
    let layers = ctx.memory(|m| m.layer_ids().collect::<Vec<_>>());
    // Never hold the graphics lock while laying out the substitute text.
    let mut graphics = ctx.graphics_mut(std::mem::take);
    ctx.fonts_mut(|fonts| {
        let mut replace = |original: &Arc<Galley>| {
            if original.elided
                || original.rows.len() != 1
                || original.job.sections.len() != 1
                || original.job.sections[0].format.font_id.family != FontFamily::Proportional
            {
                return None;
            }
            labels.get(original, || {
                let mut job = (*original.job).clone();
                job.sections[0].format.font_id.family = alternate.clone();
                fonts.layout_job(job)
            })
        };
        for layer in layers {
            if let Some(list) = graphics.get_mut(layer) {
                for i in 0..list.next_idx().0 {
                    list.mutate_shape(egui::layers::ShapeIdx(i), |s| {
                        substitute(&mut s.shape, &mut replace);
                    });
                }
            }
        }
    });
    ctx.graphics_mut(|g| *g = graphics);
    labels.finish();
    ctx.data_mut(|d| d.insert_temp(id, labels));
}

fn substitute(shape: &mut Shape, replace: &mut impl FnMut(&Arc<Galley>) -> Option<Arc<Galley>>) {
    match shape {
        Shape::Vec(group) => {
            for s in group {
                substitute(s, replace);
            }
        }
        Shape::Text(text) => {
            if let Some(fitted) = replace(&text.galley) {
                text.pos.y += (text.galley.size().y - fitted.size().y) * 0.5;
                text.galley = fitted;
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn font_fit_reuses_accepted_and_rejected_labels_for_the_visible_frame() {
        let ctx = crate::testing::ctx_with_fonts();
        let output = ctx.run_ui(Default::default(), |ui| {
            let paint = |size| {
                ui.painter().layout_no_wrap(
                    "Layer name".into(),
                    FontId::proportional(size),
                    egui::Color32::WHITE,
                )
            };
            let small = paint(11.);
            let large = paint(18.);
            let mut labels = LabelCache::default();
            assert!(labels.get(&small, || large.clone()).is_none());
            assert!(labels.get(&large, || small.clone()).is_some());
            labels.finish();
            assert!(labels.get(&small, || panic!("rejected twice")).is_none());
            assert!(labels.get(&large, || panic!("laid out twice")).is_some());
            labels.finish();
            labels.finish();
            assert!(labels.0.is_empty());
        });
        output.drop_without_applying_deltas();
    }

    #[test]
    fn metrics_restore_the_measured_defaults() {
        let ctx = crate::testing::ctx_with_fonts();
        theme::apply(&ctx);
        let mut style = (*ctx.style_of(egui::Theme::Dark)).clone();
        let original = style.clone();
        let skin = Skin::from_toml("custom-1", "skin_version=2\n[shape]\ndensity='compact'\nradius=12\nshadow=9\n[font]\nsize=15\n[motion]\nenabled=false").unwrap();
        configure(&mut style, skin.style(), original.animation_time);
        assert_eq!(style.animation_time, 0.);
        assert_eq!(style.spacing.item_spacing, egui::vec2(4., 2.));
        assert_eq!(style.text_styles[&TextStyle::Body].size, 15.);
        configure(&mut style, SkinStyle::CLASSIC, original.animation_time);
        assert_eq!(style, original);
    }

    #[test]
    fn an_overwide_label_keeps_the_system_face() {
        let ctx = crate::testing::ctx_with_fonts();
        let output = ctx.run_ui(Default::default(), |ui| {
            let paint = |size| {
                ui.painter().layout_no_wrap(
                    "Layer name".into(),
                    FontId::proportional(size),
                    egui::Color32::WHITE,
                )
            };
            let stock = paint(12.);
            assert!(fits(&stock, &stock));
            assert!(!fits(&stock, &paint(18.)));
        });
        output.drop_without_applying_deltas();
    }
}
