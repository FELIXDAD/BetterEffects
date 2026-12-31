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
    // A shape's saved pixels include its vector mask. In a layered AEP
    // the mask is editable on the layer, so its input is the unmasked
    // solid fill. Keep the saved raster if the fill cannot be decoded.
    fn vector_fill(layer: &LayerRecord, mask: PixelMask) -> Option<Self> {
        if mask != PixelMask::AfterEffects {
            return None;
        }
        layer.block(b"vmsk").or_else(|| layer.block(b"vsms"))?;
        Self::solid(layer)
    }

    pub(super) fn covers(layer: &LayerRecord, mask: PixelMask) -> bool {
        if !layer.rect.is_empty() {
            return Self::vector_fill(layer, mask).is_some();
        }
        // An ordinary empty layer and a folder have no adjustment coverage.
        const TAGS: &[[u8; 4]] = &[
            *b"curv", *b"hue2", *b"hue ", *b"levl", *b"brit", *b"blnc", *b"expA", *b"phfl",
            *b"mixr", *b"nvrt", *b"post", *b"thrs", *b"grdm", *b"selc", *b"vibA", *b"blwh",
            *b"SoCo", *b"GdFl",
        ];
        mask == PixelMask::AfterEffects && layer.blocks.iter().any(|b| TAGS.contains(&b.key))
    }

    fn solid(layer: &LayerRecord) -> Option<Self> {
        let block = layer.block(b"SoCo")?;
        let (fill, _) = VersionedDescriptor::parse_prefix(&block.data).ok()?;
        let color = rgb(obj(fill.descriptor.get("Clr ")?)?)?;
        Some(Self::Flat(color.map(|v| v as f32)))
    }

    pub(super) fn read(
        layer: &LayerRecord,
        mask: PixelMask,
        width: u32,
        height: u32,
    ) -> Option<Self> {
        if !layer.rect.is_empty() {
            return Self::vector_fill(layer, mask);
        }
        if !Self::covers(layer, mask) {
            return None;
        }
        if layer.block(b"SoCo").is_some() {
            return Self::solid(layer);
        }
        let Some(block) = layer.block(b"GdFl") else {
            // With both switches off (adjustment and effects), AE shows a
            // full black source. The usual raster mask still limits its alpha.
            return Some(Self::Flat([0., 0., 0., 1.]));
        };
        let (gradient, _) = VersionedDescriptor::parse_prefix(&block.data).ok()?;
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
            - direction[0] * w * (0.5 + shift("Hrzn"))
            - direction[1] * h * (0.5 + shift("Vrtc"));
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
