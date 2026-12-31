//! A primary-button edit belongs to its source viewport. Only its guide
//! crosses windows, in the same desktop coordinates as a dragged panel.
use super::native_drag::{ScreenPointer, point_on_desktop};
use egui::{Context, Id, Pos2, Rect, Stroke, ViewportId, epaint::ClippedShape};

fn id() -> Id {
    Id::new("bae.drag-gesture")
}

/// Request one physical button sample for the next frame.
pub fn watch(ctx: &Context) {
    ctx.data_mut(|d| d.insert_temp(id(), true));
}

/// The shell consumes this before routing a drop to another window.
pub fn watching(ctx: &Context) -> bool {
    ctx.data_mut(|d| d.remove_temp::<bool>(id()))
        .unwrap_or_default()
}

/// A real button-up clears the shell's capture before this sample. An
/// unreported release must not be forwarded to another window as a drop.
pub fn sample(ctx: &Context, pointer: Option<ScreenPointer>, captured: bool) -> bool {
    let lost = captured && pointer.is_some_and(|p| !p.down);
    ctx.data_mut(|d| {
        d.insert_temp(id(), pointer);
        d.insert_temp(id().with("lost"), lost);
    });
    if lost {
        watch(ctx);
        egui::DragAndDrop::clear_payload(ctx);
    }
    lost
}

/// Check before computing a preview or turning it into a command.
pub fn interrupted(ctx: &Context) -> bool {
    let cancel = ctx.input(|i| {
        !i.focused
            || i.events
                .iter()
                .any(|e| matches!(e, egui::Event::WindowFocused(false)))
            || (!i.pointer.primary_down() && !i.pointer.primary_released())
    }) || ctx.data(|d| d.get_temp::<bool>(id().with("lost")).unwrap_or_default());
    if cancel {
        ctx.stop_dragging();
        egui::DragAndDrop::clear_payload(ctx);
    }
    cancel
}

#[derive(Clone, Copy)]
pub struct Guide {
    points: [Pos2; 2],
    stroke: Stroke,
}

fn origin(ctx: &Context, window: ViewportId) -> Pos2 {
    ctx.input_for(window, |i| {
        i.viewport().inner_rect.map_or(Pos2::ZERO, |r| r.min)
    })
}

/// In a single viewport the debug layer is above popups. For native
/// windows the shell appends the guide after every pass has finished.
pub fn guide(ctx: &Context, from: Pos2, to: Option<Pos2>, stroke: Stroke) {
    if ctx.embed_viewports() {
        if let Some(to) = to {
            ctx.debug_painter().line_segment([from, to], stroke);
        }
        return;
    }
    ctx.request_repaint();
    let source = ctx.viewport_id();
    let corner = origin(ctx, source);
    let scale = point_on_desktop(ctx, source);
    let desktop = |p: Pos2| corner + p.to_vec2() * scale;
    ctx.data_mut(|d| {
        let pointer = d.get_temp::<Option<ScreenPointer>>(id()).flatten();
        if let Some(to) = pointer.map(|p| p.pos).or_else(|| to.map(desktop)) {
            d.insert_temp(
                id(),
                Guide {
                    points: [desktop(from), to],
                    stroke,
                },
            );
        }
    });
}

impl Guide {
    pub fn take(ctx: &Context) -> Option<Self> {
        ctx.data_mut(|d| {
            d.remove::<Option<ScreenPointer>>(id());
            let guide = d.get_temp(id());
            d.remove::<Self>(id());
            guide
        })
    }

    fn local(self, corner: Pos2, scale: f32) -> [Pos2; 2] {
        self.points.map(|p| ((p - corner) / scale).to_pos2())
    }

    pub fn append(self, ctx: &Context, window: ViewportId, shapes: &mut Vec<ClippedShape>) {
        let points = self.local(origin(ctx, window), point_on_desktop(ctx, window));
        let clip_rect = ctx.input_for(window, |i| i.viewport_rect());
        if clip_rect.intersects(Rect::from_two_pos(points[0], points[1]).expand(self.stroke.width))
        {
            shapes.push(ClippedShape {
                clip_rect,
                shape: egui::Shape::line_segment(points, self.stroke),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn whip_desktop_guide_crosses_mixed_dpi_viewports() {
        let guide = Guide {
            points: [pos2(-90., 90.), pos2(150., 150.)],
            stroke: Stroke::NONE,
        };
        assert_eq!(
            guide.local(pos2(-180., 0.), 1.5),
            [pos2(60., 60.), pos2(220., 100.)]
        );
        assert_eq!(
            guide.local(Pos2::ZERO, 1.25),
            [pos2(-72., 72.), pos2(120., 120.)]
        );
    }

    #[test]
    fn whip_missing_release_cancels_before_other_windows_can_drop() {
        let ctx = Context::default();
        egui::DragAndDrop::set_payload(&ctx, 1u8);
        let up = Some(ScreenPointer {
            pos: Pos2::ZERO,
            down: false,
        });
        assert!(!sample(&ctx, up, false));
        assert!(egui::DragAndDrop::has_any_payload(&ctx));
        assert!(sample(&ctx, up, true));
        assert!(!egui::DragAndDrop::has_any_payload(&ctx));
    }
}
