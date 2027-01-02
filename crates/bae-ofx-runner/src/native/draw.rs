//! An interact works in canonical, bottom-left coordinates. Project its geometry
//! through the same layer and camera as AE handles, with the inverse for the pen.
use super::*;
use bae_aex_host::ui::{
    Align, DrawCmd, PathEl, Rgba, UiAnswer, UiEvent, UiEventKind, Window,
    projection::{Matrix, affine, inverse, place, then},
};

#[repr(C)]
struct Event {
    panel: u64,
    param: u32,
    kind: u32,
    key: u32,
    mods: u32,
    w: i32,
    h: i32,
    point: [f64; 2],
    pen: [f64; 2],
    pixel: [f64; 2],
    projection: Matrix,
    colours: [Rgba; 7],
    sink: Handle,
}

#[repr(C)]
struct Style {
    color: Rgba,
    width: f32,
    pattern: i32,
}

struct Sink {
    projection: Matrix,
    scale: f32,
    drawing: Vec<DrawCmd>,
}

impl Sink {
    fn draw(&mut self, style: &Style, mode: i32, points: &[[f64; 2]], text: Text) {
        let project = |p| place(p, &self.projection).map(|v| v as f32);
        let color = style.color;
        if !text.is_null() {
            let mut origin = project(points[0]);
            let size = 12.;
            origin[1] += match mode & 28 {
                4 => size,
                20 => 0.4 * size,
                8 => -0.2 * size,
                _ => 0.,
            };
            self.drawing.push(DrawCmd::Text {
                origin,
                text: string(text),
                size,
                color,
                align: match mode & 3 {
                    2 => Align::Right,
                    3 => Align::Center,
                    _ => Align::Left,
                },
                width: None,
                ellipsis: false,
            });
            return;
        }
        let mut path = Vec::new();
        let [x, y] = points[0];
        let [r, b] = points[1];
        match mode {
            0 => {
                for pair in points.chunks_exact(2) {
                    path.push(PathEl::Move(project(pair[0])));
                    path.push(PathEl::Line(project(pair[1])));
                }
            }
            3 => path.extend([
                PathEl::Move(project([x, y])),
                PathEl::Line(project([r, y])),
                PathEl::Line(project([r, b])),
                PathEl::Line(project([x, b])),
                PathEl::Close,
            ]),
            5 => {
                for i in 0..64 {
                    let t = std::f64::consts::TAU * f64::from(i) / 64.;
                    let p = project([
                        (r + x + (r - x) * t.cos()) * 0.5,
                        (b + y + (b - y) * t.sin()) * 0.5,
                    ]);
                    path.push(if i == 0 {
                        PathEl::Move(p)
                    } else {
                        PathEl::Line(p)
                    });
                }
                path.push(PathEl::Close);
            }
            _ => {
                path.push(PathEl::Move(project(points[0])));
                path.extend(points[1..].iter().map(|&p| PathEl::Line(project(p))));
                if mode != 1 {
                    path.push(PathEl::Close);
                }
            }
        }
        if matches!(mode, 3 | 4) {
            self.drawing.push(DrawCmd::Fill {
                path,
                color,
                even_odd: false,
            });
        } else {
            let dashes = match style.pattern {
                1 => vec![1., 2.],
                2 => vec![5., 3.],
                3 => vec![3., 5.],
                4 => vec![1., 2., 5., 2.],
                _ => vec![],
            };
            self.drawing.push(DrawCmd::Stroke {
                path,
                color,
                width: style.width / self.scale,
                dashes,
            });
        }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn ofx_draw(
    sink: *mut Sink,
    style: *const Style,
    mode: i32,
    points: *const [f64; 2],
    n: i32,
    text: Text,
) {
    // SAFETY: DrawSuite validates the point count. Its context borrows this sink
    // and style for the duration of a synchronous, single-threaded Draw action.
    unsafe {
        (*sink).draw(
            &*style,
            mode,
            std::slice::from_raw_parts(points, n as usize),
            text,
        )
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn ofx_overlay(sink: *mut Sink, rgba: *const u8, w: i32, h: i32) {
    let (w, h) = (w as usize, h as usize);
    // SAFETY: the helper just read w*h initialized RGBA8 pixels for this
    // synchronous callback. Only the cropped result survives the call.
    let (sink, pixels) = unsafe { (&mut *sink, std::slice::from_raw_parts(rgba, w * h * 4)) };
    let (mut l, mut b, mut r, mut t) = (w, h, 0, 0);
    for (at, p) in pixels.chunks_exact(4).enumerate() {
        if p[3] != 0 {
            l = l.min(at % w);
            r = r.max(at % w + 1);
            b = b.min(at / w);
            t = t.max(at / w + 1);
        }
    }
    if r <= l {
        return;
    }
    let mut rgba8 = Vec::with_capacity((r - l) * (t - b) * 4);
    for y in (b..t).rev() {
        rgba8.extend_from_slice(&pixels[(y * w + l) * 4..(y * w + r) * 4]);
    }
    for p in rgba8.chunks_exact_mut(4) {
        let a = u16::from(p[3]);
        for v in &mut p[..3] {
            *v = ((u16::from(*v) * a + 127) / 255) as u8;
        }
    }
    sink.drawing.push(DrawCmd::Image {
        origin: [l as f32 / sink.scale, (h - t) as f32 / sink.scale],
        size: [(r - l) as u32, (t - b) as u32],
        rgba8,
        opacity: 1.,
        scale: 1. / sink.scale,
    });
}
unsafe extern "C" {
    fn ofx_interact(module: Handle, id: u64, event: *const Event, flags: *mut u32) -> i32;
}

impl Module {
    pub(super) fn interact(&mut self, id: u64, s: &Sample, e: UiEvent) -> Result<UiAnswer, String> {
        use UiEventKind::*;
        let [left, top, right, bottom] = e.frame.map(f64::from);
        let scale = e.scale.clamp(0.25, 8.);
        let density = f64::from(scale);
        let w = ((right - left) * density).round() as i32;
        let h = ((bottom - top) * density).round() as i32;
        if w < 1 || h < 1 || w > 16384 || h > 16384 {
            return Err("Invalid OpenFX viewport".into());
        }
        let projection = if let Some(over) = e.over {
            let mut m = affine([1. / s.par, 0., 0., -1., 0., f64::from(s.height)]);
            if over.window != Window::Layer {
                m = then(&m, &over.to_comp);
            }
            then(&m, &affine(over.to_frame))
        } else {
            affine([1. / density, 0., 0., -1. / density, left, bottom])
        };
        let unproject = inverse(&projection);
        let [x, y] = e.point.map(f64::from);
        let pen = place([x, y], &unproject);
        let pixel = [[x + 1. / density, y], [x, y + 1. / density]].map(|at| {
            let p = place(at, &unproject);
            (p[0] - pen[0]).hypot(p[1] - pen[1])
        });
        if !pixel.iter().chain(&pen).all(|v| v.is_finite()) {
            return Err("Unprojectable OpenFX handle".into());
        }
        let mut sink = Sink {
            projection,
            scale,
            drawing: Vec::new(),
        };
        let ui = e.interface;
        let mods = e.modifiers;
        let event = Event {
            panel: e.panel,
            param: e.param,
            kind: match e.kind {
                Draw => 0,
                Hover => 1,
                Click => 2,
                Drag { last: false } => 3,
                Drag { last: true } => 4,
                Key(_) => 5,
                Active(true) => 6,
                Active(false) | Left => 7,
                Idle => 8,
            },
            key: if let Key(k) = e.kind { k } else { 0 },
            mods: u32::from(mods.shift)
                | u32::from(mods.command) << 1
                | u32::from(mods.option) << 2
                | u32::from(mods.control) << 3,
            w,
            h,
            point: [(x - left) * density, (bottom - y) * density],
            pen,
            pixel,
            projection: then(
                &projection,
                &affine([density, 0., 0., -density, -left * density, bottom * density]),
            ),
            colours: [
                ui.panel, ui.accent, ui.accent, ui.text, ui.text, ui.field, ui.text,
            ]
            .map(|rgb| {
                let [r, g, b] = rgb.map(|c| f32::from(c) / 255.);
                [r, g, b, 1.]
            }),
            sink: ptr::from_mut(&mut sink).cast(),
        };
        let mut flags = 0;
        // SAFETY: prepare created this instance. All action arguments are stack
        // borrows, invalidated on return, and only the helper retains plug-in data.
        check(unsafe { ofx_interact(self.handle, id, &event, &mut flags) })?;
        Ok(UiAnswer {
            drawing: sink.drawing,
            on: flags & 1 != 0,
            handled: flags & 1 != 0,
            drag: flags & 1 != 0 && e.kind.is_press() && e.kind != (Drag { last: true }),
            same: flags & 2 != 0,
            never: flags & 4 != 0,
            ..Default::default()
        })
    }
}
