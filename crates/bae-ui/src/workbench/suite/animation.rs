//! Transform only the dock's paint commands. The new panels receive input and
//! lay out at their final size from the start, so the preview never reallocates
//! its render target to animate a resize.
use super::{Navigator, PanelId};
use egui::{Rect, Ui, emath::TSTransform, epaint::ClippedShape, layers::ShapeIdx, vec2};
use std::collections::HashMap;

pub(crate) struct Painted {
    pub panel: PanelId,
    pub rect: Rect,
    pub start: ShapeIdx,
    pub end: ShapeIdx,
}
pub(crate) fn mark(ui: &Ui) -> ShapeIdx {
    ui.ctx()
        .graphics(|g| g.get(ui.layer_id()).map_or(ShapeIdx(0), |l| l.next_idx()))
}

#[derive(Default)]
pub(super) struct Transition {
    workspace: String,
    start: Option<f64>,
    expand: Option<(Rect, bool)>,
    visible: HashMap<PanelId, Rect>,
    from: HashMap<PanelId, Rect>,
    captured: HashMap<PanelId, Vec<ClippedShape>>,
    leaving: HashMap<PanelId, Vec<ClippedShape>>,
}
fn hero(panel: &PanelId) -> bool {
    matches!(
        panel.kind(),
        "composition" | "canvas" | "ps.canvas" | "edit_program"
    )
}
fn edge(r: Rect, area: Rect) -> Rect {
    let moves = [
        vec2(area.left() - r.right(), 0.),
        vec2(area.right() - r.left(), 0.),
        vec2(0., area.top() - r.bottom()),
        vec2(0., area.bottom() - r.top()),
    ];
    r.translate(
        moves
            .into_iter()
            .min_by(|a, b| a.length_sq().total_cmp(&b.length_sq()))
            .unwrap()
            .clamp(vec2(-64., -64.), vec2(64., 64.)),
    )
}
fn spring(time: f32) -> f32 {
    let s = time.clamp(0., 1.) * 7.;
    (1. - (1. + s) * (-s).exp()) / (1. - 8. * (-7f32).exp())
}
fn motion(rect: Rect, from: Rect, remaining: f32, zoom: bool) -> TSTransform {
    let ratio = if zoom {
        (from.width() / rect.width())
            .min(from.height() / rect.height())
            .clamp(0.055, 2.)
    } else {
        1.
    };
    let scaling = 1. + (ratio - 1.) * remaining;
    let translation =
        (from.center() - rect.center()) * remaining + rect.center().to_vec2() * (1. - scaling);
    TSTransform {
        scaling,
        translation,
    }
}

impl Navigator {
    pub(in crate::workbench) fn transitioning(&self, workspace: &str) -> bool {
        let a = &self.animation;
        a.start.is_some() || !a.workspace.is_empty() && a.workspace != workspace
    }

    pub(in crate::workbench) fn animate(
        &mut self,
        ui: &Ui,
        area: Rect,
        workspace: &str,
        frames: &[Painted],
        reduce: bool,
    ) {
        let now = ui.input(|i| i.time);
        let a = &mut self.animation;
        let switched = a.workspace != workspace;
        if switched {
            a.start = (!a.workspace.is_empty()).then_some(now);
            a.workspace = workspace.into();
            a.expand = self.origin.take();
            a.from = std::mem::take(&mut a.visible);
            a.leaving = std::mem::take(&mut a.captured);
            a.leaving
                .retain(|p, _| !frames.iter().any(|f| f.panel == *p));
        }
        let seconds = a.start.map_or(1., |start| (now - start) as f32);
        let moving = seconds < if reduce { 0.1 } else { 0.31 };
        // An input pass supplies a snapshot for the next navigation. No
        // display lists are copied at idle or during ordinary playback.
        let capture = ui.input(|i| {
            i.pointer.any_pressed()
                || i.pointer.any_released()
                || i.raw.events.iter().any(|e| {
                    matches!(
                        e,
                        egui::Event::Key { pressed: true, .. } | egui::Event::ModifiersChanged(_)
                    )
                })
        }) || switched;
        let layer = ui.layer_id();
        let duration = if reduce { 0.10 } else { 0.31 };
        // Clear outgoing chrome before revealing the new tools. Each
        // incoming panel is clipped to its final slot even on interruption.
        let delay = if reduce { 0.04 } else { 0.07 };
        let incoming = spring((seconds - delay) / (duration - delay));
        let outgoing = 1. - spring(seconds / delay);
        let focus = frames.iter().find(|f| hero(&f.panel)).map(|f| f.rect);
        a.visible.clear();
        let prior = a.from.iter().find(|(id, _)| hero(id)).map(|(_, r)| *r);
        ui.ctx().graphics_mut(|g| {
            let Some(list) = g.get_mut(layer) else { return };
            for f in frames {
                let target = f.rect;
                let shared = a.from.get(&f.panel).copied();
                let main = hero(&f.panel);
                let mut visible = target;
                if moving {
                    let remaining = if reduce {
                        0.
                    } else if main {
                        1. - spring(seconds / duration)
                    } else {
                        1. - incoming
                    };
                    let from = if main {
                        if let Some((r, false)) = a.expand {
                            r
                        } else {
                            shared.or(prior).unwrap_or(target)
                        }
                    } else {
                        shared.unwrap_or_else(|| edge(target, area))
                    };
                    let tr = motion(target, from, remaining, main);
                    visible = tr.mul_rect(target);
                    let slot = if main {
                        prior
                            .map_or(target, |old| old.lerp_towards(&target, 1. - remaining))
                            .intersect(area)
                    } else {
                        target.intersect(area)
                    };
                    let opacity = if main || shared.is_some() {
                        1.
                    } else {
                        incoming
                    };
                    for index in f.start.0..f.end.0 {
                        list.mutate_shape(ShapeIdx(index), |item| {
                            item.clip_rect = tr.mul_rect(item.clip_rect).intersect(slot);
                            if opacity <= 0. || !item.clip_rect.is_positive() {
                                item.shape = egui::Shape::Noop;
                                return;
                            }
                            item.shape.transform(tr);
                            if opacity < 1. {
                                egui::epaint::shape_transform::adjust_colors(
                                    &mut item.shape,
                                    move |c| {
                                        if *c != egui::Color32::PLACEHOLDER {
                                            *c = c.gamma_multiply(opacity);
                                        }
                                    },
                                );
                            }
                        });
                    }
                }
                a.visible.insert(f.panel.clone(), visible);
                if capture {
                    let shapes = list
                        .all_entries()
                        .skip(f.start.0)
                        .take(f.end.0.saturating_sub(f.start.0))
                        .cloned()
                        .collect();
                    a.captured.insert(f.panel.clone(), shapes);
                }
            }
        });
        if !moving {
            a.start = None;
            a.leaving.clear();
            return;
        }
        ui.ctx().request_repaint();
        let t = spring(seconds / duration);
        for (panel, shapes) in &a.leaving {
            let Some(rect) = a.from.get(panel).copied() else {
                continue;
            };
            let main = hero(panel);
            let opacity = if main {
                1. - spring(((seconds - delay).max(0.)) / (duration - delay))
            } else {
                outgoing
            };
            if opacity <= 0. {
                continue;
            }
            let dest = if !main || reduce {
                rect
            } else if let Some((r, true)) = a.expand {
                r
            } else {
                focus.unwrap_or(rect)
            };
            let tr = motion(rect, dest, t, main);
            let clip_bounds = if main {
                // The outgoing picture shares the incoming viewer's moving
                // viewport. Keep it off the timeline as the canvas shrinks.
                let slot = rect.lerp_towards(&focus.unwrap_or(rect), t);
                tr.mul_rect(rect).intersect(slot).intersect(area)
            } else {
                rect.intersect(area)
            };
            let mut painter = ui.painter_at(clip_bounds);
            painter.set_opacity(opacity);
            for item in shapes {
                let clip = tr.mul_rect(item.clip_rect).intersect(clip_bounds);
                if clip.is_positive() {
                    let mut shape = item.shape.clone();
                    shape.transform(tr);
                    painter.with_clip_rect(clip).add(shape);
                }
            }
        }
    }
}
