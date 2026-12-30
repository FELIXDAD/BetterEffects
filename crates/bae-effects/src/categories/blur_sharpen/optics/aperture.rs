//! Wide blurs run their neighborhood passes on a globally aligned half-size grid.
use super::{Mode, Shader, image_grid};
use crate::{EffectTarget, params::Params};
use bae_render::{EffectParams, GpuImage, IRect, RenderError};

pub(super) const HALF_RADIUS: f64 = 16.;

fn half_rect(r: IRect) -> IRect {
    IRect::new(
        r.x0.div_euclid(2),
        r.y0.div_euclid(2),
        (r.x1 + 1).div_euclid(2),
        (r.y1 + 1).div_euclid(2),
    )
}

pub(super) fn render(
    target: &mut dyn EffectTarget,
    v: Params<'_>,
    mode: Mode,
    input: &GpuImage,
    map: Option<&GpuImage>,
    roi: IRect,
) -> Result<GpuImage, RenderError> {
    let radius = v.f(1) * v.p.scale;
    if roi.is_empty() || radius <= 0. {
        return Ok(input.clone());
    }
    if mode == Mode::Smart {
        return smart_blur(target, v, input, roi, radius);
    }
    let lens = mode == Mode::Lens;
    let shader = if lens {
        shader!("lens")
    } else {
        shader!("bilateral")
    };
    let grid = image_grid::grid_scale(v.p, input);
    let source = image_grid::pixel_rect(input.rect, 1. / grid);
    let prepared = if lens {
        shader.dispatch(target, v, source, input, [map], [0, 0])?
    } else {
        input.clone()
    };
    let wide = radius >= HALF_RADIUS;
    let low_params = EffectParams {
        scale: v.p.scale * 0.5,
        ..*v.p
    };
    let (working, stage, out) = if wide {
        (
            image_grid::half_level(target, &prepared, IRect::EMPTY, grid, !lens || v.b(21))?,
            Params::new(v.def, &low_params),
            half_rect(roi).inflate(1),
        )
    } else {
        (prepared.clone(), v, roi)
    };
    // The result, unless it is still at half the size.
    let last = |target: &mut dyn EffectTarget, maps: [Option<&GpuImage>; 2], step: [u32; 2]| {
        if wide {
            shader.dispatch(target, stage, out, &working, maps, step)
        } else {
            shader.dispatch_last(target, stage, out, &working, maps, step)
        }
    };
    let filtered = if !lens {
        last(target, [None, None], [0, 0])?
    } else if wide
        && map.is_none()
        && v.popup(3) == 4
        && v.f(4) == 0.
        && stage.f(1) * stage.p.scale * stage.f(5).max(1.) <= 256.
    {
        // A regular hexagon is the union of three equal parallelograms.
        // AB and AC share the first line integral along A; BC uses B. Narrow
        // radii use the cheaper disk taps below.
        let margin = (stage.f(1) * stage.p.scale * stage.f(5).max(1.)).ceil() as i32 + 1;
        let needed = out.inflate(margin);
        let a = shader.dispatch(target, stage, needed, &working, [], [3, 0])?;
        let b = shader.dispatch(target, stage, needed, &working, [], [3, 1])?;
        last(target, [Some(&a), Some(&b)], [4, 0])?
    } else {
        let step = if map.is_some() { 1 } else { 2 };
        last(target, [Some(input), None], [step, u32::from(wide)])?
    };
    if !wide {
        return Ok(filtered);
    }
    if lens {
        return shader.dispatch_last(
            target,
            v,
            roi,
            input,
            [Some(&filtered), map.map(|_| &prepared)],
            [5, 0],
        );
    }
    shader.dispatch_last(
        target,
        v,
        roi,
        input,
        [Some(&filtered), Some(&working)],
        [0, 1],
    )
}

/// Smart Blur compares individual channels before averaging. A reduced source
/// would already mix the two sides of an edge before the threshold test.
fn smart_blur(
    target: &mut dyn EffectTarget,
    v: Params<'_>,
    input: &GpuImage,
    roi: IRect,
    radius: f64,
) -> Result<GpuImage, RenderError> {
    let shader = shader!("smart");
    let edges = v.popup(3) != 1;
    let extra = i32::from(edges);
    let read = IRect::new(roi.x0, roi.y0, roi.x1 + extra, roi.y1 + extra);
    let halo = (2. * radius).ceil() as i32;
    let rows = IRect::new(read.x0, read.y0 - halo, read.x1, read.y1 + halo);
    let layer = if v.p.layer_bounds.is_empty() {
        image_grid::pixel_rect(input.rect, 1. / input.pixel_scale)
    } else {
        image_grid::layer_rect(v.p)
    };
    let rows = rows.intersect(&layer);
    if rows.is_empty() {
        return Ok(input.clone());
    }
    let across = shader.dispatch(target, v, rows, input, [], [0, 0])?;
    if !edges {
        return shader.dispatch_last(target, v, roi, &across, [], [1, 0]);
    }
    let filtered = shader.dispatch(target, v, read, &across, [], [1, 0])?;
    shader.dispatch_last(target, v, roi, input, [Some(&filtered)], [2, 0])
}
