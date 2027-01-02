//! The photo workspace keeps tool and dock widths in logical points while the
//! canvas fills the window. Only a dock with those panels is adjusted.
use crate::dock::{Axis, Frame, Node, PanelHost, PanelId};
use crate::{
    icons::{self, Icon},
    theme::metrics,
};
use egui::{Align2, Color32 as C, Context, FontId, Id, Rect, Sense, Stroke, Ui, pos2, vec2};

pub const PANEL: C = C::from_gray(79);
pub const BAR: C = C::from_gray(67);
const COLLAPSE: &str = "photo.right.collapse";
const TOOLS: &str = "photo.tools.columns";

fn measured(key: &str, fallback: f32) -> f32 {
    super::input::profile(3)
        .measured(key)
        .map(|x| x as f32)
        .unwrap_or(fallback)
}

fn flag(ctx: &Context, key: &str) -> bool {
    ctx.data(|d| d.get_temp(Id::new(key))).unwrap_or(false)
}

fn toggle(ctx: &Context, key: &str, value: bool) {
    ctx.data_mut(|d| d.insert_temp(Id::new(key), value));
    ctx.request_repaint();
}

pub fn prepare(ctx: &Context, root: &mut Node) {
    // Migrate only the old built-in options row, retaining customized tabs.
    if let Node::Split {
        axis: Axis::Column,
        children,
        ..
    } = root
        && children.len() == 2
        && matches!(&children[0],Node::Frame(f) if f.tabs.len()==1 && has(f,"ps.options"))
        && matches!(
            &children[1],
            Node::Split {
                axis: Axis::Row,
                ..
            }
        )
    {
        *root = children.remove(1);
    }
    let Node::Split {
        axis: Axis::Row,
        children,
        sizes,
    } = root
    else {
        return;
    };
    if sizes.len() != children.len() {
        return;
    }
    let Some(tools) = children
        .iter()
        .position(|c| matches!(c,Node::Frame(f) if has(f,"ps.tools")))
    else {
        return;
    };
    let Some(canvas) = children
        .iter()
        .position(|c| matches!(c,Node::Frame(f) if has(f,"ps.canvas")))
    else {
        return;
    };
    if children.len() == 3
        && canvas == 1
        && tools == 0
        && matches!(&children[2],Node::Split{children,..} if children.iter().any(|c|matches!(c,Node::Frame(f) if has(f,"ps.color"))))
    {
        children.insert(2, Node::tabs(&["ps.rail"]));
        sizes.insert(2, 36.);
    }
    let gap = metrics::PANEL_GAP;
    let double = flag(ctx, TOOLS);
    let needed = if double {
        measured("toolbar_double", 73.33)
    } else {
        measured("toolbar_width", 40.)
    };
    sizes[tools] = needed - gap;
    if let Some(i) = children
        .iter()
        .position(|n| matches!(n,Node::Frame(f) if has(f,"ps.rail")))
        && i + 1 < sizes.len()
    {
        // Upgrade precisely the previous built-in split, leaving hand-sized docks alone.
        if let Node::Split {
            axis: Axis::Column,
            sizes: heights,
            children: groups,
        } = &mut children[i + 1]
            && heights.as_slice() == [304., 302., 328.]
            && groups.len() == 3
            && groups
                .iter()
                .zip(["ps.color", "ps.properties", "ps.layers"])
                .all(|(g, id)| matches!(g,Node::Frame(f) if has(f,id)))
        {
            heights.copy_from_slice(&[309., 313., 312.]);
        }
        let rail = sizes[i];
        let w = &mut sizes[i + 1];
        let saved = Id::new("photo.dock.previous");
        if flag(ctx, COLLAPSE) {
            if *w > 110. {
                ctx.data_mut(|d| d.insert_temp(saved, *w));
            }
            *w = measured("dock_collapsed", 116.67) - rail - gap;
        } else if *w < 110. {
            *w = ctx.data_mut(|d| d.remove_temp(saved)).unwrap_or(323.);
        }
    }
}

fn has(frame: &Frame, id: &str) -> bool {
    frame.tabs.iter().any(|t| t.kind() == id)
}

fn handle(ui: &Ui, r: Rect, key: &str, at_right: bool) {
    let on = flag(ui.ctx(), key);
    ui.painter().rect_filled(r, 0., BAR);
    let center = pos2(
        if at_right {
            r.right() - 11.
        } else {
            r.left() + 10.
        },
        r.center().y,
    );
    let hit = ui.interact(
        Rect::from_center_size(center, vec2(20., r.height())),
        ui.id().with(key),
        Sense::click(),
    );
    let sign = if on { -1. } else { 1. };
    for off in [-2., 2.] {
        let p = center + vec2(off, 0.);
        let color = if hit.hovered() {
            C::WHITE
        } else {
            C::from_gray(192)
        };
        ui.painter().line_segment(
            [p - vec2(sign * 2., 2.5), p + vec2(sign, 0.)],
            Stroke::new(1., color),
        );
        ui.painter().line_segment(
            [p - vec2(sign * 2., -2.5), p + vec2(sign, 0.)],
            Stroke::new(1., color),
        );
    }
    let action = if at_right {
        "dock_collapse"
    } else {
        "tool_columns"
    };
    if hit.clicked() && super::input::profile(3).gesture(action, "click") {
        toggle(ui.ctx(), key, !on);
    }
}

pub fn grip(ui: &Ui, r: Rect, id: &str) -> Rect {
    let (top, rest) = r.split_top_bottom_at_y(r.top() + measured("tool_top", 17.33) - 1.);
    if id == "ps.tools" {
        handle(ui, top, TOOLS, false);
    } else {
        ui.painter().rect_filled(top, 0., BAR);
    }
    rest
}

/// On a narrow dock display the original panel group's icons and short names.
/// Clicking a name opens its original tab; no document or panel is recreated.
pub fn right(
    ui: &Ui,
    mut rect: Rect,
    frame: &Frame,
    host: &mut impl PanelHost,
) -> (Rect, Option<PanelId>, bool) {
    let colors = has(frame, "ps.color");
    if !colors && !has(frame, "ps.properties") && !has(frame, "ps.layers") {
        return (rect, None, false);
    }
    if colors {
        let (header, rest) = rect.split_top_bottom_at_y(rect.top() + 16.);
        handle(ui, header, COLLAPSE, true);
        rect = rest;
    }
    if !flag(ui.ctx(), COLLAPSE) {
        return (rect, None, false);
    }
    let mut selected = None;
    for (i, panel) in frame.tabs.iter().enumerate() {
        let r = Rect::from_min_size(
            rect.min + vec2(0., 2. + i as f32 * 28.),
            vec2(rect.width(), 27.),
        );
        if r.bottom() > rect.bottom() {
            break;
        }
        let resp = ui.interact(r, ui.id().with(("photo.tab", panel)), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(r, 2., C::from_gray(96));
        }
        let icon = if colors {
            Icon::ColorFill
        } else if has(frame, "ps.properties") {
            Icon::Adjustment
        } else {
            Icon::Eye
        };
        let ink = C::from_gray(225);
        icons::paint(
            ui.painter(),
            Rect::from_center_size(r.left_center() + vec2(11., 0.), vec2(15., 15.)),
            icon,
            ink,
        );
        let title = host.tab(panel).title;
        ui.painter().with_clip_rect(r).text(
            r.left_center() + vec2(22., 0.),
            Align2::LEFT_CENTER,
            title,
            FontId::proportional(11.),
            ink,
        );
        if resp.clicked() {
            selected = Some(panel.clone());
            toggle(ui.ctx(), COLLAPSE, false);
        }
    }
    (rect, selected, true)
}
