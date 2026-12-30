//! SVG as editable Illustrator import commands (AE-PRJ-036). No resource loader.
use bae_interop_ai::{
    AiDocument, AiGroup, AiItem, AiLayer, AiPath, Artboard, ImportOptions, plan_import,
};
use bae_ui::{PanelContext, tr};
use bae_vector::{
    Brush, FillRule, Gradient, GradientKind, GradientStop, LineCap, LineJoin, Paint, PaintKind,
    Rgba, StrokeStyle,
};
use kurbo::{Affine, BezPath, Ellipse, Point, Rect, Shape};
use std::collections::{BTreeSet, HashMap};
use std::io::Read;
use std::path::PathBuf;

const LIMIT: usize = 2 << 20;
const LARGE: &str = "SVG is too large or deeply nested.";
const BAD: &str = "Invalid or unsupported SVG.";
const SKIP: &str = "Skipped SVG elements or attributes";
type Result<T> = std::result::Result<T, &'static str>;
type Node<'a> = roxmltree::Node<'a, 'a>;
type Style<'a> = HashMap<&'a str, &'a str>;

pub(super) fn import(cx: &mut PanelContext<'_>, paths: Vec<&PathBuf>) {
    let mut doc = AiDocument {
        name: "SVG".into(),
        ..Default::default()
    };
    let mut messages = Vec::new();
    for path in paths {
        let name = bae_import::file_name(path);
        let mut xml = String::new();
        let mut skipped = BTreeSet::new();
        let read = std::fs::File::open(path)
            .and_then(|f| f.take(LIMIT as u64 + 1).read_to_string(&mut xml));
        match read
            .map_err(|_| BAD)
            .and_then(|_| parse(&xml, &name, &mut skipped))
        {
            Ok(board) => doc.artboards.push(board),
            Err(e) => messages.push(format!("{name} — {}", tr(e))),
        }
        if !skipped.is_empty() {
            messages.push(format!(
                "{name} — {}: {}",
                tr(SKIP),
                skipped.into_iter().collect::<Vec<_>>().join(", ")
            ));
        }
    }
    if !doc.artboards.is_empty() {
        if let [one] = doc.artboards.as_slice() {
            doc.name.clone_from(&one.name);
        }
        let options = ImportOptions {
            artboard_prims: false,
            ..Default::default()
        };
        match plan_import(&doc, cx.stage, &options) {
            Ok(plan) => cx.one_step_named("Import SVG", |cx| {
                for step in plan.batch.commands {
                    cx.invoke_with(&step.command, step.params);
                }
            }),
            Err(_) => messages.push(tr(BAD).to_owned()),
        }
    }
    if !messages.is_empty() {
        crate::dialogs::alert(cx, tr("Import SVG"), messages.join("\n"));
    }
}

fn number(s: &str) -> Result<f64> {
    let s = s.trim().trim_end_matches("px");
    let n = s.trim_end_matches('%').parse::<f64>().map_err(|_| BAD)?;
    if n.abs() > 1e7 || !n.is_finite() {
        return Err(BAD);
    }
    Ok(if s.ends_with('%') { n / 100. } else { n })
}
fn list(s: &str) -> Result<Vec<f64>> {
    s.split(|c: char| c == ',' || c.is_ascii_whitespace())
        .filter(|v| !v.is_empty())
        .map(number)
        .collect()
}
fn transform(s: &str) -> Result<Affine> {
    let mut m = Affine::IDENTITY;
    for part in s.trim().split_terminator(')') {
        let (op, args) = part.split_once('(').ok_or(BAD)?;
        let args = list(args)?;
        m *= match (
            op.trim_matches(|c: char| c.is_whitespace() || c == ','),
            args.as_slice(),
        ) {
            ("matrix", [a, b, c, d, x, y]) => Affine::new([*a, *b, *c, *d, *x, *y]),
            ("translate", [x]) => Affine::translate((*x, 0.)),
            ("translate", [x, y]) => Affine::translate((*x, *y)),
            ("scale", [v]) => Affine::scale(*v),
            ("scale", [x, y]) => Affine::scale_non_uniform(*x, *y),
            ("rotate", [d]) => Affine::rotate(d.to_radians()),
            ("rotate", [d, x, y]) => Affine::rotate_about(d.to_radians(), (*x, *y)),
            ("skewX", [d]) => Affine::skew(d.to_radians().tan(), 0.),
            ("skewY", [d]) => Affine::skew(0., d.to_radians().tan()),
            _ => return Err(BAD),
        };
    }
    Ok(m)
}

fn color(v: &str) -> Result<Rgba> {
    if let Some(s) = v.strip_prefix("rgb(").and_then(|s| s.strip_suffix(')')) {
        let [r, g, b]: [f64; 3] = list(s)?.try_into().map_err(|_| BAD)?;
        let k = if s.contains('%') { 1. } else { 255. };
        return Ok([r / k, g / k, b / k, 1.].map(|n| n.clamp(0., 1.) as f32));
    }
    let hex = match v {
        "black" => "#000",
        "white" => "#fff",
        "red" => "#f00",
        "green" => "#008000",
        "blue" => "#00f",
        "yellow" => "#ff0",
        "transparent" => "#0000",
        _ => v,
    };
    Ok(egui::Color32::from_hex(hex)
        .map_err(|_| BAD)?
        .to_srgba_unmultiplied()
        .map(|n| f32::from(n) / 255.))
}

struct Reader<'a, 'b> {
    ids: HashMap<&'a str, Node<'a>>,
    css: Vec<(&'a str, &'a str)>,
    skipped: &'b mut BTreeSet<String>,
    budget: usize,
    view: Rect,
}

fn parse(xml: &str, name: &str, skipped: &mut BTreeSet<String>) -> Result<Artboard> {
    if xml.len() > LIMIT {
        return Err(LARGE);
    }
    let opts = roxmltree::ParsingOptions {
        nodes_limit: 16384,
        ..Default::default()
    };
    let doc = roxmltree::Document::parse_with_options(xml, opts).map_err(|_| BAD)?;
    let root = doc.root_element();
    if !root.has_tag_name("svg") {
        return Err(BAD);
    }
    let bounds = list(root.attribute("viewBox").unwrap_or(""))?;
    let dim = |k: &str, default| {
        root.attribute(k).map_or(Ok(default), |v| {
            number(v).map(|p| if v.ends_with('%') { default * p } else { p })
        })
    };
    let [x, y, w, h] = match bounds.as_slice() {
        [] => [0., 0., dim("width", 300.)?, dim("height", 150.)?],
        [x, y, w, h] => [*x, *y, *w, *h],
        _ => return Err(BAD),
    };
    let (a, b) = (dim("width", w)?, dim("height", h)?);
    if w <= 0. || h <= 0. || a < 1. || b < 1. || a.max(b) > 30000. {
        return Err(BAD);
    }
    let (sx, sy) = (a / w, b / h);
    let fit = root
        .attribute("preserveAspectRatio")
        .unwrap_or("xMidYMid meet");
    let scale = if fit.ends_with("slice") {
        sx.max(sy)
    } else {
        sx.min(sy)
    };
    let (sx, sy) = if fit == "none" {
        (sx, sy)
    } else {
        (scale, scale)
    };
    let align =
        |lo: &str, hi: &str| (u8::from(!fit.contains(lo)) + u8::from(fit.contains(hi))) as f64 / 2.;
    let dx = (a - w * sx) * align("xMin", "xMax") - x * sx;
    let dy = (b - h * sy) * align("YMin", "YMax") - y * sy;
    let m = Affine::new([sx, 0., 0., sy, dx, dy]);
    let mut r = Reader {
        ids: HashMap::new(),
        css: Vec::new(),
        skipped,
        budget: 100000,
        view: Rect::new(x, y, x + w, y + h),
    };
    for n in doc.descendants().filter(|n| n.is_element()) {
        if n.ancestors().take(50).count() > 49 {
            return Err(LARGE);
        }
        let special =
            "pattern mask filter script text animate animateTransform animateMotion clipPath";
        if special.split_whitespace().any(|k| k == n.tag_name().name()) {
            r.skip(n.tag_name().name());
        }
        if let Some(id) = n.attribute("id") {
            r.ids.insert(id, n);
        }
        if n.has_tag_name("style") {
            for rule in n.text().unwrap_or("").split_terminator('}') {
                if let Some((selector, body)) = rule.split_once('{') {
                    if let Some(class) = selector.trim().strip_prefix('.') {
                        r.css.push((class, body));
                    } else {
                        r.skip("style");
                    }
                }
            }
        }
        for a in n.attributes() {
            if a.name().starts_with("on")
                || matches!(a.name(), "mask" | "filter" | "clip-path")
                || a.name() == "href" && !a.value().starts_with('#')
            {
                r.skip(a.name());
            }
        }
    }
    let mut layer = AiLayer::new(name);
    r.walk(root, m, &Style::new(), 0, &mut layer.items)?;
    if layer.items.is_empty() {
        return Err(BAD);
    }
    let mut board = Artboard::new(name, [a, b]);
    board.layers.push(layer);
    Ok(board)
}
impl<'a> Reader<'a, '_> {
    fn skip(&mut self, tag: &str) {
        self.skipped.insert(tag.chars().take(64).collect());
    }
    fn charge(&mut self, n: usize) -> Result<()> {
        self.budget = self.budget.checked_sub(n).ok_or(LARGE)?;
        Ok(())
    }
    fn style(&mut self, n: Node<'a>, parent: &Style<'a>) -> Result<Style<'a>> {
        let mut s = parent.clone();
        s.remove("opacity");
        for a in n.attributes() {
            if "fill stroke fill-opacity stroke-opacity stroke-width stroke-linecap stroke-linejoin opacity color fill-rule stop-color stop-opacity display".split_ascii_whitespace().any(|k|k==a.name()) {
                s.insert(a.name(),a.value());
            }
        }
        let classes = n.attribute("class").unwrap_or("");
        self.charge(8 + (self.css.len() + 1).saturating_mul(1 + classes.len()))?;
        for body in self
            .css
            .iter()
            .filter(|(k, _)| classes.split_whitespace().any(|c| c == *k))
            .map(|(_, b)| *b)
            .chain(n.attribute("style"))
        {
            self.budget = self.budget.checked_sub(body.len()).ok_or(LARGE)?;
            for decl in body.split(';') {
                if let Some((key, value)) = decl.split_once(':') {
                    if matches!(key.trim(), "mask" | "filter" | "clip-path") {
                        self.skipped.insert(key.trim().to_owned());
                    }
                    s.insert(key.trim(), value.trim());
                }
            }
        }
        Ok(s)
    }

    fn gradient(&mut self, g: Node<'a>, bounds: Rect, m: Affine) -> Result<Brush> {
        let user = g.attribute("gradientUnits") == Some("userSpaceOnUse");
        let rect = if user {
            self.view
        } else {
            Rect::new(0., 0., 1., 1.)
        };
        let m = if user {
            m
        } else {
            m * Affine::translate(bounds.origin().to_vec2())
                * Affine::scale_non_uniform(bounds.width(), bounds.height())
        };
        let transform = m * transform(g.attribute("gradientTransform").unwrap_or(""))?;
        if !transform.is_finite() || transform.determinant().abs() < 1e-14 {
            return Err(BAD);
        }
        let at = |key: &str, default: &str, base: f64, size: f64| {
            let v = g.attribute(key).unwrap_or(default);
            number(v).map(|p| if v.ends_with('%') { base + p * size } else { p })
        };
        let x = |k: &str, d: &str| at(k, d, rect.x0, rect.width());
        let y = |k: &str, d: &str| at(k, d, rect.y0, rect.height());
        let (kind, start, end) = match g.tag_name().name() {
            "linearGradient" => (
                GradientKind::Linear,
                Point::new(x("x1", "0%")?, y("y1", "0%")?),
                Point::new(x("x2", "100%")?, y("y2", "0%")?),
            ),
            "radialGradient" => {
                let (cx, cy) = (x("cx", "50%")?, y("cy", "50%")?);
                let diagonal = rect.width().hypot(rect.height()) / std::f64::consts::SQRT_2;
                let r = at("r", "50%", 0., diagonal)?;
                if r <= 0. {
                    return Err(BAD);
                }
                let dx = x("fx", g.attribute("cx").unwrap_or("50%"))? - cx;
                let dy = y("fy", g.attribute("cy").unwrap_or("50%"))? - cy;
                (
                    GradientKind::Radial {
                        highlight_length: (100. * dx.hypot(dy) / r).min(100.),
                        highlight_angle: dy.atan2(dx).to_degrees(),
                    },
                    Point::new(cx, cy),
                    Point::new(cx + r, cy),
                )
            }
            _ => return Err(BAD),
        };
        let mut stops = Vec::new();
        let mut last = 0f32;
        for stop in g.children().filter(|n| n.has_tag_name("stop")) {
            let s = self.style(stop, &Style::new())?;
            let mut color = color(s.get("stop-color").copied().unwrap_or("black"))?;
            color[3] *= number(s.get("stop-opacity").copied().unwrap_or("1"))?.clamp(0., 1.) as f32;
            last = (number(stop.attribute("offset").unwrap_or("0"))? as f32).clamp(last, 1.);
            stops.push(GradientStop {
                offset: last,
                color,
            });
        }
        if stops.len() < 2 {
            return Err(BAD);
        }
        Ok(Brush::Gradient(Gradient {
            kind,
            start,
            end,
            stops,
            transform,
        }))
    }

    fn walk(
        &mut self,
        n: Node<'a>,
        mut m: Affine,
        parent: &Style<'a>,
        depth: u8,
        out: &mut Vec<AiItem>,
    ) -> Result<()> {
        if depth >= 48 {
            return Err(LARGE);
        }
        self.charge(32 + n.attributes().map(|a| a.value().len() / 8).sum::<usize>())?;
        let tag = n.tag_name().name();
        if matches!(
            tag,
            "style" | "defs" | "title" | "desc" | "metadata" | "linearGradient" | "radialGradient"
        ) {
            return Ok(());
        }
        let style = self.style(n, parent)?;
        let get = |k: &str, d: &'a str| style.get(k).copied().unwrap_or(d);
        if get("display", "") == "none" {
            return Ok(());
        }
        let num = |key: &str| number(n.attribute(key).unwrap_or("0"));
        let opacity = number(get("opacity", "1"))?.clamp(0., 1.);
        m *= transform(n.attribute("transform").unwrap_or(""))?;
        if !m.is_finite() || m.as_coeffs().iter().any(|c| c.abs() > 1e8) {
            return Err(BAD);
        }
        let name = n.attribute("id").map(|s| s.chars().take(128).collect());
        if matches!(tag, "svg" | "g" | "use" | "symbol") {
            let mut group = AiGroup::new(name);
            group.opacity = opacity;
            if tag == "use" {
                let target = n
                    .attributes()
                    .find(|a| a.name() == "href")
                    .and_then(|a| a.value().strip_prefix('#'))
                    .and_then(|id| self.ids.get(id))
                    .copied();
                if let Some(t) = target {
                    self.walk(
                        t,
                        m * Affine::translate((num("x")?, num("y")?)),
                        &style,
                        depth + 1,
                        &mut group.items,
                    )?;
                } else {
                    self.skip("use");
                }
            } else {
                for child in n.children().filter(|c| c.is_element()) {
                    self.walk(child, m, &style, depth + 1, &mut group.items)?;
                }
                group.items.reverse();
            }
            if !group.items.is_empty() {
                out.push(AiItem::Group(group));
            }
            return Ok(());
        }
        let mut p = match tag {
            "path" => {
                let d = n.attribute("d").unwrap_or("");
                self.charge(d.len() / 3)?;
                if d.contains(['A', 'a'])
                    && (d.contains(['e', 'E'])
                        || d.split(|c: char| !c.is_ascii_digit() && c != '.')
                            .any(|v| v.parse::<f64>().is_ok_and(|v| v > 1e7)))
                {
                    return Err(BAD);
                }
                BezPath::from_svg(d).map_err(|_| BAD)?
            }
            "rect" => {
                let (x, y) = (num("x")?, num("y")?);
                Rect::new(x, y, x + num("width")?, y + num("height")?)
                    .to_rounded_rect(num("rx")?.max(num("ry")?))
                    .to_path(0.1)
            }
            "circle" | "ellipse" => {
                let r = if tag == "circle" {
                    (num("r")?, num("r")?)
                } else {
                    (num("rx")?, num("ry")?)
                };
                Ellipse::new((num("cx")?, num("cy")?), r, 0.).to_path(0.1)
            }
            "line" => {
                kurbo::Line::new((num("x1")?, num("y1")?), (num("x2")?, num("y2")?)).to_path(0.1)
            }
            "polyline" | "polygon" => {
                let data = n.attribute("points").ok_or(BAD)?;
                self.charge(data.len() / 3)?;
                if data.contains(['a', 'A']) {
                    return Err(BAD);
                }
                let close = if tag == "polygon" { "Z" } else { "" };
                BezPath::from_svg(&format!("M{data}{close}")).map_err(|_| BAD)?
            }
            other => {
                self.skip(other);
                return Ok(());
            }
        };
        self.charge(p.elements().len())?;
        let bounds = p.bounding_box();
        p.apply_affine(m);
        if !p.is_finite() {
            return Err(BAD);
        }
        let mut path = AiPath::new(bae_vector::path::from_bez_path(&p));
        path.name = name;
        path.opacity = opacity;
        for (key, default, alpha) in [
            ("stroke", "none", "stroke-opacity"),
            ("fill", "black", "fill-opacity"),
        ] {
            let value = get(key, default);
            let brush = match value {
                "none" => continue,
                v if v.starts_with("url(") => {
                    let Some(&g) = v
                        .strip_prefix("url(#")
                        .and_then(|s| s.strip_suffix(')'))
                        .and_then(|id| self.ids.get(id))
                    else {
                        self.skip(key);
                        continue;
                    };
                    if !matches!(g.tag_name().name(), "linearGradient" | "radialGradient") {
                        self.skip(g.tag_name().name());
                        continue;
                    }
                    self.gradient(g, bounds, m)?
                }
                "currentColor" => Brush::Solid(color(get("color", "black"))?),
                v => Brush::Solid(color(v)?),
            };
            let kind = if key == "stroke" {
                let width = number(get("stroke-width", "1"))? * m.determinant().abs().sqrt();
                if width <= 0. {
                    continue;
                }
                let cap = match get("stroke-linecap", "") {
                    "round" => LineCap::Round,
                    "square" => LineCap::Projecting,
                    _ => LineCap::Butt,
                };
                let join = match get("stroke-linejoin", "") {
                    "round" => LineJoin::Round,
                    "bevel" => LineJoin::Bevel,
                    _ => LineJoin::Miter,
                };
                PaintKind::Stroke(StrokeStyle {
                    width,
                    cap,
                    join,
                    ..Default::default()
                })
            } else {
                PaintKind::Fill(if get("fill-rule", "") == "evenodd" {
                    FillRule::EvenOdd
                } else {
                    FillRule::NonZero
                })
            };
            path.paints.push(Paint {
                kind,
                brush,
                opacity: number(get(alpha, "1"))?.clamp(0., 1.),
                blend: Default::default(),
                composite: Default::default(),
            });
        }
        if !path.paints.is_empty() && !path.subpaths.is_empty() {
            out.push(AiItem::Path(path));
        }
        Ok(())
    }
}

#[test]
fn svg_limits_and_references() {
    let bad = |s: &str| parse(s, "test", &mut BTreeSet::new()).is_err();
    assert!(bad("<!DOCTYPE svg [<!ENTITY x 'test'>]><svg>&x;</svg>"));
    assert!(bad("<svg><use id='a' href='#a'/></svg>"));
    assert!(bad(&" ".repeat(LIMIT + 1)));
    let nested = "<g>".repeat(49) + "<rect width='1' height='1'/>" + &"</g>".repeat(49);
    assert!(bad(&format!("<svg>{nested}</svg>")));
    let mut skipped = BTreeSet::new();
    let xml = "<svg viewBox='0 0 20 10' width='40' height='20'><style>.a{fill:url(#l);stroke:url(#r)}</style>
    <defs><linearGradient id='l'><stop/><stop offset='1' stop-color='red'/></linearGradient>
    <radialGradient id='r'><stop/><stop offset='1' stop-color='blue'/></radialGradient>
    <rect id='p' class='a' width='10' height='6'/></defs>
    <use href='#p' x='4'/><text>skip</text><script/><use href='outside.svg#p'/></svg>";
    let board = parse(xml, "test", &mut skipped).unwrap();
    assert_eq!(board.size, [40., 20.]);
    assert!(
        ["text", "script", "href", "use"]
            .iter()
            .all(|t| skipped.contains(*t))
    );
    let doc = AiDocument {
        artboards: vec![board],
        ..Default::default()
    };
    let plan = plan_import(&doc, &bae_model::Stage::new(), &ImportOptions::default()).unwrap();
    assert_eq!(plan.report.paths, 1);
    assert_eq!(plan.report.shape_layers, 1);
}
