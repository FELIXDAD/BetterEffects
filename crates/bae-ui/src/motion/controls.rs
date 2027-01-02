//! Decorations keep their own paint coordinates. They never move an interaction.
use super::{Kind, Step};
use egui::{Context, Id, LayerId, Pos2, Rect, Shape, Ui, Vec2, ViewportId, pos2};
use std::cell::{Cell, RefCell};

thread_local! {
    static INSTALLED: Cell<bool> = const { Cell::new(false) };
    static ALLOWED: Cell<fn() -> bool> = const { Cell::new(|| true) };
    static PLAYING: Cell<bool> = const { Cell::new(false) };
    static HOT: RefCell<Vec<(Id, ViewportId, Glide, bool)>> = const { RefCell::new(Vec::new()) };
    static POLICY: Cell<Option<(u64,bool)>> = const { Cell::new(None) };
    static WINDOWS: RefCell<Vec<Surface>> = const { RefCell::new(Vec::new()) };
}

/// Installed once on the shell thread. No system calls on idle frames.
pub fn install_policy(allowed: fn() -> bool) {
    INSTALLED.set(true);
    ALLOWED.set(allowed);
    POLICY.set(None);
}

pub fn preview(playing: bool) {
    PLAYING.set(playing);
}

pub fn enabled(ctx: &Context) -> bool {
    if PLAYING.get() || ctx.global_style().animation_time == 0. {
        return false;
    }
    let n = ctx.cumulative_frame_nr();
    if let Some((frame, allowed)) = POLICY.get()
        && frame == n
    {
        return allowed;
    }
    let allowed = ALLOWED.get()();
    POLICY.set(Some((n, allowed)));
    allowed
}

/// Paint coordinates and their velocity. An unset clock starts on the next
/// predicted frame, including after a long pause between user gestures.
#[derive(Clone, Copy, Debug, Default)]
pub struct Glide {
    pub shown: Pos2,
    velocity: Vec2,
    last: Option<f64>,
}

impl Glide {
    pub fn from(shown: Pos2) -> Self {
        Self {
            shown,
            velocity: Vec2::ZERO,
            last: None,
        }
    }

    pub fn advance(&mut self, ctx: &Context, target: Pos2, kind: Kind, scale: f32) -> Pos2 {
        if self.shown != target {
            let (now, predicted) = ctx.input(|i| (i.time, i.predicted_dt));
            if !enabled(ctx) {
                *self = Self::from(target);
            } else if self.last != Some(now) {
                let dt = self
                    .last
                    .replace(now)
                    .map_or(predicted, |last| (now - last) as f32);
                self.shown =
                    Step::new(kind, dt, scale).point(self.shown, target, &mut self.velocity);
                if self.shown != target {
                    ctx.request_repaint();
                }
            }
        }
        if self.shown == target {
            self.last = None;
            self.velocity = Vec2::ZERO;
        }
        self.shown
    }
}

/// No delay entering a control. Only a hovered or fading control owns state.
pub(crate) fn hover(resp: &egui::Response) -> f32 {
    let bright = resp.hovered();
    if !INSTALLED.get() {
        return if bright { 1. } else { 0. };
    }
    HOT.with_borrow_mut(|hot| {
        if hot.is_empty() && !bright {
            return 0.;
        }
        let Some(i) = hot.iter().position(|v| v.0 == resp.id) else {
            if bright {
                hot.push((
                    resp.id,
                    resp.ctx.viewport_id(),
                    Glide::from(pos2(1., 0.)),
                    true,
                ));
            }
            return if bright { 1. } else { 0. };
        };
        let (_, _, glide, seen) = &mut hot[i];
        *seen = true;
        if bright {
            *glide = Glide::from(pos2(1., 0.));
            return 1.;
        }
        let x = glide
            .advance(&resp.ctx, Pos2::ZERO, Kind::Disappear, 255.)
            .x;
        if x <= 0. {
            hot.swap_remove(i);
        }
        x.clamp(0., 1.)
    })
}

/// A moving switch thumb. Only keep state while it is actually moving.
pub(crate) fn thumb(ui: &Ui, id: Id, on: bool, changed: bool, distance: f32) -> f32 {
    let target = if on { distance } else { 0. };
    let previous = ui.data_mut(|d| d.remove_temp::<Glide>(id));
    if previous.is_none() && !changed {
        return target;
    }
    let mut glide = previous.unwrap_or_else(|| Glide::from(pos2(distance - target, 0.)));
    let x = glide
        .advance(
            ui.ctx(),
            pos2(target, 0.),
            Kind::Move,
            ui.pixels_per_point(),
        )
        .x;
    if x != target {
        ui.data_mut(|d| d.insert_temp(id, glide));
    }
    x
}

/// Animate both ends, only while the selected tab changes. Resize and
/// direct manipulation of the strip always use the current layout.
pub(crate) fn underline(ui: &Ui, strip: Id, tab: Id, mut rect: Rect) -> Rect {
    let target = pos2(rect.left(), rect.right());
    let saved = ui.data(|d| d.get_temp::<(Id, Glide, Pos2)>(strip));
    let mut glide = match saved {
        Some((last, g, goal)) if last == tab && goal == target && g.shown == target => return rect,
        Some((last, g, goal)) if last != tab || goal == target => g,
        _ => Glide::from(target),
    };
    let ends = glide.advance(ui.ctx(), target, Kind::Move, ui.pixels_per_point());
    ui.data_mut(|d| d.insert_temp(strip, (tab, glide, target)));
    rect.min.x = ends.x;
    rect.max.x = ends.y;
    rect
}

// Only the drawing survives closing. A closing menu has no UI, focus,
// accessibility nodes, hit regions, or action callbacks.
struct Surface {
    viewport: ViewportId,
    layer: LayerId,
    visible: bool,
    dialog: bool,
    center: Pos2,
    fade: Glide,
    paint: egui::layers::PaintList,
}

// egui's Popup creates a fading Area before it calls the content builder.
// Scope the override to that Area, including the frame it paints behind the
// contents. Restore the exact style before building any child controls.
struct MenuStyle(Context, std::sync::Arc<egui::Style>);
impl Drop for MenuStyle {
    fn drop(&mut self) {
        self.0.set_global_style(self.1.clone());
    }
}

fn immediate_frame(popup: &egui::Popup<'_>) -> Option<MenuStyle> {
    if !INSTALLED.get() || !popup.is_open() {
        return None;
    }
    let ctx = popup.ctx();
    let style = ctx.global_style();
    if style.animation_time == 0.
        || egui::AreaState::load(ctx, popup.get_id())
            .and_then(|state| state.last_became_visible_at)
            .is_some_and(|start| {
                ctx.time() - start >= f64::from(style.animation_time)
                    && ctx.read_response(popup.get_id()).is_some()
            })
    {
        return None;
    }
    ctx.global_style_mut(|s| s.animation_time = 0.);
    Some(MenuStyle(ctx.clone(), style))
}

pub(crate) fn show_menu<R>(
    popup: egui::Popup<'_>,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<egui::InnerResponse<R>> {
    let restore = immediate_frame(&popup);
    popup.show(|ui| {
        drop(restore);
        surface(ui, false);
        content(ui)
    })
}

pub(crate) fn dialog(ui: &mut Ui) {
    surface(ui, true);
}

fn surface(ui: &mut Ui, dialog: bool) {
    if !INSTALLED.get() || ui.is_sizing_pass() || !ui.is_visible() {
        return;
    }
    ui.set_opacity(1.);
    let viewport = ui.ctx().viewport_id();
    let layer = ui.layer_id();
    WINDOWS.with_borrow_mut(|all| {
        if let Some(active) = all
            .iter_mut()
            .find(|s| s.viewport == viewport && s.layer == layer)
        {
            active.visible = true;
            if !dialog {
                active.fade = Glide::from(pos2(1., 0.));
            }
        } else if enabled(ui.ctx()) {
            all.push(Surface {
                viewport,
                layer,
                visible: true,
                dialog,
                center: Pos2::ZERO,
                fade: if dialog {
                    ui.ctx().request_repaint();
                    Glide {
                        shown: pos2(0.6, 0.),
                        velocity: Vec2::ZERO,
                        last: Some(ui.ctx().time()),
                    }
                } else {
                    Glide::from(pos2(1., 0.))
                },
                paint: Default::default(),
            });
        }
    });
}

/// Called after drawing a native viewport. Only registered menus and
/// dialogs participate. No layer scan, paint copy or lock without one.
pub fn finish(ctx: &Context) {
    HOT.with_borrow_mut(|hot| {
        if !hot.is_empty() && !ctx.will_discard() {
            let viewport = ctx.viewport_id();
            hot.retain_mut(|row| row.1 != viewport || std::mem::take(&mut row.3));
        }
    });
    WINDOWS.with_borrow_mut(|all| {
        if all.is_empty() || ctx.will_discard() {
            return;
        }
        let viewport = ctx.viewport_id();
        all.retain_mut(|s| {
            if s.viewport != viewport {
                return true;
            }
            let visible = std::mem::take(&mut s.visible);
            if PLAYING.get() || (!visible && !enabled(ctx)) {
                return false;
            }
            let kind = if visible {
                Kind::Appear
            } else {
                Kind::Disappear
            };
            let target = if visible { 1. } else { 0. };
            let alpha = s
                .fade
                .advance(ctx, pos2(target, 0.), kind, 255.)
                .x
                .clamp(0., 1.);
            if !visible && (alpha == 0. || s.paint.is_empty()) {
                return false;
            }
            let save = visible
                && (s.paint.is_empty()
                    || ctx.input(|i| i.pointer.any_released() || !i.keys_down.is_empty()));
            if visible && !save && alpha == 1. {
                return true;
            }
            if visible && s.dialog {
                s.center = ctx
                    .memory(|m| m.area_rect(s.layer.id))
                    .unwrap_or(Rect::ZERO)
                    .center();
            }
            ctx.graphics_mut(|layers| {
                let list = layers.entry(s.layer);
                if !visible {
                    if !list.is_empty() {
                        return;
                    }
                    list.clone_from(&s.paint);
                } else if save {
                    s.paint.clone_from(list);
                }
                if alpha < 1. {
                    let scale = if s.dialog {
                        0.99 + 0.01 * ((alpha - 0.6) / 0.4).max(0.)
                    } else {
                        1.
                    };
                    let transform =
                        egui::emath::TSTransform::new(s.center.to_vec2() * (1. - scale), scale);
                    for i in 0..list.next_idx().0 {
                        list.mutate_shape(egui::layers::ShapeIdx(i), |entry| {
                            if scale != 1. {
                                entry.transform(transform);
                            }
                            if let Shape::Text(text) = &mut entry.shape {
                                text.opacity_factor *= alpha;
                            } else {
                                egui::epaint::shape_transform::adjust_colors(
                                    &mut entry.shape,
                                    move |c| {
                                        if *c != egui::Color32::PLACEHOLDER {
                                            *c = c.gamma_multiply(alpha);
                                        }
                                    },
                                );
                            }
                        });
                    }
                }
            });
            true
        });
    });
}

/// The paint range of a row. Its clip and geometry move together, still
/// clipped to the outside of the list. Widget rectangles stay in the layout.
pub struct PaintStart(usize);

impl PaintStart {
    pub fn here(ui: &Ui) -> Self {
        let layer = ui.layer_id();
        Self(
            ui.ctx()
                .graphics(|g| g.get(layer).map_or(0, |p| p.next_idx().0)),
        )
    }

    pub fn shift(self, ui: &Ui, dy: f32, clip: Rect) {
        let layer = ui.layer_id();
        let delta = egui::vec2(0., dy);
        ui.ctx().graphics_mut(|g| {
            if let Some(list) = g.get_mut(layer) {
                for i in self.0..list.next_idx().0 {
                    list.mutate_shape(egui::layers::ShapeIdx(i), |s| {
                        s.clip_rect = s.clip_rect.translate(delta).intersect(clip);
                        s.shape.translate(delta);
                    });
                }
            }
        });
    }
}

/// Keep the previous height and velocity while a disclosure opens or
/// reverses. The new rows and all following rows share one paint offset.
pub(crate) struct Fold {
    height: Glide,
    target: f32,
    start: Option<(PaintStart, Rect)>,
}

impl Fold {
    pub fn from(height: f32) -> Self {
        Self {
            height: Glide::from(pos2(0., height)),
            target: height,
            start: None,
        }
    }

    pub fn begin(&mut self, ui: &Ui, top: f32) {
        let mut clip = ui.clip_rect();
        clip.min.y = clip.min.y.max(top);
        self.start = Some((PaintStart::here(ui), clip));
    }

    pub fn to(&mut self, h: f32) {
        self.target = h;
    }

    pub fn finish(&mut self, ui: &Ui) -> bool {
        let Some((start, clip)) = self.start.take() else {
            return false;
        };
        let y = self
            .height
            .advance(
                ui.ctx(),
                pos2(0., self.target),
                Kind::Move,
                ui.pixels_per_point(),
            )
            .y;
        if y == self.target {
            return false;
        }
        start.shift(ui, y - self.target, clip);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Color32, RawInput, Sense, vec2};

    fn frame(ctx: &Context, n: u32, mut draw: impl FnMut(&mut Ui)) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(600., 400.))),
            time: Some(n as f64 / 60.),
            predicted_dt: 1. / 60.,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| draw(ui));
        out.textures_delta.clear();
    }

    #[test]
    fn switch_underline_and_policy_change_only_paint() {
        let ctx = Context::default();
        install_policy(|| true);
        let id = Id::new("switch");
        let strip = Id::new("strip");
        let line = Rect::from_min_size(pos2(40., 22.), vec2(50., 1.));
        let next = line.translate(vec2(90., 0.));
        frame(&ctx, 0, |ui| {
            assert_eq!(thumb(ui, id, false, false, 20.), 0.);
            assert_eq!(underline(ui, strip, id, line), line);
        });
        frame(&ctx, 120, |ui| {
            let x = thumb(ui, id, true, true, 20.);
            assert!(x > 0. && x < 20.);
            let ul = underline(ui, strip, id.with(1), next);
            assert!(ul.left() > line.left() && ul.left() < next.left());
        });
        preview(true);
        frame(&ctx, 121, |ui| {
            assert_eq!(thumb(ui, id, true, false, 20.), 20.);
            assert_eq!(underline(ui, strip, id.with(1), next), next);
        });
        preview(false);
        install_policy(|| false);
        frame(&ctx, 122, |ui| {
            assert_eq!(thumb(ui, id, false, true, 20.), 0.)
        });
    }

    #[test]
    fn disclosure_reverses_and_preserves_the_final_click_position() {
        let ctx = Context::default();
        let mut panel = Fold::from(0.);
        let hit = Rect::from_min_size(pos2(50., 150.), vec2(70., 12.));
        let mut first = 0.;
        frame(&ctx, 1, |ui| {
            panel.begin(ui, 40.);
            let r = ui.interact(hit, Id::new("action"), Sense::click());
            ui.painter().rect_filled(hit, 0., Color32::WHITE);
            panel.to(100.);
            assert!(panel.finish(ui));
            assert_eq!(r.rect, hit);
            first = panel.height.shown.y;
            let layer = ui.layer_id();
            ctx.graphics(|g| {
                let shape = g.get(layer).unwrap().all_entries().last().unwrap();
                assert!(shape.clip_rect.top() >= 40.);
                assert!((shape.shape.visual_bounding_rect().top() - (50. + first)).abs() < 0.1);
            });
        });
        frame(&ctx, 2, |ui| {
            panel.begin(ui, 40.);
            panel.to(0.);
            assert!(panel.finish(ui));
            assert!(panel.height.shown.y > first);
        });
        frame(&ctx, 7, |ui| {
            panel.begin(ui, 40.);
            assert!(!panel.finish(ui));
        });
        assert_eq!(panel.height.shown, Pos2::ZERO);
    }

    #[test]
    fn first_menu_frame_is_opaque_and_the_close_does_not_scale() {
        let ctx = crate::testing::ctx_with_fonts();
        install_policy(|| true);
        let id = Id::new("popup");
        let layer = LayerId::new(egui::Order::Foreground, id);
        let style = ctx.global_style();
        let mut widths = Vec::new();
        for n in 0..4 {
            frame(&ctx, n, |ui| {
                if n < 3 {
                    let menu = egui::Popup::new(id, ctx.clone(), pos2(16., 40.), ui.layer_id())
                        .frame(egui::Frame::new().fill(Color32::WHITE));
                    show_menu(menu, |ui| {
                        ui.set_width(120.);
                        let (rect, _) = ui.allocate_exact_size(vec2(120., 24.), Sense::click());
                        ui.painter().text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            "Menu",
                            crate::theme::body(),
                            Color32::BLACK,
                        );
                    });
                    assert!(std::sync::Arc::ptr_eq(&style, &ctx.global_style()));
                }
                finish(&ctx);
                ctx.graphics(|g| {
                    if let Some(list) = g.get(layer) {
                        for shape in list.all_entries() {
                            match &shape.shape {
                                Shape::Rect(r) => {
                                    if n < 3 {
                                        assert_eq!(r.fill.a(), 255);
                                    } else {
                                        assert!((1..255).contains(&r.fill.a()));
                                    }
                                    widths.push((n, r.rect.width()));
                                }
                                Shape::Text(t) if n < 3 => assert_eq!(t.opacity_factor, 1.),
                                _ => {}
                            }
                        }
                    }
                });
            });
        }
        let (last, width) = *widths.last().unwrap();
        assert_eq!(last, 3);
        assert!(widths.len() >= 2 && widths.iter().all(|(_, w)| *w == width));
    }

    #[test]
    fn closing_surface_drops_its_interactions_and_stops_repainting() {
        let ctx = Context::default();
        install_policy(|| true);
        let layer = LayerId::new(egui::Order::Foreground, Id::new("test surface"));
        let rect = Rect::from_min_size(pos2(100., 50.), vec2(80., 24.));
        let paint = |n: u32, visible: bool| {
            let mut shown = None;
            frame(&ctx, n, |ui| {
                if visible {
                    let mut area = ui.new_child(egui::UiBuilder::new().layer_id(layer));
                    dialog(&mut area);
                    let response = area.interact(rect, Id::new("hit"), Sense::click());
                    assert_eq!(response.rect, rect);
                    area.painter().rect_filled(rect, 0., Color32::WHITE);
                }
                finish(&ctx);
                shown = ctx.graphics(|g| {
                    g.get(layer).and_then(|list| {
                        list.all_entries().find_map(|s| match &s.shape {
                            Shape::Rect(r) => Some((r.fill.a(), r.rect.width())),
                            _ => None,
                        })
                    })
                });
            });
            shown
        };
        let (alpha, width) = paint(0, true).unwrap();
        assert_eq!(alpha, 153);
        assert!((width - 79.2).abs() < 0.01);
        assert_eq!(paint(5, true), Some((255, 80.)));
        assert!(paint(6, false).unwrap().0 < 255);
        assert!(paint(12, false).is_none());
        assert!(paint(13, false).is_none());
        assert!(WINDOWS.with_borrow(|w| w.is_empty()));
        assert!(!ctx.has_requested_repaint());
    }
}
