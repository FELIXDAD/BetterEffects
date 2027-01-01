//! Layered AEP footage whose source is generated from a PSD descriptor.
use crate::{
    format::{LayerRecord, VersionedDescriptor, descriptor::Value as D},
    styles::{gradient_colors, number, obj, rgb},
};
use bae_model::{gradient::GradientColors, psd::PixelMask};

pub(super) enum Generated {
    Flat([f32; 4]),
    Linear {
        stops: GradientColors,
        direction: [f64; 2],
        offset: f64,
        smoothness: f64,
    },
}

impl Generated {
    // Vector stroke content prefixes its descriptor with the fill key.
    // Prefer a standalone fill when both representations are present.
    fn solid_data(layer: &LayerRecord) -> Option<&[u8]> {
        let mut wrapped = None;
        let mut style = None;
        for block in &layer.blocks {
            match &block.key {
                b"SoCo" => return Some(&block.data),
                b"vscg" if wrapped.is_none() => wrapped = block.data.strip_prefix(b"SoCo"),
                b"vstk" if style.is_none() => style = Some(block.data.as_slice()),
                _ => {}
            }
        }
        let fill = wrapped?;
        // AE 26.2.1 retains a stroke even after removing the layer mask.
        // A flat source would lose the outline or paint a hollow center.
        if let Some(data) = style {
            let (style, _) = VersionedDescriptor::parse_prefix(data).ok()?;
            if !matches!(style.descriptor.get("fillEnabled"), Some(D::Boolean(true)))
                || !matches!(
                    style.descriptor.get("strokeEnabled"),
                    Some(D::Boolean(false))
                )
            {
                return None;
            }
        }
        Some(fill)
    }

    // AE-PRJ-343: both layered AEP import modes use the full solid fill,
    // with or without a vector mask. The saved raster can be only a small
    // preview. Fall back to it if the fill descriptor cannot be read.
    fn solid(data: &[u8]) -> Option<Self> {
        let (fill, _) = VersionedDescriptor::parse_prefix(data).ok()?;
        let color = rgb(obj(fill.descriptor.get("Clr ")?)?)?;
        Some(Self::Flat(color.map(|v| v as f32)))
    }

    pub(super) fn read(
        layer: &LayerRecord,
        mask: PixelMask,
        width: u32,
        height: u32,
    ) -> Option<Self> {
        if mask != PixelMask::AfterEffects {
            return None;
        }
        if let Some(data) = Self::solid_data(layer) {
            return Self::solid(data);
        }
        if let Some(block) = layer.block(b"GdFl") {
            return Self::linear(layer, &block.data, width, height);
        }
        // An ordinary empty layer and a folder have no adjustment coverage.
        const TAGS: &[[u8; 4]] = &[
            *b"curv", *b"hue2", *b"hue ", *b"levl", *b"brit", *b"blnc", *b"expA", *b"phfl",
            *b"mixr", *b"nvrt", *b"post", *b"thrs", *b"grdm", *b"selc", *b"vibA", *b"blwh",
        ];
        // With adjustment and effects off, AE shows a full black source.
        // The usual raster mask still limits its alpha.
        (layer.rect.is_empty() && layer.blocks.iter().any(|b| TAGS.contains(&b.key)))
            .then_some(Self::Flat([0., 0., 0., 1.]))
    }

    fn linear(layer: &LayerRecord, data: &[u8], width: u32, height: u32) -> Option<Self> {
        let (gradient, _) = VersionedDescriptor::parse_prefix(data).ok()?;
        let d = gradient.descriptor;
        if let Some(D::Enumerated { value, .. }) = d.get("Type")
            && !value.is("Lnr ")
        {
            return None;
        }
        let g = obj(d.get("Grad")?)?;
        let (sin, cos) = number(&d, "Angl").unwrap_or(0.).to_radians().sin_cos();
        let scale = number(&d, "Scl ").unwrap_or(100.) / 100.;
        let (w, h) = (f64::from(width), f64::from(height));
        // The editable mask sets the gradient coordinates, but never
        // clips the generated source. Extend both end stops to the canvas.
        let [left, top, w, h] = if matches!(d.get("Algn"), Some(D::Boolean(false))) {
            [0., 0., w, h]
        } else {
            vector_bounds(layer, w, h).unwrap_or([0., 0., w, h])
        };
        let span = (w / cos.abs()).min(h / sin.abs()) * scale;
        if !span.is_finite() || span <= 0. {
            return None;
        }
        let reverse = matches!(d.get("Rvrs"), Some(D::Boolean(true)));
        let unit = if reverse { -1. / span } else { 1. / span };
        let direction = [cos * unit, -sin * unit];
        let shift = |k| {
            d.get("Ofst")
                .and_then(obj)
                .and_then(|o| number(o, k))
                .unwrap_or(0.)
                / 100.
        };
        let offset = 0.5
            - direction[0] * (left + w * (0.5 + shift("Hrzn")))
            - direction[1] * (top + h * (0.5 + shift("Vrtc")));
        Some(Self::Linear {
            stops: gradient_colors(g)?,
            direction,
            offset,
            smoothness: (number(g, "Intr").unwrap_or(4096.) / 4096.).clamp(0., 1.),
        })
    }

    pub(super) fn pixel(&self, x: i32, y: i32) -> [f32; 4] {
        match self {
            Self::Flat(color) => *color,
            Self::Linear {
                stops,
                direction,
                offset,
                smoothness,
            } => {
                // The fill starts on the first integer sample, not half a
                // pixel in. Full classic smoothing averages linear and cubic.
                let t = (offset + direction[0] * f64::from(x) + direction[1] * f64::from(y))
                    .clamp(0., 1.);
                let u = t + 0.5 * smoothness * (t * t * (3. - 2. * t) - t);
                let [r, g, b] = stops.color_at(u);
                [r, g, b, stops.alpha_at(t)].map(|v| v as f32)
            }
        }
    }
}

fn vector_bounds(layer: &LayerRecord, width: f64, height: f64) -> Option<[f64; 4]> {
    use crate::format::path::VectorMaskBlock;
    use kurbo::{CubicBez, Rect, Shape};
    let block = layer.block(b"vmsk").or_else(|| layer.block(b"vsms"))?;
    let mask = VectorMaskBlock::from_bytes(&block.data).ok()?;
    let mut bounds: Option<Rect> = None;
    for path in mask.path.subpaths() {
        let knots = &path.knots;
        if knots.len() < 2 {
            continue;
        }
        // The aligned fill spans the extrema of each cubic, including the
        // last-to-first segment. Anchors and control points can both miss it.
        let close = knots.first().filter(|_| path.closed);
        for (start, end) in knots.iter().zip(knots[1..].iter().chain(close)) {
            let curve = CubicBez::new(start.anchor, start.post, end.pre, end.anchor);
            let segment = curve.bounding_box();
            bounds = Some(bounds.map_or(segment, |b| b.union(segment)));
        }
    }
    let b = bounds?;
    (b.width() > 0. && b.height() > 0.).then_some([
        b.x0 * width,
        b.y0 * height,
        b.width() * width,
        b.height() * height,
    ])
}
