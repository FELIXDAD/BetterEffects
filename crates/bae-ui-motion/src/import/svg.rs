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
    let s = s.trim();
    let raw = s.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '%');
    let factor = match &s[raw.len()..] {
        "" | "px" => 1.,
        "%" => 0.01,
        "in" => 96.,
        "cm" => 96. / 2.54,
        "mm" => 96. / 25.4,
        "pt" => 96. / 72.,
        "pc" | "em" => 16.,
        "ex" => 8.,
        _ => return Err(BAD),
    };
    let n = raw.parse::<f64>().map_err(|_| BAD)? * factor;
    if n.abs() > 1e7 || !n.is_finite() {
        return Err(BAD);
    }
    Ok(n)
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
    use vello_cpu::color::{Srgb, parse_color};
    let c = parse_color(v).map_err(|_| BAD)?.to_alpha_color::<Srgb>();
    Ok(c.components.map(|v| v.clamp(0., 1.)))
}

fn reference<'a>(n: Node<'a>) -> Option<&'a str> {
    n.attributes()
        .find(|a| a.name() == "href")?
        .value()
        .strip_prefix('#')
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
    let mut bounds = list(root.attribute("viewBox").unwrap_or("")).unwrap_or_default();
    if root.has_attribute("viewBox") && !matches!(bounds.as_slice(),[_,_,w,h] if *w>0. && *h>0.) {
        skipped.insert("viewBox".into());
        bounds.clear();
    }
    let mut dim = |k: &str, default: f64| {
        root.attribute(k).map_or(default, |v| match number(v) {
            Ok(p) if p > 0. => {
                if v.ends_with('%') {
                    default * p
                } else {
                    p
                }
            }
            _ => {
                skipped.insert(k.to_owned());
                default
            }
        })
    };
    let [x, y, w, h] = match bounds.as_slice() {
        [] => [0., 0., dim("width", 300.), dim("height", 150.)],
        [x, y, w, h] => [*x, *y, *w, *h],
        _ => return Err(BAD),
    };
    let (a, b) = (dim("width", w).max(1.), dim("height", h).max(1.));
    if a.max(b) > 30000. {
        return Err(LARGE);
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
        let special = "pattern mask filter script text animate animateTransform animateMotion";
        if special.split_whitespace().any(|k| k == n.tag_name().name()) {
            r.skip(n.tag_name().name());
        }
        if let Some(id) = n.attribute("id") {
            r.ids.insert(id, n);
        }
        if n.has_tag_name("style") {
            for rule in n.text().unwrap_or("").split_terminator('}') {
                if let Some((selector, body)) = rule.split_once('{') {
                    for k in selector.split(',').map(str::trim) {
                        if k.is_empty() || k.contains([' ', ':', '>', '[']) {
                            r.skip("style");
                        } else {
                            r.css.push((k, body));
                        }
                    }
                }
            }
        }
        for a in n.attributes() {
            if a.name().starts_with("on")
                || matches!(a.name(), "mask" | "filter")
                || a.name() == "href" && !a.value().starts_with('#')
            {
                r.skip(a.name());
            }
        }
    }
    r.css.sort_by_key(|(k, _)| {
        if k.starts_with('#') {
            2
        } else {
            u8::from(k.starts_with('.'))
        }
    });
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
        s.remove("clip-path");
        for a in n.attributes() {
            if "fill stroke fill-opacity stroke-opacity stroke-width stroke-linecap stroke-linejoin opacity color fill-rule stop-color stop-opacity display stroke-dasharray stroke-dashoffset stroke-miterlimit visibility clip-path".split_ascii_whitespace().any(|k|k==a.name()) {
                if a.value()!="inherit"{s.insert(a.name(),a.value());}
            }
        }
        let classes = n.attribute("class").unwrap_or("");
        self.charge(8 + (self.css.len() + 1).saturating_mul(1 + classes.len()))?;
        for body in self
            .css
            .iter()
            .filter(|(k, _)| match k.as_bytes().first() {
                Some(b'.') => classes.split_whitespace().any(|c| c == &k[1..]),
                Some(b'#') => n.attribute("id") == Some(&k[1..]),
                _ => n.tag_name().name() == *k,
            })
            .map(|(_, b)| *b)
            .chain(n.attribute("style"))
        {
            self.budget = self.budget.checked_sub(body.len()).ok_or(LARGE)?;
            for decl in body.split(';') {
                if let Some((key, value)) = decl.split_once(':') {
                    if matches!(key.trim(), "mask" | "filter") {
                        self.skipped.insert(key.trim().to_owned());
                    }
                    let value = value.trim().trim_end_matches("!important").trim();
                    if value == "inherit" {
                        s.remove(key.trim());
                        if let Some(&v) = parent.get(key.trim()) {
                            s.insert(key.trim(), v);
                        }
                    } else {
                        s.insert(key.trim(), value);
                    }
                }
            }
        }
        Ok(s)
    }

    fn gradient(&mut self, g: Node<'a>, bounds: Rect, m: Affine) -> Result<Brush> {
        let mut chain = vec![g];
        while let Some(href) = reference(*chain.last().unwrap()) {
            let Some(&base) = self.ids.get(href) else {
                self.skip("gradient href");
                break;
            };
            if chain.len() == 16 || chain.contains(&base) {
                self.skip("gradient href");
                break;
            }
            chain.push(base);
        }
        let attr = |k: &str| chain.iter().find_map(|n| n.attribute(k));
        if attr("spreadMethod").is_some_and(|s| s != "pad") {
            self.skip("spreadMethod");
        }
        let user = attr("gradientUnits") == Some("userSpaceOnUse");
        let rect = if user {
            self.view
        } else {
            Rect::new(0., 0., 1., 1.)
        };
        let m = if user {
            m
        } else {
            m * Affine::translate(bounds.origin().to_vec2())
                * Affine::scale_non_uniform(bounds.width().max(1e-6), bounds.height().max(1e-6))
        };
        let transform = m * transform(attr("gradientTransform").unwrap_or(""))?;
        if !transform.is_finite() || transform.determinant().abs() < 1e-14 {
            return Err(BAD);
        }
        let at = |key: &str, default: &str, base: f64, size: f64| {
            let v = attr(key).unwrap_or(default);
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
                let dx = x("fx", attr("cx").unwrap_or("50%"))? - cx;
                let dy = y("fy", attr("cy").unwrap_or("50%"))? - cy;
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
        let stops_node = chain
            .iter()
            .find(|n| n.children().any(|s| s.has_tag_name("stop")))
            .ok_or(BAD)?;
        for stop in stops_node.children().filter(|n| n.has_tag_name("stop")) {
            let s = self.style(stop, &Style::new())?;
            let mut color = color(s.get("stop-color").copied().unwrap_or("black"))?;
            color[3] *= number(s.get("stop-opacity").copied().unwrap_or("1"))?.clamp(0., 1.) as f32;
            last = (number(stop.attribute("offset").unwrap_or("0"))? as f32).clamp(last, 1.);
            stops.push(GradientStop {
                offset: last,
                color,
            });
        }
        if let [one] = stops.as_slice() {
            return Ok(Brush::Solid(one.color));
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
        m: Affine,
        parent: &Style<'a>,
        depth: u8,
        out: &mut Vec<AiItem>,
    ) -> Result<()> {
        match self.element(n, m, parent, depth, out) {
            Err(BAD) => {
                self.skip(n.tag_name().name());
                Ok(())
            }
            result => result,
        }
    }
    fn element(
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
        if let Some(clip) = style.get("clip-path").filter(|c| **c != "none") {
            let rect = clip
                .strip_prefix("url(#")
                .and_then(|v| v.strip_suffix(')'))
                .and_then(|id| self.ids.get(id))
                .and_then(|n| n.first_element_child());
            let full = rect.is_some_and(|r| {
                let len = |k: &str| {
                    r.attribute(k)
                        .and_then(|v| number(v).ok())
                        .unwrap_or_default()
                };
                let (x, y) = (len("x"), len("y"));
                r.has_tag_name("rect")
                    && !r.has_attribute("transform")
                    && len("rx") == 0.
                    && len("ry") == 0.
                    && x <= self.view.x0
                    && y <= self.view.y0
                    && x + len("width") >= self.view.x1
                    && y + len("height") >= self.view.y1
            });
            if !full {
                self.skip("clip-path");
            }
        }
        let get = |k: &str, d: &'a str| style.get(k).copied().unwrap_or(d);
        if get("display", "") == "none" || get("visibility", "") == "hidden" {
            return Ok(());
        }
        let num = |key: &str| number(n.attribute(key).unwrap_or("0"));
        let opacity = number(get("opacity", "1"))?.clamp(0., 1.);
        m *= transform(n.attribute("transform").unwrap_or(""))?;
        if !m.is_finite() || m.as_coeffs().iter().any(|c| c.abs() > 1e8) {
            return Err(BAD);
        }
        let name = n.attribute("id").map(|s| s.chars().take(128).collect());
        if matches!(tag, "svg" | "g" | "use" | "symbol" | "switch" | "a") {
            let mut group = AiGroup::new(name);
            group.opacity = opacity;
            if tag == "use" {
                let target = reference(n).and_then(|id| self.ids.get(id)).copied();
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
                    self.gradient(g, bounds, m)
                }
                "currentColor" => color(get("color", "black")).map(Brush::Solid),
                v => color(v).map(Brush::Solid),
            };
            let brush = match brush {
                Err(BAD) => {
                    self.skip(key);
                    continue;
                }
                b => b?,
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
                let scale = m.determinant().abs().sqrt();
                let mut dashes = match get("stroke-dasharray", "none") {
                    "none" => Vec::new(),
                    value => list(value)?,
                };
                if dashes.iter().any(|v| *v < 0.) || dashes.iter().all(|v| *v == 0.) {
                    dashes.clear();
                }
                for d in &mut dashes {
                    *d *= scale;
                }
                if dashes.len() % 2 == 1 {
                    dashes.extend_from_within(..);
                }
                let dash_offset = number(get("stroke-dashoffset", "0"))? * scale;
                let miter_limit = number(get("stroke-miterlimit", "4"))?.max(1.);
                PaintKind::Stroke(StrokeStyle {
                    width,
                    cap,
                    join,
                    dashes,
                    dash_offset,
                    miter_limit,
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
