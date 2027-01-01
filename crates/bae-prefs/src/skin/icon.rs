//! A deliberately small SVG subset. Never hand a file to a browser or a
//! general-purpose image reader. The checker and the atlas use the same paths.
use kurbo::{BezPath, PathEl, Point, Stroke, StrokeOpts};
use roxmltree::{Document, Node, ParsingOptions};

#[derive(Clone, Debug, PartialEq)]
pub struct SkinIcon {
    pub view: f32,
    pub layers: Vec<IconLayer>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct IconLayer {
    /// None takes the current UI tint.
    pub color: Option<[u8; 3]>,
    /// Little-endian fill commands in the built-in icon grid (32 units/point).
    pub words: Vec<u8>,
}

fn attributes(node: Node<'_, '_>, tag: &str, allowed: &[&str]) -> Result<(), String> {
    const SVG: &str = "http://www.w3.org/2000/svg";
    if node.tag_name().name() != tag
        || node.tag_name().namespace().is_some_and(|s| s != SVG)
        || node
            .namespaces()
            .any(|ns| ns.uri() != SVG || ns.name().is_some())
        || node
            .attributes()
            .any(|a| a.namespace().is_some() || !allowed.contains(&a.name()))
    {
        return Err(format!("expected a plain SVG {tag}"));
    }
    Ok(())
}

fn path(node: Node<'_, '_>, view: f64) -> Result<BezPath, String> {
    let source = node.attribute("d").ok_or("missing path data")?;
    // Bound the input before expansion. Only polynomial curves are allowed.
    if !source.bytes().all(|b| {
        b.is_ascii_whitespace() || b.is_ascii_digit() || b"MmLlHhVvCcSsQqTtZz.,-".contains(&b)
    }) {
        return Err("unsupported path command".into());
    }
    let path = BezPath::from_svg(source).map_err(|_| "invalid path")?;
    let b = path.control_box();
    if path.is_empty()
        || !path.is_finite()
        || path.elements().len() > 1024
        || b.x0 < -view
        || b.x1 > 2. * view
        || b.y0 < -view
        || b.y1 > 2. * view
    {
        return Err("empty, oversized or non-finite path".into());
    }
    Ok(path)
}

fn layer(path: &BezPath, ink: &str, remaining: &mut usize) -> Result<IconLayer, String> {
    let color = match ink {
        "currentColor" => None,
        value => Some(super::color(value).ok_or("invalid path color")?),
    };
    *remaining = remaining
        .checked_sub(path.elements().len())
        .ok_or("too many icon segments")?;
    let mut words = Vec::new();
    let mut command = |op: i16, points: &[Point]| -> Result<(), String> {
        words.extend_from_slice(&op.to_le_bytes());
        for p in points {
            for n in [p.x, p.y] {
                let v = (n * 32.).round();
                if !(f64::from(i16::MIN)..=f64::from(i16::MAX)).contains(&v) {
                    return Err("icon coordinate out of range".into());
                }
                words.extend_from_slice(&(v as i16).to_le_bytes());
            }
        }
        Ok(())
    };
    for &el in path.elements() {
        match el {
            PathEl::MoveTo(p) => command(0, &[p])?,
            PathEl::LineTo(p) => command(1, &[p])?,
            PathEl::QuadTo(a, b) => command(2, &[a, b])?,
            PathEl::CurveTo(a, b, c) => command(3, &[a, b, c])?,
            PathEl::ClosePath => command(4, &[])?,
        }
    }
    Ok(IconLayer { color, words })
}

/// Validate one packaged icon and convert strokes to filled paths once.
pub fn parse_icon(bytes: &[u8]) -> Result<SkinIcon, String> {
    if bytes.len() > 32 * 1024 {
        return Err("icon exceeds 32 KiB".into());
    }
    let text = std::str::from_utf8(bytes).map_err(|_| "icon must be UTF-8")?;
    let doc = Document::parse_with_options(
        text,
        ParsingOptions {
            allow_dtd: false,
            nodes_limit: 128,
            ..Default::default()
        },
    )
    .map_err(|_| "invalid SVG")?;
    if doc
        .descendants()
        .any(|n| n.is_pi() || (n.is_text() && !n.text().unwrap_or("").trim().is_empty()))
    {
        return Err("unexpected text or processing instructions".into());
    }
    let svg = doc.root_element();
    attributes(svg, "svg", &["viewBox"])?;
    let bounds = svg
        .attribute("viewBox")
        .unwrap_or_default()
        .split_ascii_whitespace()
        .map(str::parse::<f64>)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| "invalid viewBox")?;
    let &[x, y, view, height] = bounds.as_slice() else {
        return Err("missing viewBox".into());
    };
    if x != 0. || y != 0. || view != height || !(1.0..=512.0).contains(&view) {
        return Err("viewBox must be square and start at 0 0".into());
    }
    let mut layers = Vec::new();
    let mut remaining = 4096;
    for node in svg.children().filter(Node::is_element) {
        attributes(node, "path", &["d", "fill", "stroke", "stroke-width"])?;
        if node.children().any(|n| n.is_element()) {
            return Err("nested SVG content".into());
        }
        let path = path(node, view)?;
        let fill = node.attribute("fill").unwrap_or("currentColor");
        let stroke = node.attribute("stroke").unwrap_or("none");
        let width = node
            .attribute("stroke-width")
            .unwrap_or("1")
            .parse::<f64>()
            .map_err(|_| "invalid stroke width")?;
        if !(0.01..=view).contains(&width) {
            return Err("stroke width out of range".into());
        }
        if fill != "none" {
            layers.push(layer(&path, fill, &mut remaining)?);
        }
        if stroke != "none" {
            let outline = kurbo::stroke(
                path.iter(),
                &Stroke::new(width),
                &StrokeOpts::default(),
                0.04,
            );
            layers.push(layer(&outline, stroke, &mut remaining)?);
        }
        if layers.len() > 32 {
            return Err("too many icon layers".into());
        }
    }
    if layers.is_empty() {
        return Err("icon has no painted path".into());
    }
    Ok(SkinIcon {
        view: view as f32,
        layers,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_plain_bounded_svg_paths_are_accepted() {
        let read = |s: &str| parse_icon(format!("<svg viewBox='0 0 16 16'>{s}</svg>").as_bytes());
        let icon = read("<path d='M1 1L12 12L3 15Z' stroke='#ff3311'/>").unwrap();
        assert_eq!(icon.layers.len(), 2);
        assert_eq!(icon.layers[0].color, None);
        assert_eq!(icon.layers[1].color, Some([255, 51, 17]));
        for bad in [
            "<path d='M1 1L2 2' onclick='x'/>",
            "<path d='M1 1L2 2' fill='url(#p)'/>",
            "<path d='M1 1L2 2' style='fill:red'/>",
            "<path d='M1 1L2 2'><animate/></path>",
            "<path d='M1 1L999999 2'/>",
            "<path d='M1 1L2 2' stroke-width='nan'/>",
            "<image href='a.png'/>",
            "<script/>",
            "<g/>",
        ] {
            assert!(read(bad).is_err(), "{bad}");
        }
        assert!(parse_icon(&vec![0; 32 * 1024 + 1]).is_err());
    }
}
