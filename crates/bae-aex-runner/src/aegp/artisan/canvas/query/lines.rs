//! Only the runner invokes the renderer's drawing functions. They are
//! borrowed for one group of overlays, between prepare and unprepare.

use super::{ACTIVE, Bounds, CURRENT, Query, Session, Window, ae, bad, ok, with_query};
use bae_aex_host::canvas::Mark;

type Procs = ae::PR_InteractiveDrawProcs;

pub(super) unsafe extern "C" fn draw_procs(q: Query, table: *mut Procs) -> i32 {
    if ACTIVE.get().kind != ae::PR_QueryType_INTERACTIVE_DRAW_PROCS as _ || table.is_null() {
        return bad();
    }
    with_query(q, |c| {
        if c.window.is_null() || c.scene.view.is_none() {
            return bad();
        }
        // SAFETY: the plug-in supplies its table for this query. The code
        // remains loaded through unprepare. The table itself may be local.
        c.procs = Some(unsafe { table.read_unaligned() });
        ok()
    })
}

pub(super) unsafe extern "C" fn prepare_lines(
    q: Query,
    window: *mut Window,
    viewport: *mut Bounds,
    origin: *mut ae::A_LPoint,
    scale: *mut ae::A_FloatPoint,
) -> i32 {
    if ACTIVE.get().kind != ae::PR_QueryType_PREPARE_FOR_LINE_DRAWING as _
        || window.is_null()
        || viewport.is_null()
        || origin.is_null()
        || scale.is_null()
    {
        return bad();
    }
    with_query(q, |c| {
        let Some(v) = &c.scene.view else { return bad() };
        let Some(rect) = super::super::view_bounds(v) else {
            return bad();
        };
        if c.window.is_null() {
            return bad();
        }
        let [x, y] = v.origin;
        let [sx, sy] = v.scale.map(f32::from_bits);
        // SAFETY: four distinct outputs of this query. None are retained.
        unsafe {
            window.write(c.window);
            viewport.write(rect);
            origin.write(ae::A_LPoint { x, y });
            scale.write(ae::A_FloatPoint {
                x: sx.into(),
                y: sy.into(),
            });
        }
        ok()
    })
}

pub(super) unsafe extern "C" fn unprepare_lines(q: Query, window: *mut Window) -> i32 {
    if ACTIVE.get().kind != ae::PR_QueryType_UNPREPARE_FOR_LINE_DRAWING as _ {
        return bad();
    }
    // SAFETY: identical window slot to the ordinary window query.
    unsafe { super::window_ref(q, window) }
}

impl Session {
    pub(super) fn lines(&self) -> i32 {
        let marks = CURRENT.with_borrow_mut(|state| {
            let view = state.as_mut()?.scene.view.as_mut()?;
            Some(std::mem::take(&mut view.lines))
        });
        let Some(marks) = marks.filter(|v| !v.is_empty()) else {
            return ok();
        };
        let code = self.query(ae::PR_QueryType_INTERACTIVE_DRAW_PROCS as _);
        if code == ae::PF_Err_INVALID_CALLBACK as i32 {
            return ok();
        }
        if code != 0 {
            return code;
        }
        let Some(procs) = CURRENT.with_borrow_mut(|state| state.as_mut()?.procs.take()) else {
            return ok();
        };
        let code = self.query(ae::PR_QueryType_PREPARE_FOR_LINE_DRAWING as _);
        if code == ae::PF_Err_INVALID_CALLBACK as i32 {
            return ok();
        }
        if code != 0 {
            return code;
        }
        // No thread-local borrow is held while calling into the plug-in.
        for mark in marks {
            draw(&procs, mark);
        }
        self.optional(ae::PR_QueryType_UNPREPARE_FOR_LINE_DRAWING as _)
    }
}

fn draw(p: &Procs, mark: Mark) {
    let [left, top, right, bottom] = mark.points.map(|v| f64::from(f32::from_bits(v)));
    let width = f64::from(f32::from_bits(mark.width));
    if ![left, top, right, bottom, width]
        .into_iter()
        .all(f64::is_finite)
    {
        return;
    }
    // SAFETY: these are optional functions from the same live renderer,
    // called on its own thread with call-local colors, bounds and vertices.
    unsafe {
        if let Some(color) = p.fore_color_func {
            let [red, green, blue, alpha] = mark.color.map(|v| f64::from(v) / 255.);
            color(&ae::A_Color {
                red,
                green,
                blue,
                alpha,
            });
        }
        if let Some(size) = p.pen_size_func {
            size(width, width);
        }
        if mark.kind == 0 {
            if let (Some(start), Some(end)) = (p.move_to_func, p.line_to_func) {
                start(left, top);
                end(right, bottom);
            } else if let (Some(start), Some(rel)) = (p.move_to_func, p.line_rel_func) {
                start(left, top);
                rel(right - left, bottom - top);
            } else if let Some(poly) = p.stroke_poly_func {
                let mut points = [
                    ae::A_FloatPoint { x: left, y: top },
                    ae::A_FloatPoint {
                        x: right,
                        y: bottom,
                    },
                ];
                poly(2, points.as_mut_ptr());
            }
        } else if let Some(oval) = match mark.kind {
            1 => p.frame_oval_func,
            2 => p.paint_oval_func,
            _ => None,
        } {
            oval(&ae::A_FloatRect {
                left,
                top,
                right,
                bottom,
            });
        }
    }
}
