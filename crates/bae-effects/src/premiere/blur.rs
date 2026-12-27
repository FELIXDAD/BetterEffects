//! Premiere's blurs that are not After Effects': the two that came with 26 (Gaussian Blur and
//! Directional Blur of Film Impact) and the older Directional Blur, which has After Effects'
//! name but is two and a half times as wide. All of them blur light. Read from Premiere 26.0.2
//! (steps and lines at up to seven strengths, and at 256 × 128, 320 × 180 and 640 × 360).

use std::sync::Arc;

use bae_gpu::wgpu;
use bae_model::{EffectDef, ParamKind, Value};
use bae_render::{
    Effect, EffectParams, EncodeContext, GpuImage, IRect, ImageAlpha, RenderError, Store,
};
use glam::{DVec2, dvec2};

use crate::blur::{self, Edge, Shape};
use crate::catalog::DefBuilder;
use crate::effects::image_grid;
use crate::gpu::{
    self, Binding, Kernel, KernelKey, KernelSource, Resource, Runtime, UniformWriter,
};
use crate::params::Params;
use crate::target::{EffectTarget, TargetEffect, in_texel_space};
use crate::{Builtin, rust_builtin};

const WGSL: bae_gpu::Wgsl = crate::wgsl!("lines.wgsl");
const LABEL: &str = "bae.effects.lines";
const UNIFORM: u32 = 128;
const VIDEO: f64 = 2.4;
/// How often its box is laid over itself, how wide the box is at 100 % (of the height), and how
/// far the edge of a layer is let down beyond that, in widths of the box.
const BOXES: u32 = 4;
const WIDE: f64 = 0.2407;
const DOWN: f64 = 0.128;
/// How far the colours are apart at 100 % and an amount of 100 %, of the height.
const APART: f64 = 0.158;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Gaussian,
    Directional,
    Older,
}

const ANGLE: u32 = 2;
const AMOUNT: u32 = 3;
const THICKNESS: u32 = 4;
const UNIFORMLY: u32 = 5;
const COLOURS_APART: u32 = 6;
const EDGE: u32 = 8;

pub(super) fn all() -> Vec<Builtin> {
    let of = |kind| {
        let whole = [0.0, 100.0];
        let share = |b: DefBuilder, id, name: &str, zh: &str, start| {
            b.slider(id, name, zh, start, whole, whole, 1, "percent")
        };
        let angle = |mut b: DefBuilder, id, name: &str, zh: &str, start| {
            b.push(id, name, zh, ParamKind::Angle, Some(Value::Float(start)));
            b
        };
        let ends = |b: DefBuilder, start| {
            let options = ["Mirror", "Repeat", "None"];
            b.popup(EDGE, "Edge Behavior", "边缘", start, &options)
        };
        let category = "Blur & Sharpen";
        let (b, id, zh) = match kind {
            Kind::Gaussian => {
                let b = DefBuilder::new("Impact_Blur_FX", "Gaussian Blur", category);
                let b = angle(b, ANGLE, "Angle", "角度", 0.0);
                let b = share(b, AMOUNT, "Amount", "数量", 20.0);
                let b = share(b, THICKNESS, "Thickness", "粗细", 20.0);
                let b = b.checkbox(UNIFORMLY, "Uniform Blur", "等量模糊", true);
                let b = share(b, COLOURS_APART, "Chromatic Aberration", "色差", 0.0);
                (ends(b, 2), "impact-gaussian-blur", "高斯模糊")
            }
            Kind::Directional => {
                let name = "Impact_Directional_Blur_FX";
                let b = DefBuilder::new(name, "Directional Blur", category);
                let b = angle(b, ANGLE, "Angle", "角度", 0.0);
                let b = share(b, AMOUNT, "Amount", "数量", 35.0);
                let b = share(b, COLOURS_APART, "Chromatic Aberration", "色差", 0.0);
                (ends(b, 3), "impact-directional-blur", "方向模糊")
            }
            Kind::Older => {
                let name = "AE.ADBE Motion Blur";
                let b = DefBuilder::new(name, "Directional Blur (Legacy)", category);
                let b = angle(b, 1, "Direction", "方向", 90.0);
                let (far, some) = ([0.0, 1000.0], [0.0, 20.0]);
                let b = b.slider(2, "Blur Length", "模糊长度", 10.0, far, some, 1, "none");
                (b, "directional-blur", "定向模糊（旧版）")
            }
        };
        let (def, names) = b.build();
        let effect = Arc::new(Blur { def, kind });
        let id = format!("premiere/{id}");
        let mut builtin = rust_builtin((effect, names), &id, zh, &["Premiere", "剪辑"]);
        if kind != Kind::Older {
            let zh = ["镜像", "重复", "无"].map(str::to_owned).to_vec();
            builtin.info.param_options_zh.push((EDGE, zh));
        }
        builtin
    };
    [Kind::Gaussian, Kind::Directional, Kind::Older]
        .into_iter()
        .map(of)
        .collect()
}

pub(super) fn prewarm(rt: &Runtime, format: wgpu::TextureFormat) -> Result<(), RenderError> {
    kernel(rt, format, "placed")?;
    kernel(rt, format, "along").map(drop)
}

/// What one does to a layer, in its pixels.
#[derive(Clone, Copy, Debug)]
struct Told {
    /// Which way it blurs, how much along that and how much across it: the width of a box, or
    /// the σ of a Gaussian.
    way: DVec2,
    much: [f64; 2],
    gaussian: bool,
    /// 0 mirrored, 1 its last pixels, 2 nothing.
    beyond: u32,
    /// Red, green, blue.
    apart: [f64; 3],
}

struct Blur {
    def: EffectDef,
    kind: Kind,
}

impl Blur {
    fn told(&self, v: Params<'_>, size: DVec2) -> Told {
        let way = |degrees: f64| {
            let a = degrees.to_radians();
            dvec2(a.sin(), -a.cos()).to_array().map(|v: f64| {
                // (To the axis where it is meant to be.)
                if v.abs() < 1e-9 { 0.0 } else { v }
            })
        };
        if self.kind == Kind::Older {
            let sigma = v.f(2).clamp(0.0, 1000.0) * v.p.scale;
            return Told {
                way: way(v.f(1)).into(),
                much: [sigma, 0.0],
                gaussian: true,
                beyond: 2,
                apart: [0.0; 3],
            };
        }
        let part = |id| v.f(id).clamp(0.0, 100.0) / 100.0;
        let high = size.y + 2.0;
        let wide = |id| WIDE * high * part(id);
        let across = match self.kind {
            Kind::Directional => 0.0,
            _ if v.b(UNIFORMLY) => wide(AMOUNT),
            _ => wide(THICKNESS),
        };
        let c = part(COLOURS_APART);
        let far = APART * high * part(AMOUNT) * c;
        Told {
            way: way(v.f(ANGLE)).into(),
            much: [wide(AMOUNT), across],
            gaussian: false,
            beyond: (v.f(EDGE).max(1.0) as u32 - 1).min(2),
            apart: [-far, -far * (1.0 - c), -far * (1.0 - 2.0 * c)],
        }
    }
}

/// One dispatch of `lines.wgsl`.
#[derive(Clone, Copy, Debug, Default)]
struct Step {
    entry: &'static str,
    /// `beyond` of [`Told`], and what it writes: 1 light, 2 numbers from light.
    beyond: u32,
    writes: u32,
    way: DVec2,
    /// To each side, and how wide the shape is, in steps.
    count: f64,
    wide: f64,
    shape: f64,
    apart: [f64; 3],
    ends: DVec2,
}

fn kernel(
    rt: &Runtime,
    format: wgpu::TextureFormat,
    entry: &'static str,
) -> Result<Arc<Kernel>, RenderError> {
    let key = KernelKey {
        owner: Arc::from(LABEL),
        entry: Arc::from(entry),
        variant: gpu::format_key(format),
    };
    rt.kernel(&key, || {
        Ok(KernelSource {
            label: LABEL,
            wgsl: [crate::common::STORED, WGSL]
                .concat()
                .replace("WORKING_FORMAT", blur::format_name(format)?),
            entry,
            bindings: vec![
                (0, Binding::Uniform(UNIFORM)),
                (1, Binding::Texture),
                (2, Binding::Storage(format)),
            ],
            workgroup: [8, 8, 1],
        })
    })
}

fn run(
    target: &mut dyn EffectTarget,
    store: Store,
    image: &GpuImage,
    layer: IRect,
    step: Step,
    roi: IRect,
) -> Result<GpuImage, RenderError> {
    let rt = gpu::runtime(target.gpu());
    let kernel = kernel(&rt, target.format(), step.entry)?;
    let out = target.allocate(roi, 1.0)?;
    let rect = |r: IRect| [r.x0, r.y0, r.width() as i32, r.height() as i32];
    let mode = match image.alpha {
        ImageAlpha::Premultiplied => 0,
        ImageAlpha::Straight => 1,
        ImageAlpha::Opaque => 2,
    };
    let [r, g, b] = step.apart;
    let numbers = [
        rect(layer).map(f64::from),
        [step.way.x, step.way.y, step.count, step.wide],
        [r, g, b, step.shape],
        [step.ends.x, step.ends.y, 0.0, 0.0],
    ];
    let numbers: Vec<_> = numbers.concat().iter().map(|v| *v as f32).collect();
    let mut w = UniformWriter::with_size(UNIFORM as usize);
    w.i32s(0, &rect(roi))
        .i32s(16, &rect(image.rect))
        .u32(32, image.origin[0])
        .u32(36, image.origin[1])
        .u32(48, mode)
        .u32(52, store as u32)
        .u32(56, step.beyond)
        .u32(60, step.writes)
        .f32s(64, &numbers);
    let offset = gpu::push_uniform(&rt, &w);
    let resources = [
        Resource::Uniform,
        Resource::View(&image.view),
        Resource::View(&out.view),
    ];
    let group = rt.bind_group(&kernel, &resources);
    gpu::dispatch(
        target.compute_pass(),
        &kernel,
        &group,
        &[offset],
        roi.size(),
    );
    Ok(out)
}

/// What a blur up and down and sideways lets down at the edges of the layer.
const LET_DOWN: blur::Pixels = blur::Pixels {
    name: "bae.effects/let-down",
    first: false,
    alone: false,
    wgsl: &[bae_gpu::Wgsl::plain(
        "
fn first(c: vec4<f32>) -> vec4<f32> { return c; }
fn last(p: vec2<i32>, c: vec4<f32>) -> vec4<f32> {
    let q = vec2<f32>(p) + 0.5 - u.args[0].xy;
    let far = max(min(q, u.args[0].zw - q), vec2<f32>(0.0));
    var part = 1.0;
    if u.args[1].x > 0.0 { part *= 1.0 - 0.61 * exp(-far.x / u.args[1].x); }
    if u.args[1].y > 0.0 { part *= 1.0 - 0.61 * exp(-far.y / u.args[1].y); }
    return c * part;
}
",
    )],
};

impl Told {
    /// How much there is sideways and up, where it blurs along both and nothing between.
    fn upright(&self) -> Option<[f64; 2]> {
        let [along, across] = self.much;
        match self.way.to_array() {
            _ if along == across => Some([along; 2]),
            [_, 0.0] => Some([along, across]),
            [0.0, _] => Some([across, along]),
            _ => None,
        }
    }

    fn draw(
        &self,
        target: &mut dyn EffectTarget,
        params: &EffectParams<'_>,
        input: &GpuImage,
        layer: IRect,
        roi: IRect,
    ) -> Result<GpuImage, RenderError> {
        let store = params.store();
        // (A box is a pixel wide at least: then it does nothing.)
        let some = |v: f64| if self.gaussian { v > 1e-3 } else { v > 1.0 };
        let apart = self.apart.iter().any(|v| v.abs() > 1e-3);
        let down = |wide: f64| match self.beyond == 2 && !self.gaussian && some(wide) {
            true => wide * DOWN,
            false => 0.0,
        };
        if let Some(much) = self.upright() {
            let reach = |v: f64| match some(v) {
                true if self.gaussian => (3.0 * v).ceil() as i32 + 1,
                true => (2.0 * v).ceil() as i32 + 2,
                false => 0,
            };
            // The blur knows the edge that goes on and the one with nothing beyond it.
            let mut given = input.clone();
            if apart || (self.beyond == 0 && much.into_iter().any(some)) {
                let mut around = layer;
                if self.beyond == 0 {
                    let [x, y] = much.map(reach);
                    around = IRect {
                        x0: roi.x0 - x,
                        y0: roi.y0 - y,
                        x1: roi.x1 + x,
                        y1: roi.y1 + y,
                    };
                }
                let step = Step {
                    entry: "placed",
                    beyond: self.beyond,
                    apart: self.apart,
                    ..Step::default()
                };
                given = run(target, Store::All, input, layer, step, around)?;
            }
            let edge = match self.beyond {
                2 => Edge::Transparent,
                _ => Edge::Repeat,
            };
            let plan = match self.gaussian {
                true => blur::plan_shape(Shape::Gaussian, given.rect, much, edge, roi),
                false => {
                    let r = much.map(|w| ((w - 1.0) / 2.0).max(0.0));
                    blur::plan_box(given.rect, r, BOXES, edge, roi)
                }
            };
            let plan = plan.in_linear_light(VIDEO).stored(store);
            let ends = much.map(down);
            if ends == [0.0; 2] {
                return plan.encode(target, &given);
            }
            let of = |v: i32| v as f32;
            let args = [
                [
                    of(layer.x0),
                    of(layer.y0),
                    layer.width() as f32,
                    layer.height() as f32,
                ],
                [ends[0] as f32, ends[1] as f32, 0.0, 0.0],
            ];
            return plan.encode_between(target, &given, &LET_DOWN, &args);
        }
        let mut image = {
            let step = Step {
                entry: "placed",
                beyond: self.beyond,
                writes: 1,
                apart: self.apart,
                ..Step::default()
            };
            run(target, Store::All, input, layer, step, layer)?
        };
        let ways = [(self.way, self.much[0]), (self.way.perp(), self.much[1])];
        let ways: Vec<_> = ways.into_iter().filter(|(_, v)| some(*v)).collect();
        let ends = (ways.iter())
            .map(|(way, v)| way.abs() * down(*v))
            .fold(DVec2::ZERO, |a, b| a + b);
        for (i, (way, much)) in ways.iter().enumerate() {
            let last = i + 1 == ways.len();
            // Sixteen pieces to each side at most, each of them averaged first.
            let far = if self.gaussian {
                3.0 * much
            } else {
                2.0 * much
            };
            let piece = (far / 16.0).ceil().max(1.0);
            if piece > 1.0 {
                let step = Step {
                    entry: "along",
                    beyond: self.beyond,
                    way: *way,
                    count: (piece - 1.0) / 2.0,
                    ..Step::default()
                };
                image = run(target, Store::All, &image, layer, step, layer)?;
            }
            let step = Step {
                entry: "along",
                beyond: self.beyond,
                writes: if last { 2 } else { 0 },
                way: *way * piece,
                count: (far / piece).ceil(),
                wide: much / piece,
                shape: if self.gaussian { 2.0 } else { 1.0 },
                ends,
                ..Step::default()
            };
            let into = if last { roi } else { layer };
            image = run(target, store, &image, layer, step, into)?;
        }
        Ok(image)
    }
}

impl TargetEffect for Blur {
    fn encode(
        &self,
        target: &mut dyn EffectTarget,
        params: &EffectParams<'_>,
        input: &GpuImage,
        roi: IRect,
    ) -> Result<GpuImage, RenderError> {
        if roi.is_empty() {
            return Ok(input.clone());
        }
        in_texel_space(target, params, input, roi, |target, input, roi| {
            let layer = match params.layer_bounds.is_empty() {
                true => input.rect,
                false => image_grid::layer_rect(params),
            };
            let [width, height] = layer.size().map(f64::from);
            let told = self.told(Params::new(&self.def, params), dvec2(width, height));
            let still = told.much.iter().all(|v| match told.gaussian {
                true => *v <= 1e-3,
                false => *v <= 1.0,
            });
            if still && told.apart == [0.0; 3] {
                return Ok(input.clone());
            }
            told.draw(target, params, input, layer, roi)
        })
    }
}

impl Effect for Blur {
    fn def(&self) -> &EffectDef {
        &self.def
    }

    /// All of the layer.
    fn input_roi(&self, params: &EffectParams<'_>, roi: IRect) -> IRect {
        match params.layer_bounds.is_empty() {
            true => roi,
            false => image_grid::layer_rect(params),
        }
    }

    fn render(
        &self,
        ctx: &mut EncodeContext<'_>,
        params: &EffectParams<'_>,
        input: &GpuImage,
        roi: IRect,
    ) -> Result<GpuImage, RenderError> {
        self.encode(ctx, params, input, roi)
    }
}
