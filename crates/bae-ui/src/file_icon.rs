//! Local-only source icons. Content, paths and artwork never enter the OS query.
//! The stage stores file-format provenance, not graphics or cache keys.
use crate::{suite, tr};
use bae_model::{PrimPath, PrimType, Stage, Value};
use egui::{
    Align2, Color32 as C, Context, FontId, Id, Painter, Rect, Shape, Stroke, TextureHandle, pos2,
    vec2,
};
use std::sync::{
    LazyLock,
    mpsc::{self, Sender},
};

const FOREIGN: &[(&str, &str, [u8; 3])] = &[
    ("PSD", "Photoshop", [60, 163, 202]),
    ("PSB", "Photoshop", [93, 186, 223]),
    ("AI", "Illustrator", [246, 161, 78]),
    ("EPS", "Illustrator", [245, 178, 98]),
    ("AEP", "After Effects", [163, 148, 229]),
    ("AEPX", "After Effects", [165, 167, 240]),
    ("PRPROJ", "Premiere Pro", [196, 132, 195]),
    ("BLEND", "Blender", [243, 128, 65]),
    ("DRP", "DaVinci Resolve", [94, 196, 157]),
    ("DRT", "DaVinci Resolve", [116, 192, 185]),
    ("C4D", "Cinema 4D", [134, 164, 235]),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Foreign(usize),
    Own(usize),
}

type Lookup = (Context, Id, &'static str, usize);
static LOOKUPS: LazyLock<Option<Sender<Lookup>>> = LazyLock::new(|| {
    let (tx, rx) = mpsc::channel::<Lookup>();
    std::thread::Builder::new()
        .name("file-icons".into())
        .spawn(move || {
            for (ctx, id, ext, side) in rx {
                let handle = bae_platform::file_icon::lookup(&ext.to_ascii_lowercase(), side).map(
                    |bitmap| {
                        let color =
                            egui::ColorImage::from_rgba_premultiplied([side; 2], &bitmap.pixels);
                        ctx.load_texture(
                            format!("file-icon-{ext}-{side}"),
                            color,
                            egui::TextureOptions::LINEAR,
                        )
                    },
                );
                ctx.data_mut(|d| d.insert_temp(id, handle));
                ctx.request_repaint();
            }
        })
        .ok()
        .map(|_| tx)
});

fn cached(ctx: &Context, ext: &'static str, side: usize) -> Option<TextureHandle> {
    let id = Id::new(("file-icon", ext, side));
    // The pending value also represents a failed lookup. Do not retry on each row.
    let entry = ctx.data_mut(|d| {
        let old = d.get_temp::<Option<TextureHandle>>(id);
        if old.is_none() {
            d.insert_temp(id, None::<TextureHandle>);
        }
        old
    });
    if entry.is_none()
        && let Some(tx) = LOOKUPS.as_ref()
    {
        let _ = tx.send((ctx.clone(), id, ext, side));
    }
    entry.flatten()
}

fn extension(ext: &str) -> Option<Source> {
    FOREIGN
        .iter()
        .position(|(id, _, _)| ext.eq_ignore_ascii_case(id))
        .map(Source::Foreign)
        .or_else(|| {
            suite::FACES
                .iter()
                .position(|(_, _, id)| ext.eq_ignore_ascii_case(id))
                .map(Source::Own)
        })
}

pub fn for_name(name: &str) -> Option<Source> {
    extension(name.rsplit_once('.')?.1)
}

/// Resolve a source reference without scanning the project or opening files.
/// The cap also covers cyclic user references. Ordinary media keep their own icons.
pub fn source(stage: &Stage, path: &PrimPath) -> Option<Source> {
    let mut at = path.clone();
    let mut own = None;
    for _ in 0..8 {
        let Some(v) = stage.prim(&at) else { break };
        let text = |key: &str| v.value(key).and_then(Value::as_str);
        if let Some(icon) = text("source:format").and_then(extension) {
            return Some(icon);
        }
        if let Some(icon) = text("file:original")
            .or_else(|| text("file:relative"))
            .and_then(for_name)
        {
            return Some(icon);
        }
        if v.is_a(&PrimType::ASSET) {
            if text("kind") == Some("model") {
                return text("name").and_then(for_name).or(Some(Source::Own(5)));
            }
            return None;
        }
        if let Some(next) = v.value("source").and_then(Value::as_prim_ref) {
            at = next.clone();
            continue;
        }
        if v.is_a(&PrimType::PHOTO) && v.value("psd:of").is_some() {
            return extension("psd");
        }
        let art = bae_model::document::is_art(&v);
        if v.value("ai:of").is_some() || v.value("ai:artboard").is_some() {
            if !art {
                return extension("ai");
            }
            // Old imports only have object ids. Prefer the actual file format
            // on the enclosing document (e.g. EPS) when available.
            own = extension("ai");
        }
        if v.is_a(&PrimType::DRAWING) {
            return own.or(Some(Source::Own(1)));
        }
        if v.is_a(&PrimType::PHOTO) {
            return Some(Source::Own(3));
        }
        if v.is_a(&PrimType::SEQUENCE) {
            return Some(Source::Own(2));
        }
        if v.is_a(&PrimType::COMP) {
            if let Some(layer) = v.value("preview:subject").and_then(Value::as_prim_ref) {
                at = layer.clone();
                continue;
            }
            return Some(Source::Own(0));
        }
        if v.is_a(&PrimType::LAYER) {
            return match text("kind") {
                Some("mesh" | "camera" | "light") => Some(Source::Own(5)),
                _ => Some(Source::Own(0)),
            };
        }
        if art {
            own.get_or_insert(Source::Own(1));
        } else if v.is_a(&PrimType::PHOTO_LAYER) {
            own = Some(Source::Own(3));
        } else if own.is_none() {
            return None;
        }
        let Some(parent) = at.parent() else {
            break;
        };
        at = parent;
    }
    own
}

pub fn paint(p: &Painter, stage: &Stage, path: &PrimPath, at: Rect) -> bool {
    if !at.intersects(p.clip_rect()) {
        return true;
    }
    source(stage, path).is_some_and(|s| {
        s.paint(p, at);
        true
    })
}

impl Source {
    pub fn paint(self, p: &Painter, at: Rect) {
        let size = at.width().min(at.height());
        let ctx = p.ctx();
        let name = match self {
            Source::Own(n) => {
                let Some((_, name, _)) = suite::FACES.get(n) else {
                    return;
                };
                suite::face_icon(p, n, at.center(), size / 16., crate::theme::color::ICON);
                *name
            }
            Source::Foreign(n) => {
                let Some(&(ext, name, rgb)) = FOREIGN.get(n) else {
                    return;
                };
                let side = if size * ctx.pixels_per_point() > 16. {
                    32
                } else {
                    16
                };
                if let Some(texture) = cached(ctx, ext, side) {
                    let rect = Rect::from_center_size(at.center(), vec2(size, size));
                    p.image(
                        texture.id(),
                        rect,
                        Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                        C::WHITE,
                    );
                } else {
                    page(p, at, ext, rgb);
                }
                name
            }
        };
        if let Some(point) = ctx
            .pointer_hover_pos()
            .filter(|pos| at.contains(*pos) && p.clip_rect().contains(*pos))
            && ctx.layer_id_at(point) == Some(p.layer_id())
            && !ctx.input(|i| i.pointer.any_down())
        {
            static REGISTER: std::sync::Once = std::sync::Once::new();
            REGISTER
                .call_once(|| crate::i18n::register(&[("From a {name} file", "来自 {name} 文件")]));
            egui::Tooltip::always_open(
                ctx.clone(),
                p.layer_id(),
                Id::new(("source-format", name)),
                at,
            )
            .show(|ui| {
                ui.label(tr("From a {name} file").replace("{name}", name));
            });
        }
    }
}

fn page(p: &Painter, at: Rect, ext: &str, [r, g, b]: [u8; 3]) {
    let c = at.center();
    let scale = at.width().min(at.height()) / 16.;
    let pt = |x, y| c + vec2(x, y) * scale;
    let ink = C::from_rgb(27, 30, 39);
    let fill = C::from_rgb(r, g, b);
    let edge = Stroke::new(0.7 * scale, ink);
    p.add(Shape::convex_polygon(
        vec![
            pt(-6., -7.5),
            pt(2., -7.5),
            pt(6., -3.5),
            pt(6., 7.5),
            pt(-6., 7.5),
        ],
        fill,
        edge,
    ));
    p.add(Shape::line(
        vec![pt(2., -7.), pt(2., -3.5), pt(5.5, -3.5)],
        edge,
    ));
    let label = |s: &str, y: f32, h: f32| {
        p.text(
            pt(0., y),
            Align2::CENTER_CENTER,
            s,
            FontId::proportional(h * scale),
            ink,
        );
    };
    if ext.len() > 3 {
        let (a, b) = ext.split_at(3);
        label(a, -1., 5.8);
        label(b, 4., 5.8);
    } else {
        label(ext, 2., if ext.len() == 2 { 8. } else { 6.3 });
    }
}
