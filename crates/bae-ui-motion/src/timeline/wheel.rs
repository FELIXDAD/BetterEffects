//! Route timeline zoom before egui turns a wheel notch into several frames of scroll.
use egui::{Context, Event, Id, LayerId, MouseWheelUnit, RawInput, Rect, Ui, ViewportId};

struct Target {
    viewport: ViewportId,
    panel: Id,
    layer: LayerId,
    rect: Rect,
    notches: f32,
    scroll: bae_ui::wheel::ScrollGesture,
    pass: u64,
}

#[derive(Default)]
struct ZoomWheel {
    targets: Vec<Target>,
}

impl egui::Plugin for ZoomWheel {
    fn debug_name(&self) -> &'static str {
        "timeline zoom wheel"
    }

    fn input_hook(&mut self, ctx: &Context, input: &mut RawInput) {
        let mut pointer = ctx.input_for(input.viewport_id, |i| i.pointer.hover_pos());
        for event in &mut input.events {
            match event {
                Event::PointerMoved(pos) | Event::PointerButton { pos, .. } => pointer = Some(*pos),
                Event::PointerGone => pointer = None,
                Event::MouseWheel {
                    modifiers,
                    unit,
                    delta,
                    phase,
                } if modifiers.alt && delta.y != 0.
                    || cfg!(target_os = "macos") && *unit == MouseWheelUnit::Point =>
                {
                    let Some(pos) = pointer else { continue };
                    let Some(target) = self.targets.iter_mut().rev().find(|t| {
                        t.viewport == input.viewport_id
                            && t.rect.contains(pos)
                            && ctx.layer_id_at(pos) == Some(t.layer)
                    }) else {
                        continue;
                    };
                    let now = input
                        .time
                        .unwrap_or_else(|| ctx.input_for(input.viewport_id, |i| i.time));
                    let steps = target.scroll.notches(*unit, delta.y, *phase, now);
                    if !modifiers.alt || delta.y == 0. {
                        continue;
                    }
                    target.notches += steps;
                    // Stop any previous plain-wheel momentum when switching to zoom.
                    // The next unmodified notch starts a fresh scroll immediately.
                    *delta = egui::Vec2::ZERO;
                    *phase = egui::TouchPhase::Cancel;
                }
                _ => {}
            }
        }
    }

    fn on_end_pass(&mut self, ui: &mut Ui) {
        // Only panels drawn this pass can receive a wheel on the next one.
        let pass = ui.ctx().cumulative_pass_nr();
        let viewport = ui.ctx().viewport_id();
        self.targets
            .retain(|t| t.viewport != viewport || t.pass == pass);
    }
}

pub(super) fn zoom_notches(ui: &Ui, rect: Rect) -> f32 {
    let ctx = ui.ctx();
    let viewport = ctx.viewport_id();
    let panel = ui.make_persistent_id(("timeline_zoom_wheel", viewport));
    let pass = ctx.cumulative_pass_nr();
    let rect = ui.clip_rect().intersect(rect);
    let layer = ui.layer_id();
    let plugin = ctx.plugin_or_default::<ZoomWheel>();
    let mut wheel = plugin.lock();
    if let Some(target) = wheel.targets.iter_mut().find(|t| t.panel == panel) {
        target.pass = pass;
        target.rect = rect;
        target.layer = layer;
        std::mem::take(&mut target.notches)
    } else {
        wheel.targets.push(Target {
            viewport,
            panel,
            layer,
            rect,
            pass,
            notches: 0.0,
            scroll: Default::default(),
        });
        0.0
    }
}
