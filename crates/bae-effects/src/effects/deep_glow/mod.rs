//! The glow BAE draws for Plugin Everything's Deep Glow and Deep Glow 2 where one is
//! installed: an algorithm of our own, made to look like what version 2 draws
//! (`docs/effects/deep-glow.md` has the measurements).
//!
//! Light falls off with the square of the distance and ends at the radius: a sum
//! of Gaussians, each half as wide as the next, whose widest is 0.124 of the
//! radius. Here each one is a level of a pyramid, blurred by the same few texels
//! and laid over the coarser ones. That costs about the same for any radius.
//!
//! What the plug-in does and this does not is in [`controls`]: an effect that uses any of
//! it is the plug-in's from its first frame to its last.

use std::sync::Arc;

use bae_gpu::wgpu;
use bae_model::{EffectDef, Value};
use bae_render::effect::{DEEP_GLOW_ID, ParameterKeys};
use bae_render::{
    Effect, EffectParams, EncodeContext, GpuImage, IRect, ImageAlpha, RenderEffect, RenderError,
    Store,
};

use crate::effects::image_grid;
use crate::gpu::{
    self, Binding, Kernel, KernelKey, KernelSource, Resource, Runtime, UniformWriter,
};
use crate::target::{EffectTarget, TargetEffect, in_texel_space};

mod controls;
mod weights;

use controls::{Control, Controls};

const WGSL: bae_gpu::Wgsl = crate::wgsl!("glow.wgsl");
const UNIFORM: u32 = 592;
/// Places on each side a blur reads at most.
const TAPS: usize = 24;
/// The numbers of a picture are light to this power, unless the working space is
/// linear.
const GAMMA: f64 = 2.4;
/// Deep Glow v1 (`PEDG`) works at gamma 2.2.
const GAMMA_V1: f64 = 2.2;
/// How far the picture goes around the layer: this for a radius of 1, and pixels
/// more. (Without Unmult it is opaque up to there, as the plug-in's is.)
const REACH: f64 = 0.49;
const MARGIN: f64 = 53.0;
/// The least exposure: at 0 the plug-in draws what it draws at this, pixel by pixel. (A
/// shock wave whose exposure had come down to 0 lost its glow without it.)
const LEAST_EXPOSURE: f64 = 0.001;
/// Deep Glow v1 (`PEDG`) expands by `R/2 + 16` in Auto Buffer Expansion mode.
const REACH_V1: f64 = 0.50;
const MARGIN_V1: f64 = 16.0;

/// Deep Glow as BAE draws it: in the registry ([`DEEP_GLOW_ID`]) for no plug-in, and
/// for an installed one ([`Effect::stand_in`]) the glow with its controls.
#[derive(Debug)]
pub struct DeepGlow(Arc<Glow>);

/// The effect that draws.
#[derive(Debug)]
struct Glow {
    def: EffectDef,
    controls: Option<Controls>,
}

impl Default for DeepGlow {
    fn default() -> Self {
        Self(Arc::new(Glow {
            def: EffectDef {
                match_name: DEEP_GLOW_ID.to_owned(),
                name: "Deep Glow".to_owned(),
                category: String::new(),
                plugin: None,
                params: Vec::new(),
                thread_safe: true,
                gpu: true,
            },
            controls: None,
        }))
    }
}

impl DeepGlow {
    /// The glow for the effect `plugin` of an installed version, if it is one.
    pub fn of(plugin: &EffectDef) -> Option<Self> {
        Some(Self(Arc::new(Glow {
            controls: Some(Controls::of(plugin)?),
            ..Glow {
                def: Self::default().0.def.clone(),
                controls: None,
            }
        })))
    }
}

/// The parameters of one frame.
#[derive(Clone, Debug, PartialEq)]
struct Look {
    v1: bool,
    /// Deep Glow v1 in linear working space with Auto Detect Gamma: linear blur,
    /// display-gamma scaling by `max(over)^(1/2.2) / max(over)`.
    linear_alpha_gamma: bool,
    /// Deep Glow v1 with Buffer Expansion = Compatibility (no bounds expansion,
    /// Mirror Repeat at the layer boundary).
    compat_mirror: bool,
    radius: f64,
    exposure: f64,
    screen: bool,
    /// The picture's numbers are light to this power.
    gamma: f64,
    source: f64,
    unmult: bool,
    /// Threshold, its softness and how much saturation counts; by luminance.
    threshold: f64,
    soft: f64,
    saturation: f64,
    luminance: bool,
    /// Across and along the angle (degrees), as parts of the width.
    aspect: [f64; 2],
    angle: f64,
    /// How far the channels are moved, and their widths.
    moved: [f64; 3],
    widths: [f64; 3],
    /// Multiply, Overlay or Soft Light (1-3; 0: none).
    tint: i64,
    colors: [[f32; 3]; 2],
    tint_strength: f64,
    tone: i64,
    tone_mix: f64,
    /// The plug-in's Draft, Low, Medium, Standard, High, Extreme and Custom (0-6).
    quality: usize,
    /// Shows what glows, without the glow.
    input_view: bool,
    /// How the result is written.
    store: Store,
}

impl Glow {
    /// A control the plug-in does not have is one that changes nothing.
    fn look(&self, params: &EffectParams<'_>) -> Look {
        use Control as C;
        let controls = self.controls.as_ref();
        let v1 = controls.is_some_and(Controls::is_v1);
        let value = |c| controls.and_then(|all| all.value(c, |id| params.value(id)));
        let choice = |c, default| {
            let chosen = controls.and_then(|all| all.choice(c, |id| params.value(id)));
            chosen.unwrap_or(default)
        };
        let number = |c, default| match value(c) {
            Some(Value::Float(v)) => *v,
            Some(Value::Int(v)) => *v as f64,
            Some(Value::Bool(b)) => f64::from(u8::from(*b)),
            _ => default,
        };
        let part = |c, default: f64| number(c, default) / 100.0;
        let on = |c, default: bool| number(c, f64::from(u8::from(default))) != 0.0;
        let color = |c| match value(c) {
            Some(Value::Color([r, g, b, _])) => [*r, *g, *b].map(|v| v.max(0.0) as f32),
            _ => [1.0; 3],
        };
        let auto_gamma = on(C::AutoGamma, true);
        let (gamma, linear_alpha_gamma) = if v1 {
            if auto_gamma {
                if params.linear {
                    (1.0, true)
                } else {
                    (GAMMA_V1, false)
                }
            } else if on(C::GammaSwitch, false) {
                (GAMMA_V1, false)
            } else {
                (1.0, false)
            }
        } else if auto_gamma {
            (if params.linear { 1.0 } else { GAMMA }, false)
        } else {
            // (2.2 at 100 %, none at 0 %.)
            (1.0 + 1.2 * part(C::Gamma, 100.0), false)
        };
        let inner = color(C::Color);
        let (tint, colors, tone, tone_mix) = if v1 {
            let tint = if on(C::TintEnable, false) {
                choice(C::TintBlend, 1)
            } else {
                0
            };
            (tint, [inner, inner], 0, 0.0)
        } else {
            let tint_mode = choice(C::Tint, 1);
            let tint = if tint_mode > 2 {
                choice(C::TintBlend, 1)
            } else {
                0
            };
            let outer = if tint_mode == 4 {
                color(C::Outer)
            } else {
                inner
            };
            (
                tint,
                [inner, outer],
                choice(C::Tone, 0),
                part(C::ToneMix, 100.0),
            )
        };
        let moved = if !v1 && on(C::Moved, false) {
            let by = number(C::MovedBy, 0.0);
            match choice(C::MovedChannels, 2) {
                1 => [-by, by, 0.0],
                3 => [0.0, -by, by],
                _ => [-by, 0.0, by],
            }
        } else {
            [0.0; 3]
        };
        let widths = if !v1 && on(C::Widths, false) {
            [C::WidthRed, C::WidthGreen, C::WidthBlue].map(|c| part(c, 100.0).max(0.0))
        } else {
            [1.0; 3]
        };
        let across = number(C::Aspect, 1.0).clamp(0.0, 2.0);
        Look {
            v1,
            linear_alpha_gamma,
            compat_mirror: v1 && choice(C::BufferExpansion, 1) == 2,
            radius: number(C::Radius, 0.0).clamp(0.0, 2000.0),
            exposure: number(C::Exposure, 1.0).max(LEAST_EXPOSURE),
            screen: choice(C::Blend, 1) == 1,
            gamma,
            source: part(C::SourceOpacity, 100.0),
            unmult: on(C::Unmult, true),
            threshold: part(C::Threshold, 0.0),
            soft: part(C::Soft, 0.0),
            saturation: if v1 { 0.0 } else { part(C::Saturation, 0.0) },
            luminance: !v1 && choice(C::By, 1) == 2,
            aspect: [across, 2.0 - across],
            angle: if on(C::Angled, false) {
                number(C::Angle, 0.0)
            } else {
                0.0
            },
            moved,
            widths,
            tint,
            colors,
            tint_strength: part(C::TintStrength, 100.0),
            tone,
            tone_mix,
            quality: choice(C::Quality, 2) as usize,
            input_view: choice(C::View, 1) == 2,
            store: params.store(),
        }
    }
}

impl Look {
    fn turned(&self) -> bool {
        self.angle % 180.0 != 0.0 && self.aspect[0] != self.aspect[1]
    }
}

/// The texels of a level that cover `r`, in texels of one finer by `by`.
fn coarser(r: IRect, by: [u32; 2]) -> IRect {
    let up = |v: i32, by: u32| (v + (1 << by) - 1) >> by;
    let [x, y] = by;
    IRect::new(r.x0 >> x, r.y0 >> y, up(r.x1, x), up(r.y1, y))
}

/// The texels of a level finer by `by` in `r`.
fn finer(r: IRect, by: [u32; 2]) -> IRect {
    let [x, y] = by;
    IRect::new(r.x0 << x, r.y0 << y, r.x1 << x, r.y1 << y)
}

/// `r`, or a texel of its place when there is nothing of it.
fn some(r: IRect, near: IRect) -> IRect {
    if r.is_empty() {
        IRect::new(near.x0, near.y0, near.x0 + 1, near.y0 + 1)
    } else {
        r
    }
}

/// Half of a Gaussian over texels, of a deviation for each channel.
struct Taps {
    /// Weights of the middle texel; how many places on each side.
    middle: [f32; 4],
    /// The weights of a texel, or two read at once, and how far it is.
    pairs: Vec<[f32; 4]>,
    /// The farthest texel.
    reach: i32,
}

fn taps(sigma: [f64; 3]) -> Taps {
    let r = sigma.map(|s| match s < 0.05 {
        true => 0,
        false => ((s * 3.2).ceil() as i32).min(TAPS as i32),
    });
    let reach = r.into_iter().max().unwrap_or(0);
    let g = |c: usize, i: i32| match i {
        0 => 1.0,
        i if i > r[c] => 0.0,
        i => (-f64::from(i * i) / (2.0 * sigma[c] * sigma[c])).exp(),
    };
    let sum = [0, 1, 2].map(|c| 1.0 / (1.0 + 2.0 * (1..=reach).map(|i| g(c, i)).sum::<f64>()));
    // Two neighbours are read at once where each channel has the same share of both.
    let same = sigma[0] == sigma[1] && sigma[1] == sigma[2];
    let pair = |i: i32| {
        let next = |c: usize| if same { g(c, i + 1) } else { 0.0 };
        let w = [0, 1, 2].map(|c| ((g(c, i) + next(c)) * sum[c]) as f32);
        let at = f64::from(i) + next(0) / (g(0, i) + next(0)).max(1e-30);
        [w[0], w[1], w[2], at as f32]
    };
    let step = if same { 2 } else { 1 };
    let pairs: Vec<[f32; 4]> = (1..=reach).step_by(step).map(pair).collect();
    Taps {
        middle: [
            sum[0] as f32,
            sum[1] as f32,
            sum[2] as f32,
            pairs.len() as f32,
        ],
        pairs,
        reach,
    }
}

/// What reducing and enlarging adds to the variance of a level that is one texel
/// wide, less the picture's own.
const FILTERS: f64 = 0.25 + 4.0 / 9.0;
/// Most of a level's variance (pixels squared) that keeps its size when the glow is
/// made narrower or wider: nearly all of a small level's, little of a big one's.
const FIXED: f64 = 58.0;
/// The widest blur [`TAPS`] is enough for.
const WIDEST_BLUR: f64 = 7.5;

/// How the levels are blurred.
struct Blurs {
    /// How many pixels a texel of each level has each way: 2 to this (from level 0,
    /// the pixels, on). Fewer than 2 to its number the way the glow is so narrow
    /// that making the level coarser would blur it more than it should be.
    shifts: Vec<[u32; 2]>,
    /// From level 1 on, each way.
    levels: Vec<[Taps; 2]>,
}

fn blurs(sigma: f64, levels: usize, look: &Look) -> Blurs {
    let four = |n: u32| f64::from(1u32 << (2 * n));
    // What the filters down to a texel of 2^n pixels, and back, already do.
    let filters = |n: u32| FILTERS * (four(n) - 1.0);
    let sizes = look.aspect.map(|a| look.widths.map(|w| (a * w).powi(2)));
    let mut shifts = vec![[0; 2]];
    let mut blurs = Vec::with_capacity(levels);
    for l in 1..=levels as u32 {
        let whole = sigma * sigma * four(l) + filters(l);
        // Deep Glow v1 has no large v2 FIXED=58 variance floor, but even at
        // Aspect Ratio 0 or 2 it retains a ~0.6px (variance ~0.35) vertical/horizontal
        // edge feather from its FBO resampling passes.
        let fixed = if look.v1 {
            0.35_f64.min(whole)
        } else {
            whole / (1.0 + whole / FIXED)
        };
        let variances = sizes.map(|s| s.map(|s| fixed + (whole - fixed) * s));
        let least = variances.map(|v| v.into_iter().fold(f64::MAX, f64::min));
        let most = variances.map(|v| v.into_iter().fold(0.0, f64::max));
        let below = shifts[l as usize - 1];
        let coarser = [0, 1].map(|way: usize| {
            let (least, most) = match look.turned() {
                true => (least[0].min(least[1]), most[0].max(most[1])),
                false => (least[way], most[way]),
            };
            let n = below[way] + 1;
            let fits = filters(n) <= least * (1.0 + 1e-9);
            let few = most <= (WIDEST_BLUR * f64::from(1u32 << (n - 1))).powi(2);
            (!look.v1 && l == 1) || fits || !few
        });
        let shift = [0, 1].map(|way| below[way] + u32::from(coarser[way]));
        blurs.push([0, 1].map(|way| {
            let texel = f64::from(1u32 << shift[way]);
            let of = |v: f64| (v - filters(shift[way])).max(0.0).sqrt() / texel;
            taps(variances[way].map(of))
        }));
        shifts.push(shift);
    }
    Blurs {
        shifts,
        levels: blurs,
    }
}

struct Passes<'a> {
    rt: &'a Runtime,
    format: wgpu::TextureFormat,
}

impl Passes<'_> {
    fn kernel(&self, entry: &'static str) -> Result<Arc<Kernel>, RenderError> {
        let key = KernelKey {
            owner: Arc::from("bae.effects/deep-glow"),
            entry: Arc::from(entry),
            variant: gpu::format_key(self.format),
        };
        self.rt.kernel(&key, || {
            let format = crate::blur::format_name(self.format)?;
            Ok(KernelSource {
                label: "bae.effects.deep_glow",
                wgsl: [crate::common::STORED, WGSL]
                    .concat()
                    .replace("WORKING_FORMAT", format),
                entry,
                bindings: vec![
                    (0, Binding::Uniform(UNIFORM)),
                    (1, Binding::FilterableTexture),
                    (2, Binding::FilterableTexture),
                    (3, Binding::LinearSampler),
                    (4, Binding::Storage(self.format)),
                    (5, Binding::FilterableTexture),
                ],
                workgroup: [8, 8, 1],
            })
        })
    }

    fn run(
        &self,
        target: &mut dyn EffectTarget,
        entry: &'static str,
        dst: IRect,
        [a, b, c]: [Option<&GpuImage>; 3],
        with: &Step<'_>,
    ) -> Result<GpuImage, RenderError> {
        let kernel = self.kernel(entry)?;
        let out = target.allocate(dst, 1.0)?;
        let mut w = UniformWriter::with_size(UNIFORM as usize);
        let rect = |r: IRect| [r.x0, r.y0, r.width() as i32, r.height() as i32];
        let of = |i: Option<&GpuImage>| i.map_or([0; 4], |i| rect(i.rect));
        let a = a.expect("every pass reads an image");
        w.i32s(0, &rect(dst))
            .i32s(16, &rect(a.rect))
            .i32s(32, &of(b))
            .i32s(48, &of(c))
            .u32(64, a.origin[0])
            .u32(68, a.origin[1])
            .u32(
                72,
                match a.alpha {
                    ImageAlpha::Premultiplied => 0,
                    ImageAlpha::Straight => 1,
                    ImageAlpha::Opaque => 2,
                },
            )
            .u32(76, with.flags)
            .f32s(80, &with.weights)
            .f32s(96, &with.values)
            .f32s(112, &with.cut)
            .f32s(128, &with.along)
            .f32s(144, &with.tint)
            .f32s(160, &with.outer)
            .f32s(176, &with.tone)
            .f32s(192, &with.ratio);
        for (i, tap) in with.taps.iter().enumerate() {
            w.f32s(208 + 16 * i, tap);
        }
        let offset = gpu::push_uniform(self.rt, &w);
        let group = self.rt.bind_group(
            &kernel,
            &[
                Resource::Uniform,
                Resource::View(&a.view),
                Resource::View(&b.unwrap_or(a).view),
                Resource::LinearSampler,
                Resource::View(&out.view),
                Resource::View(&c.unwrap_or(a).view),
            ],
        );
        gpu::dispatch(
            target.compute_pass(),
            &kernel,
            &group,
            &[offset],
            dst.size(),
        );
        Ok(out)
    }
}

/// The numbers of one pass (`Glow` in the shader).
#[derive(Clone, Copy, Default)]
struct Step<'a> {
    flags: u32,
    weights: [f32; 2],
    values: [f32; 4],
    cut: [f32; 4],
    along: [f32; 3],
    tint: [f32; 4],
    outer: [f32; 3],
    tone: [f32; 4],
    ratio: [f32; 2],
    taps: &'a [[f32; 4]],
}

/// Compiles the passes ahead of their first use.
pub(crate) fn prewarm(rt: &Runtime, format: wgpu::TextureFormat) -> Result<(), RenderError> {
    let passes = Passes { rt, format };
    for entry in [
        "first",
        "first_axis",
        "first_moved",
        "reduce",
        "sideways",
        "join",
        "finish",
        "compose",
    ] {
        passes.kernel(entry)?;
    }
    Ok(())
}

const SCREEN: u32 = 1;
const UNMULT: u32 = 2;
const CUT: u32 = 8;
const LUMINANCE: u32 = 16;
const INPUT: u32 = 32;
const V1: u32 = 64;
const V1_LIN_GAMMA: u32 = 128;
const MIRROR: u32 = 256;

impl TargetEffect for Glow {
    fn encode(
        &self,
        target: &mut dyn EffectTarget,
        params: &EffectParams<'_>,
        input: &GpuImage,
        output_roi: IRect,
    ) -> Result<GpuImage, RenderError> {
        let look = self.look(params);
        let grid = image_grid::grid_scale(params, input);
        // At a lower resolution footage still comes with all its pixels: the light of
        // small bright things is not the light of what is left of them.
        let texel = input.pixel_scale;
        let origin = [input.rect.x0, input.rect.y0].map(|v| f64::from(v) / texel);
        if texel >= 1.0
            && texel < grid
            && [texel, origin[0], origin[1]]
                .iter()
                .all(|v| v.fract() == 0.0)
        {
            let [width, height] = input.texel_size();
            let [x, y] = origin.map(|v| v as i32);
            let mut local = input.clone();
            local.rect = IRect::new(x, y, x + width as i32, y + height as i32);
            local.pixel_scale = 1.0;
            let low = |v: i32| (f64::from(v) * grid / texel).floor() as i32;
            let high = |v: i32| (f64::from(v) * grid / texel).ceil() as i32;
            let r = output_roi;
            let roi = IRect::new(low(r.x0), low(r.y0), high(r.x1), high(r.y1));
            let mut out = glow(target, &look, 1.0 / texel, &local, roi)?;
            out.rect = image_grid::pixel_rect(out.rect, texel);
            out.pixel_scale = texel;
            return Ok(out);
        }
        in_texel_space(target, params, input, output_roi, |target, input, roi| {
            glow(target, &look, params.scale, input, roi)
        })
    }
}

fn glow(
    target: &mut dyn EffectTarget,
    look: &Look,
    scale: f64,
    input: &GpuImage,
    roi: IRect,
) -> Result<GpuImage, RenderError> {
    let rt = gpu::runtime(target.gpu());
    let passes = Passes {
        rt: &rt,
        format: target.format(),
    };
    let mut flags = 0;
    for (flag, on) in [
        (SCREEN, look.screen),
        (UNMULT, look.unmult),
        (CUT, look.threshold > 0.0),
        (LUMINANCE, look.luminance),
        (INPUT, look.input_view),
        (V1, look.v1),
        (V1_LIN_GAMMA, look.linear_alpha_gamma),
        (MIRROR, look.compat_mirror),
    ] {
        flags |= if on { flag } else { 0 };
    }
    let soft = look.soft.min(look.threshold);
    let store = look.store as u32 as f32;
    let cut = if look.v1 {
        [look.threshold, look.soft, 0.0, 0.0]
    } else {
        [
            look.threshold - soft,
            look.threshold + soft,
            look.saturation.max(0.0),
            (-look.saturation).max(0.0),
        ]
    };
    let all = Step {
        flags,
        tone: [0.0, 0.0, 0.0, store],
        cut: cut.map(|v| v as f32),
        ..Step::default()
    };
    if look.input_view {
        return passes.run(target, "compose", roi, [Some(input), None, None], &all);
    }
    let plan = if look.v1 {
        weights::plan_v1(look.radius * scale)
    } else {
        weights::plan(look.radius * scale, look.quality)
    };
    let n = plan.own.len();
    let Blurs { shifts, levels } = blurs(plan.sigma, n, look);
    let turned = look.turned();
    let (sin, cos) = look.angle.to_radians().sin_cos();
    let r = |l: usize| levels[l - 1][0].reach.max(levels[l - 1][1].reach);
    // From a level to the next coarser one.
    let step = |l: usize| {
        let (a, b) = (shifts[l], shifts[l + 1]);
        [b[0] - a[0], b[1] - a[1]]
    };
    let ratio = |l: usize| step(l).map(|s| (1u32 << s) as f32);

    // Where there is light on each level (0: pixels), with two texels of nothing
    // around it (exact layer bounds in v1 Compatibility mirror mode), and how far it
    // reaches once blurred.
    let light: Vec<IRect> = (0..=n)
        .map(|l| {
            let pad = if l == 0 || look.compat_mirror { 0 } else { 2 };
            coarser(input.rect, shifts[l]).inflate(pad)
        })
        .collect();
    let mut glows = vec![roi; n + 1];
    let mut lights = vec![input.rect; n + 1];
    if look.compat_mirror {
        for l in 1..=n {
            glows[l] = some(light[l], roi);
            lights[l] = glows[l];
        }
    } else {
        let mut reach = vec![light[n].inflate(r(n) + 1); n + 1];
        for l in (1..n).rev() {
            let coarse = finer(reach[l + 1], step(l)).inflate(3);
            reach[l] = coarse.union(&light[l].inflate(r(l) + 1));
        }
        // What the output needs of each level: of the glow, and of its own light.
        for l in 1..=n {
            let wanted = coarser(glows[l - 1], step(l - 1)).inflate(2);
            glows[l] = some(wanted.intersect(&reach[l]), wanted);
        }
        for l in (1..=n).rev() {
            let mut wanted = glows[l].inflate(r(l));
            if l < n {
                wanted = wanted.union(&finer(lights[l + 1], step(l)).inflate(2));
            }
            lights[l] = some(wanted.intersect(&light[l]), glows[l]);
        }
    }

    let mut own: Vec<GpuImage> = Vec::with_capacity(n);
    for (below, rect) in lights[1..].iter().enumerate() {
        let (entry, from) = match own.last() {
            Some(finer) => ("reduce", finer),
            None if look.moved != [0.0; 3] => ("first_moved", input),
            None if shifts[1] != [1, 1] => ("first_axis", input),
            None => ("first", input),
        };
        let step = Step {
            values: [look.gamma as f32, 0.0, 0.0, 0.0],
            along: look.moved.map(|v| (v * scale) as f32),
            ratio: ratio(below),
            ..all
        };
        let image = passes.run(target, entry, *rect, [Some(from), None, None], &step)?;
        own.push(image);
    }
    let mut glow: Option<GpuImage> = None;
    for l in (1..=n).rev() {
        let light = &own[l - 1];
        let blur = &levels[l - 1];
        let along = |way: usize, along: [f64; 2]| Step {
            weights: [plan.own[l - 1] as f32, plan.sharp as f32],
            values: blur[way].middle,
            along: [along[0] as f32, along[1] as f32, 0.0],
            ratio: if l < n { ratio(l) } else { [2.0; 2] },
            taps: &blur[way].pairs,
            ..all
        };
        // (Turned, the first blur already spreads light every way.)
        let around = glows[l].inflate(r(l));
        let rows = match (look.compat_mirror, turned) {
            (true, _) => light.rect,
            (false, true) => around.intersect(&light.rect.inflate(r(l) + 1)),
            (false, false) => {
                let y = around.intersect(&light.rect);
                IRect::new(glows[l].x0, y.y0, glows[l].x1, y.y1)
            }
        };
        let rows = some(rows, light.rect);
        let step = along(0, [cos, sin]);
        let side = passes.run(target, "sideways", rows, [Some(light), None, None], &step)?;
        let (entry, sharp) = if l == 1 {
            ("finish", Some(light))
        } else {
            ("join", None)
        };
        let from = [Some(&side), glow.as_ref(), sharp];
        let step = along(1, [-sin, cos]);
        glow = Some(passes.run(target, entry, glows[l], from, &step)?);
    }
    let [inner, outer] = look.colors;
    let step = Step {
        values: [
            0.0,
            look.exposure as f32,
            (1.0 / look.gamma) as f32,
            look.source as f32,
        ],
        tint: [inner[0], inner[1], inner[2], look.tint_strength as f32],
        outer,
        tone: [
            look.tint as f32,
            look.tone as f32,
            look.tone_mix as f32,
            store,
        ],
        ratio: ratio(0),
        ..all
    };
    passes.run(
        target,
        "compose",
        roi,
        [Some(input), glow.as_ref(), None],
        &step,
    )
}

impl Glow {
    fn expanded_bounds(&self, look: &Look, scale: f64, rect: IRect) -> IRect {
        if rect.is_empty() {
            return rect;
        }
        let widths = look.widths.into_iter().fold(0.0, f64::max);
        let moved = look.moved.into_iter().fold(0.0, |a: f64, b| a.max(b.abs()));
        let (reach_factor, margin) = if look.v1 {
            (REACH_V1, MARGIN_V1)
        } else {
            (REACH, MARGIN)
        };
        let [x, y] = match look.turned() {
            true => [look.aspect[0].max(look.aspect[1]); 2],
            false => look.aspect,
        }
        .map(|size| {
            let reach = look.radius * reach_factor * size * widths + margin + moved;
            (reach * scale).ceil() as i32
        });
        IRect::new(rect.x0 - x, rect.y0 - y, rect.x1 + x, rect.y1 + y)
    }
}

impl Effect for Glow {
    fn def(&self) -> &EffectDef {
        &self.def
    }

    /// Around a shape or text there is nothing that glows.
    fn filters_transformed_vectors(&self, _instance: &RenderEffect) -> bool {
        true
    }

    fn output_bounds(&self, params: &EffectParams<'_>, input: IRect) -> IRect {
        if input.is_empty() {
            return input;
        }
        let look = self.look(params);
        if look.compat_mirror {
            return input;
        }
        self.expanded_bounds(&look, params.scale, input)
    }

    fn input_roi(&self, params: &EffectParams<'_>, output_roi: IRect) -> IRect {
        let look = self.look(params);
        self.expanded_bounds(&look, params.scale, output_roi)
    }

    fn render(
        &self,
        ctx: &mut EncodeContext<'_>,
        params: &EffectParams<'_>,
        input: &GpuImage,
        output_roi: IRect,
    ) -> Result<GpuImage, RenderError> {
        self.encode(ctx, params, input, output_roi)
    }
}

impl Effect for DeepGlow {
    fn def(&self) -> &EffectDef {
        &self.0.def
    }

    fn stand_in(&self, plugin: &EffectDef) -> Option<Arc<dyn Effect>> {
        Some(Arc::new(Self::of(plugin)?))
    }

    fn resolve_alias_by_keys(
        &self,
        instance: &RenderEffect,
        keys: &mut dyn FnMut(&[u32]) -> Vec<ParameterKeys>,
    ) -> Option<(Arc<dyn Effect>, RenderEffect)> {
        let controls = self.0.controls.as_ref()?;
        if !controls.draws(&instance.params, &keys(&controls.deciding)) {
            return None;
        }
        // (Its frames are not the plug-in's: they are kept under its own name.)
        let ours = RenderEffect {
            effect: DEEP_GLOW_ID.to_owned(),
            ..instance.clone()
        };
        Some((self.0.clone(), ours))
    }

    fn render(
        &self,
        ctx: &mut EncodeContext<'_>,
        params: &EffectParams<'_>,
        input: &GpuImage,
        output_roi: IRect,
    ) -> Result<GpuImage, RenderError> {
        self.0.encode(ctx, params, input, output_roi)
    }
}

impl TargetEffect for DeepGlow {
    fn encode(
        &self,
        target: &mut dyn EffectTarget,
        params: &EffectParams<'_>,
        input: &GpuImage,
        output_roi: IRect,
    ) -> Result<GpuImage, RenderError> {
        self.0.encode(target, params, input, output_roi)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use bae_gpu::transfer;
    use bae_gpu::wgpu;
    use bae_model::{EffectDef, EffectParamDef, ParamKind, PluginRef, PrimPath, Value};
    use bae_render::{Effect, EffectParams, GpuImage, IRect, ImageAlpha, RenderEffect};

    use super::*;
    use crate::Standalone;

    fn make_param(id: u32, name: &str, kind: ParamKind, default: Option<Value>) -> EffectParamDef {
        EffectParamDef {
            id,
            name: name.into(),
            match_name: None,
            kind,
            default,
            flags: Default::default(),
        }
    }

    fn slider(id: u32, name: &str, default: f64, max: f64) -> EffectParamDef {
        make_param(
            id,
            name,
            ParamKind::Slider {
                valid_min: 0.0,
                valid_max: max,
                slider_min: 0.0,
                slider_max: max,
                precision: 2,
                integer: false,
                display: "none".into(),
            },
            Some(Value::Float(default)),
        )
    }

    fn checkbox(id: u32, name: &str, default: bool) -> EffectParamDef {
        make_param(id, name, ParamKind::Checkbox, Some(Value::Bool(default)))
    }

    fn popup(id: u32, name: &str, options: &[&str], default: i64) -> EffectParamDef {
        make_param(
            id,
            name,
            ParamKind::Popup {
                options: options.iter().map(|s| (*s).to_owned()).collect(),
            },
            Some(Value::Int(default)),
        )
    }

    fn group_start(id: u32, name: &str) -> EffectParamDef {
        make_param(id, name, ParamKind::GroupStart, None)
    }

    fn group_end(id: u32) -> EffectParamDef {
        make_param(id, "", ParamKind::GroupEnd, None)
    }

    /// Full Deep Glow v1.6.6 (`PEDG`) parameter layout matching the installed plug-in.
    fn pedg_v1_def() -> EffectDef {
        EffectDef {
            match_name: "PEDG".into(),
            name: "Deep Glow".into(),
            category: "Plugin Everything".into(),
            plugin: Some(PluginRef {
                id: "com.bae.aex-compat".into(),
                version: "1.6.6".into(),
            }),
            params: vec![
                group_start(68, "About & Support"),
                make_param(69, "", ParamKind::Display, None),
                make_param(76, "Deep Glow v1.6.6", ParamKind::Button, None),
                popup(72, "Version", &["3.2.0 NVIDIA"], 1),
                popup(73, "Vendor", &["NVIDIA Corporation"], 1),
                popup(74, "Renderer", &["GPU"], 1),
                popup(75, "Shader Version", &["1.50"], 1),
                group_end(81),
                slider(1, "Radius", 500.0, 2000.0),
                slider(2, "Exposure", 1.0, 10.0),
                group_start(3, "Input"),
                slider(4, "Threshold", 0.0, 500.0),
                slider(5, "Threshold Smooth", 0.0, 100.0),
                group_start(58, "Mask"),
                make_param(56, "Layer", ParamKind::Layer, None),
                popup(57, "Mode", &["Alpha", "Luminance"], 1),
                checkbox(59, "Invert", false),
                group_end(60),
                group_end(6),
                group_start(7, "Style"),
                popup(8, "Blend Mode", &["Screen", "Add"], 1),
                checkbox(35, "Smooth Blending", false),
                slider(11, "Spread", 33.0, 100.0),
                group_start(42, "Gamma Correction"),
                checkbox(43, "Auto Detect Gamma", true),
                checkbox(9, "Gamma Correction", false),
                group_end(44),
                group_start(51, "Aspect Ratio"),
                slider(10, "Aspect Ratio", 1.0, 2.0),
                checkbox(52, "Enable Angle", false),
                make_param(
                    53,
                    "Aspect Angle",
                    ParamKind::Angle,
                    Some(Value::Float(0.0)),
                ),
                group_end(54),
                group_start(12, "Chromatic Aberration"),
                checkbox(13, "Enable", false),
                popup(
                    14,
                    "Channels",
                    &["Red & Green", "Red & Blue", "Green & Blue"],
                    2,
                ),
                slider(15, "Amount", 0.25, 100.0),
                group_end(16),
                group_start(36, "Tint"),
                checkbox(37, "Enable", false),
                make_param(
                    38,
                    "Color",
                    ParamKind::Color,
                    Some(Value::Color([1.0, 0.0, 0.0, 1.0])),
                ),
                popup(39, "Mode", &["Multiply", "Overlay", "Soft Light"], 1),
                slider(41, "Mix", 100.0, 100.0),
                group_end(40),
                group_start(46, "Steps"),
                checkbox(47, "Fixed Steps", false),
                slider(48, "Number of Steps", 1.0, 10000.0),
                group_end(49),
                group_end(17),
                group_start(18, "Quality"),
                slider(19, "Downsample", 80.0, 100.0),
                slider(20, "Steps Multiplier", 1.0, 3.0),
                checkbox(50, "Auto Iterations", true),
                slider(21, "Glow Iterations", 6.0, 10.0),
                popup(84, "Buffer Expansion", &["Auto", "Compatibility"], 1),
                slider(85, "Aux Expansion", 0.0, 2000.0),
                group_start(30, "Dither"),
                checkbox(31, "Enable Dither", true),
                checkbox(32, "Monochromatic", false),
                slider(33, "Amount", 50.0, 10000.0),
                group_end(34),
                group_end(22),
                popup(23, "View", &["Glow Input", "Final Render"], 2),
                slider(24, "Source Opacity", 100.0, 100.0),
                checkbox(25, "Unmult", true),
                popup(
                    55,
                    "Edge Behaviour",
                    &["Repeat", "Mirror Repeat", "Clamp to Edge", "None"],
                    2,
                ),
                group_start(65, "Debug"),
                checkbox(66, "Show Buffers", false),
                checkbox(88, "Draw Dimensions Comp UI", false),
                checkbox(86, "Output PreRender Rects", false),
                checkbox(87, "Output Buffer Dims", false),
                checkbox(89, "View Input (CPU)", false),
                slider(26, "Left", 0.0, 1000.0),
                slider(27, "Top", 0.0, 1000.0),
                slider(28, "Right", 0.0, 1000.0),
                slider(29, "Bottom", 0.0, 1000.0),
                group_end(67),
            ],
            thread_safe: true,
            gpu: false,
        }
    }

    fn upload_rgba_f32(
        gpu: &Arc<bae_gpu::GpuContext>,
        rect: IRect,
        data: &[[f32; 4]],
        format: wgpu::TextureFormat,
    ) -> GpuImage {
        let [w, h] = rect.size();
        let texture = gpu.device().create_texture(&wgpu::TextureDescriptor {
            label: Some("pedg_test_in"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: crate::IMAGE_USAGE,
            view_formats: &[],
        });
        let bytes: Vec<u8> = match format {
            wgpu::TextureFormat::Rgba32Float => data
                .iter()
                .flatten()
                .flat_map(|x| x.to_le_bytes())
                .collect(),
            wgpu::TextureFormat::Rgba16Float => data
                .iter()
                .flatten()
                .flat_map(|x| half::f16::from_f32(*x).to_le_bytes())
                .collect(),
            other => panic!("unsupported format {other:?}"),
        };
        transfer::upload_texture(
            gpu,
            &texture,
            transfer::TextureRegion::full(&texture),
            &bytes,
        )
        .unwrap();
        Standalone::image(texture, rect, ImageAlpha::Premultiplied)
    }

    fn download_rgba_f32(gpu: &Arc<bae_gpu::GpuContext>, image: &GpuImage) -> Vec<[f32; 4]> {
        let data = transfer::read_texture(gpu, &image.texture).unwrap();
        let [w, h] = image.texel_size();
        let (w, h) = (w as usize, h as usize);
        let mut out = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                let px = data.pixel(x as u32, y as u32);
                let c = match data.format {
                    wgpu::TextureFormat::Rgba32Float => std::array::from_fn(|k| {
                        f32::from_le_bytes(px[4 * k..4 * k + 4].try_into().unwrap())
                    }),
                    wgpu::TextureFormat::Rgba16Float => std::array::from_fn(|k| {
                        half::f16::from_le_bytes(px[2 * k..2 * k + 2].try_into().unwrap()).to_f32()
                    }),
                    other => panic!("unsupported format {other:?}"),
                };
                out.push(c);
            }
        }
        out
    }

    fn load_bin(path: &std::path::Path) -> Vec<[f32; 4]> {
        let bytes = std::fs::read(path).unwrap();
        bytes
            .as_chunks::<16>()
            .0
            .iter()
            .map(|c| {
                [
                    f32::from_le_bytes([c[0], c[1], c[2], c[3]]),
                    f32::from_le_bytes([c[4], c[5], c[6], c[7]]),
                    f32::from_le_bytes([c[8], c[9], c[10], c[11]]),
                    f32::from_le_bytes([c[12], c[13], c[14], c[15]]),
                ]
            })
            .collect()
    }

    fn save_side_by_side_png(
        path: &std::path::Path,
        w: u32,
        h: u32,
        ref_px: &[[f32; 4]],
        got_px: &[[f32; 4]],
    ) {
        let out_w = w * 3;
        let mut rgb = vec![0u8; (out_w * h * 3) as usize];
        let to_u8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        // Composite premultiplied RGBA over dark checkerboard for visual inspection.
        let over_bg = |c: [f32; 4], x: u32, y: u32| -> [u8; 3] {
            let bg = if ((x / 16) + (y / 16)).is_multiple_of(2) {
                0.08f32
            } else {
                0.14f32
            };
            let inv = (1.0 - c[3].clamp(0.0, 1.0)).max(0.0);
            [
                to_u8(c[0] + bg * inv),
                to_u8(c[1] + bg * inv),
                to_u8(c[2] + bg * inv),
            ]
        };
        for y in 0..h {
            for x in 0..w {
                let idx = (y * w + x) as usize;
                let r = ref_px[idx];
                let g = got_px[idx];
                let left = over_bg(r, x, y);
                let mid = over_bg(g, x, y);
                let diff = [
                    to_u8((g[0] - r[0]).abs() * 10.0),
                    to_u8((g[1] - r[1]).abs() * 10.0),
                    to_u8((g[2] - r[2]).abs() * 10.0),
                ];
                for (panel, px) in [(0, left), (1, mid), (2, diff)] {
                    let dst = ((y * out_w + panel * w + x) * 3) as usize;
                    rgb[dst..dst + 3].copy_from_slice(&px);
                }
            }
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        let file = std::fs::File::create(path).unwrap();
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), out_w, h);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().unwrap();
        writer.write_image_data(&rgb).unwrap();
    }

    #[test]
    fn pedg_v1_reference_pack_accuracy() {
        let Ok(ref_dir) = std::env::var("BAE_PEDG_REF_DIR") else {
            return;
        };
        let Some(gpu) = bae_gpu::testing::shared_context() else {
            return;
        };
        let ref_dir = PathBuf::from(ref_dir);
        let vis_dir = std::env::var("BAE_PEDG_VIS_DIR").ok().map(PathBuf::from);
        let manifest: serde_json::Value =
            serde_json::from_slice(&std::fs::read(ref_dir.join("manifest.json")).unwrap()).unwrap();
        let def = pedg_v1_def();
        let fx = DeepGlow::of(&def).expect("PEDG recognized");
        let controls = fx.0.controls.as_ref().unwrap();
        assert!(controls.is_v1());

        // Preload plates
        let plates: std::collections::HashMap<String, Vec<[f32; 4]>> =
            ["impulse", "text_bar", "hdr_ramp"]
                .into_iter()
                .map(|name| {
                    let p = load_bin(&ref_dir.join(format!("inputs/{name}.bin")));
                    (name.to_owned(), p)
                })
                .collect();

        let vis_cases = [
            "impulse_r200_8u",
            "bar_r200_8u",
            "bar_r500_8u",
            "bar_r800_8u",
            "bar_r1200_32f",
            "blend_add_32f",
            "thresh_t50_s50_32f",
            "aspect_0p5_ang35_32f",
            "aspect_2p0_32f",
            "tint_mul_100_32f",
            "tint_overlay_100_32f",
            "tint_softlight_100_32f",
            "hdr_r200_e05_32f",
            "gamma_auto_linear_32f",
            "gamma_manual_off_32f",
            "unmult_off_32f",
            "view_glow_input_32f",
            "bikeriders_rock_8u",
            "bikeriders_precomp_8u",
            "bikeriders_sub3d_8u",
        ];

        let mut worst_8u = (0.0f64, String::new());
        let mut worst_32f = (0.0f64, String::new());
        let mut sum_mean_8u = 0.0f64;
        let mut cnt_8u = 0usize;
        let mut sum_mean_32f = 0.0f64;
        let mut cnt_32f = 0usize;
        let mut fallback_ids = Vec::new();
        let mut bad_cases = Vec::new();

        for case in manifest["cases"].as_array().unwrap() {
            let id = case["id"].as_str().unwrap();
            let plate_name = case["plate"].as_str().unwrap();
            let depth = case["depth"].as_str().unwrap();
            let linear = case["linear"].as_bool().unwrap();
            let is_32f = depth == "32f";

            let mut params_vec: Vec<(u32, Value)> = Vec::new();
            if let Some(ov) = case["params_override"].as_object() {
                for (k, v) in ov {
                    let pid: u32 = k.split(':').next().unwrap().parse().unwrap();
                    let pdef = def.params.iter().find(|p| p.id == pid).unwrap();
                    let val = match &pdef.kind {
                        ParamKind::Checkbox => Value::Bool(v.as_bool().unwrap()),
                        ParamKind::Popup { .. } => Value::Int(v.as_i64().unwrap()),
                        ParamKind::Color => {
                            let arr = v.as_array().unwrap();
                            Value::Color([
                                arr[0].as_f64().unwrap(),
                                arr[1].as_f64().unwrap(),
                                arr[2].as_f64().unwrap(),
                                arr[3].as_f64().unwrap(),
                            ])
                        }
                        _ => Value::Float(v.as_f64().unwrap()),
                    };
                    params_vec.push((pid, val));
                }
            }
            // Also simulate explicit View = 2 ("Final Render") if not overridden
            if !params_vec.iter().any(|(pid, _)| *pid == 23) {
                params_vec.push((23, Value::Int(2)));
            }

            let draws = controls.draws(&params_vec, &[]);
            if !draws {
                fallback_ids.push(id.to_owned());
                eprintln!("FALLBACK | {id:35}");
                continue;
            }

            let inst = RenderEffect {
                path: PrimPath::new("/comps/main/layers/a/effects/fx").unwrap(),
                effect: "PEDG".into(),
                enabled: true,
                params: params_vec,
            };
            let ep = EffectParams {
                float: is_32f,
                linear,
                ..EffectParams::new(&inst)
            };
            let rect = IRect::from_size(512, 512);
            let got_bounds = fx.0.output_bounds(&ep, rect);
            let ref_bounds: [i32; 4] =
                serde_json::from_value(case["bounds_unasked"].clone()).unwrap();
            let ref_rect = IRect::new(ref_bounds[0], ref_bounds[1], ref_bounds[2], ref_bounds[3]);
            let bounds_ok = got_bounds.x0 <= ref_rect.x0
                && got_bounds.y0 <= ref_rect.y0
                && got_bounds.x1 >= ref_rect.x1
                && got_bounds.y1 >= ref_rect.y1;

            let format = if is_32f {
                wgpu::TextureFormat::Rgba32Float
            } else {
                wgpu::TextureFormat::Rgba16Float
            };
            let mut input_px = plates[plate_name].clone();
            if !is_32f {
                for px in &mut input_px {
                    for ch in px.iter_mut() {
                        *ch = ch.clamp(0.0, 1.0);
                    }
                }
            }
            let gpu_in = upload_rgba_f32(&gpu, rect, &input_px, format);
            let mut target = Standalone::new(gpu.clone(), format);
            let gpu_out = fx.encode(&mut target, &ep, &gpu_in, rect).unwrap();
            target.finish().unwrap();
            let got_px = download_rgba_f32(&gpu, &gpu_out);

            let ref_px = load_bin(&ref_dir.join(case["bin_file"].as_str().unwrap()));
            let mut diffs = Vec::with_capacity(ref_px.len() * 4);
            let mut sum = 0.0f64;
            let mut sum_rgb = 0.0f64;
            let mut max_d = 0.0f64;
            for (g, r) in got_px.iter().zip(&ref_px) {
                for c in 0..4 {
                    let d = (f64::from(g[c]) - f64::from(r[c])).abs() * 255.0;
                    sum += d;
                    if c < 3 {
                        sum_rgb += d;
                    }
                    if d > max_d {
                        max_d = d;
                    }
                    diffs.push(d);
                }
            }
            diffs.sort_by(|a, b| a.total_cmp(b));
            let mean = sum / (diffs.len() as f64);
            let mean_rgb = sum_rgb / ((ref_px.len() * 3) as f64);
            let p99 = diffs[(diffs.len() * 99) / 100];

            if is_32f {
                sum_mean_32f += mean;
                cnt_32f += 1;
                if mean > worst_32f.0 {
                    worst_32f = (mean, id.to_owned());
                }
            } else {
                sum_mean_8u += mean;
                cnt_8u += 1;
                if mean > worst_8u.0 {
                    worst_8u = (mean, id.to_owned());
                }
            }
            if mean > 3.0 {
                bad_cases.push((id.to_owned(), mean, p99, max_d));
            }
            let btag = if bounds_ok { "ok" } else { "BOUNDS!" };
            eprintln!(
                "GPU      | {id:32} | {depth:3} | mean={mean:5.3} rgb={mean_rgb:5.3} p99={p99:5.2} max={max_d:6.2} | b={btag} got=[{},{},{},{}] ref={ref_bounds:?}",
                got_bounds.x0, got_bounds.y0, got_bounds.x1, got_bounds.y1
            );

            if let Some(vdir) = &vis_dir
                && vis_cases.contains(&id)
            {
                save_side_by_side_png(&vdir.join(format!("{id}.png")), 512, 512, &ref_px, &got_px);
            }
        }

        eprintln!("\n=== SUMMARY ===");
        eprintln!(
            "8u  ({cnt_8u} cases): avg_mean={:.3}/255, worst={:.3}/255 ({})",
            sum_mean_8u / cnt_8u.max(1) as f64,
            worst_8u.0,
            worst_8u.1
        );
        eprintln!(
            "32f ({cnt_32f} cases): avg_mean={:.3}/255, worst={:.3}/255 ({})",
            sum_mean_32f / cnt_32f.max(1) as f64,
            worst_32f.0,
            worst_32f.1
        );
        eprintln!("Fallbacks ({}): {:?}", fallback_ids.len(), fallback_ids);
        eprintln!("Cases > 3.0/255 ({}): {:?}", bad_cases.len(), bad_cases);

        // 4K GPU steady-state benchmark (3840x2160, R=400, E=0.2, Compat & Auto,
        // reusing one Standalone texture pool just like benches/effects.rs).
        let rect_4k = IRect::from_size(3840, 2160);
        let data_4k = vec![[0.5f32, 0.4, 0.3, 1.0]; (3840 * 2160) as usize];
        let img_4k_16 = upload_rgba_f32(&gpu, rect_4k, &data_4k, wgpu::TextureFormat::Rgba16Float);
        for (label, buf_exp) in [("4K 16f R=400 Auto", 1i64), ("4K 16f R=400 Compat", 2i64)] {
            let inst_4k = RenderEffect {
                path: PrimPath::new("/comps/main/layers/a/effects/fx").unwrap(),
                effect: "PEDG".into(),
                enabled: true,
                params: vec![
                    (1, Value::Float(400.0)),
                    (2, Value::Float(0.2)),
                    (84, Value::Int(buf_exp)),
                    (23, Value::Int(2)),
                ],
            };
            let ep_4k = EffectParams {
                float: false,
                ..EffectParams::new(&inst_4k)
            };
            let mut target = Standalone::new(gpu.clone(), wgpu::TextureFormat::Rgba16Float);
            for _ in 0..3 {
                let _ = fx.encode(&mut target, &ep_4k, &img_4k_16, rect_4k).unwrap();
                target.finish().unwrap();
            }
            let iters = 20u32;
            let t0 = std::time::Instant::now();
            for _ in 0..iters {
                let _ = fx.encode(&mut target, &ep_4k, &img_4k_16, rect_4k).unwrap();
                target.submit();
            }
            target.finish().unwrap();
            let ms_per_frame = t0.elapsed().as_secs_f64() * 1000.0 / f64::from(iters);
            eprintln!("{label} steady-state GPU time: {ms_per_frame:.2} ms/f ({iters} frames)");
        }

        assert!(
            bad_cases.is_empty(),
            "Some supported PEDG v1 cases exceeded 3.0/255 mean diff: {bad_cases:?}"
        );
    }

    #[test]
    fn pedg_v1_bounds_and_weight_continuity() {
        let def = pedg_v1_def();
        let fx = DeepGlow::of(&def).unwrap();
        let rect = IRect::from_size(512, 512);
        let mk = |params: Vec<(u32, Value)>| RenderEffect {
            path: PrimPath::new("/comps/main/layers/a/effects/fx").unwrap(),
            effect: "PEDG".into(),
            enabled: true,
            params,
        };
        // Auto mode expands ~R/2 + 16; Compatibility mode keeps bounds unexpanded.
        let inst_auto = mk(vec![(1, Value::Float(400.0)), (84, Value::Int(1))]);
        assert_eq!(
            fx.0.output_bounds(&EffectParams::new(&inst_auto), rect),
            IRect::new(-216, -216, 728, 728)
        );
        let inst_compat = mk(vec![(1, Value::Float(400.0)), (84, Value::Int(2))]);
        assert_eq!(
            fx.0.output_bounds(&EffectParams::new(&inst_compat), rect),
            rect
        );
        // input_roi still expands in Compatibility mode so tiled rendering stays accurate.
        assert_eq!(
            fx.0.input_roi(&EffectParams::new(&inst_compat), rect),
            IRect::new(-216, -216, 728, 728)
        );

        // Weight table transitions are continuous in sigma, sharp, and existing level weights.
        for r in [12.0, 50.0, 100.0, 200.0, 500.0, 800.0] {
            let below = weights::plan_v1(r - 1e-4);
            let above = weights::plan_v1(r + 1e-4);
            assert_eq!(below.own.len() + 1, above.own.len(), "at R={r}");
            assert!(
                (below.sigma - above.sigma).abs() < 0.01,
                "sigma jump at R={r}: {} vs {}",
                below.sigma,
                above.sigma
            );
            assert!(
                (below.sharp - above.sharp).abs() < 0.01,
                "sharp jump at R={r}: {} vs {}",
                below.sharp,
                above.sharp
            );
            assert!(above.own.last().copied().unwrap_or(1.0) < 0.01, "at R={r}");
        }
    }

    #[test]
    fn pedg_v1_scale_invariance_and_modes_gpu() {
        let Some(gpu) = bae_gpu::testing::shared_context() else {
            return;
        };
        let def = pedg_v1_def();
        let fx = DeepGlow::of(&def).unwrap();
        let fmt = wgpu::TextureFormat::Rgba32Float;
        // Build a synthetic 256x256 plate with white bar and colored square.
        let make_plate = |size: u32| -> Vec<[f32; 4]> {
            let mut out = vec![[0.0f32; 4]; (size * size) as usize];
            for y in 0..size {
                for x in 0..size {
                    let fx_n = x as f32 / size as f32;
                    let fy_n = y as f32 / size as f32;
                    let px = if (0.15..0.85).contains(&fx_n) && (0.20..0.32).contains(&fy_n) {
                        [1.0, 1.0, 1.0, 1.0]
                    } else if (0.25..0.55).contains(&fx_n) && (0.50..0.75).contains(&fy_n) {
                        [1.0, 0.35, 0.15, 1.0]
                    } else {
                        [0.0; 4]
                    };
                    out[(y * size + x) as usize] = px;
                }
            }
            out
        };
        let full_px = make_plate(256);
        let half_px = make_plate(128);
        let quarter_px = make_plate(64);

        for (label, buf_exp) in [("auto", 1i64), ("compat", 2i64)] {
            let inst = RenderEffect {
                path: PrimPath::new("/comps/main/layers/a/effects/fx").unwrap(),
                effect: "PEDG".into(),
                enabled: true,
                params: vec![
                    (1, Value::Float(200.0)),
                    (2, Value::Float(0.6)),
                    (4, Value::Float(50.0)),
                    (5, Value::Float(50.0)),
                    (84, Value::Int(buf_exp)),
                    (23, Value::Int(2)),
                ],
            };
            let run_scale = |size: u32, px: &[[f32; 4]], scale: f64| {
                let rect = IRect::from_size(size, size);
                let mut gpu_in = upload_rgba_f32(&gpu, rect, px, fmt);
                gpu_in.rect = IRect::from_size(256, 256);
                gpu_in.pixel_scale = 1.0 / scale;
                let ep = EffectParams {
                    scale,
                    float: true,
                    ..EffectParams::new(&inst)
                };
                let mut target = Standalone::new(gpu.clone(), fmt);
                let out = fx.encode(&mut target, &ep, &gpu_in, rect).unwrap();
                target.finish().unwrap();
                download_rgba_f32(&gpu, &out)
            };
            let full = run_scale(256, &full_px, 1.0);
            for (sname, size, px, scale) in [
                ("half", 128u32, &half_px, 0.5),
                ("quarter", 64u32, &quarter_px, 0.25),
            ] {
                let got = run_scale(size, px, scale);
                let step = (256 / size) as usize;
                let mut sum = 0.0f64;
                for y in 0..size as usize {
                    for x in 0..size as usize {
                        // Box-average corresponding step x step block of full-res output.
                        let mut avg = [0.0f64; 4];
                        for dy in 0..step {
                            for dx in 0..step {
                                let p = full[(y * step + dy) * 256 + (x * step + dx)];
                                for c in 0..4 {
                                    avg[c] += f64::from(p[c]) / ((step * step) as f64);
                                }
                            }
                        }
                        let g = got[y * size as usize + x];
                        for c in 0..4 {
                            sum += (f64::from(g[c]) - avg[c]).abs() * 255.0;
                        }
                    }
                }
                let mean = sum / f64::from(size * size * 4);
                assert!(
                    mean < 3.5,
                    "PEDG v1 {label} {sname} scale diff too high: mean={mean:.3}/255"
                );
            }
        }

        // Verify extreme 1D aspect ratios keep full resolution on the zero-blur axis
        // via `first_axis` without 2x vertical/horizontal downsample haloing.
        for (aspect_val, want_shift1) in [(2.0f64, [1u32, 0]), (0.0f64, [0, 1])] {
            let inst = RenderEffect {
                path: PrimPath::new("/comps/main/layers/a/effects/fx").unwrap(),
                effect: "PEDG".into(),
                enabled: true,
                params: vec![
                    (1, Value::Float(200.0)),
                    (2, Value::Float(1.0)),
                    (10, Value::Float(aspect_val)),
                    (23, Value::Int(2)),
                ],
            };
            let ep = EffectParams {
                scale: 1.0,
                float: true,
                ..EffectParams::new(&inst)
            };
            let look = fx.0.look(&ep);
            let plan = weights::plan_v1(look.radius);
            let b = blurs(plan.sigma, plan.own.len(), &look);
            assert_eq!(b.shifts[1], want_shift1, "aspect={aspect_val}");

            let rect = IRect::from_size(256, 256);
            let gpu_in = upload_rgba_f32(&gpu, rect, &full_px, fmt);
            let mut target = Standalone::new(gpu.clone(), fmt);
            let out = fx.encode(&mut target, &ep, &gpu_in, rect).unwrap();
            target.finish().unwrap();
            let px = download_rgba_f32(&gpu, &out);
            if aspect_val > 1.5 {
                // Horizontal streak only: rows well above the white bar (y=51..81) must stay dark.
                let above = px[40 * 256 + 128][0];
                let streak = px[64 * 256 + 16][0];
                assert!(above < 1e-4, "unexpected vertical bleed at y=40: {above}");
                assert!(streak > 0.1, "missing horizontal streak at x=16: {streak}");
            }
        }
    }
}
