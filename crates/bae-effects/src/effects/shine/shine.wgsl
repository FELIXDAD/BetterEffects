// Radial volumetric light rays for Trapcode Shine (`bae.effects/shine`).
//
// Pass 1 (`sweep_scalar` or `sweep_rgba`):
//   1 thread per angular ray k in [0, n_theta). Sweeps outward from r_start to r_end
//   using a causal first-order radial IIR recurrence whose weight follows the
//   distance-dependent zoom-ray decay:
//     w(r) = (1 - 0.5 * (r / diag) * smoothstep(0, 1, ray_len))
//            / (1 + (0.1 * ray_len + 0.001 * min(ray_len, 1)) * r)
//   Stores ray samples in angle-major order `polar[r_idx * n_theta + k]` for coalesced
//   writes across each workgroup.
//
// Pass 2 (`compose`):
//   1 thread per output pixel. Samples the polar ray field bilinearly (or evaluates the
//   pre-processed source directly when Ray Length == 0), applies Boost Light and Colorize
//   (None, One Color, 3-Color Gradient, 5-Color Gradient), and composites over Source
//   with Source Opacity, Shine Opacity, and the selected Blend Mode.

struct ShineUniform {
    // Output ROI: x0, y0, width, height (render texels).
    dst: vec4<i32>,
    // Input image rect: x0, y0, width, height (render texels).
    src: vec4<i32>,
    // Input texture origin (xy); input alpha mode (0 premul, 1 straight, 2 opaque) (z);
    // output Store mode (0 Cut, 1 All/32f, 2 Whole8, 3 Whole16) (w).
    origin: vec4<u32>,
    // Polar grid: n_theta (x), r_start (y), r_store_start (z), r_steps (w).
    polar: vec4<u32>,
    // colorize (0 None, 1 One, 2 3-Color, 3 5-Color),
    // base_on  (0 Lightness, 1 Luminance, 2 Alpha, 4 Red, 5 Green, 6 Blue),
    // blend    (0 None, 1 Normal, 2 Add, 3 Multiply, 4 Screen, 5 Overlay,
    //           6 SoftLight, 7 HardLight, 8 Darken, 9 Lighten, 10 Behind),
    // flags    (bit 0: full_circle, bit 1: use_mask, bit 2: is_float_32, bit 3: has_rays).
    modes: vec4<u32>,
    // source (xy in render texels), diag (z), ray_len (w).
    ray: vec4<f32>,
    // theta_start (x), theta_step (y), r_stride (z), boost_light (w).
    grid: vec4<f32>,
    // threshold (0..1), mask_radius (texels), mask_feather (texels), r_end (as f32).
    pre: vec4<f32>,
    // source_opacity (0..1), shine_opacity (0..1), pad, pad.
    opacity: vec4<f32>,
    c_hi: vec4<f32>,
    c_mid_hi: vec4<f32>,
    c_mid: vec4<f32>,
    c_mid_lo: vec4<f32>,
    c_shad: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: ShineUniform;
@group(0) @binding(1) var picture: texture_2d<f32>;
@group(0) @binding(2) var linear_clamp: sampler;
@group(0) @binding(3) var out: texture_storage_2d<WORKING_FORMAT, write>;
@group(0) @binding(4) var<storage, read_write> polar: array<f32>;

const TAU: f32 = 6.283185307179586;

// Load a texel of `picture` as premultiplied RGBA, zero outside `u.src`.
fn load_premul(q: vec2<i32>) -> vec4<f32> {
    if q.x < 0 || q.y < 0 || q.x >= u.src.z || q.y >= u.src.w {
        return vec4<f32>(0.0);
    }
    let c = textureLoad(picture, vec2<u32>(q) + u.origin.xy, 0);
    if u.origin.z == 2u {
        return vec4<f32>(c.rgb, 1.0);
    }
    if u.origin.z == 1u {
        return vec4<f32>(c.rgb * c.a, c.a);
    }
    return c;
}

// Bilinearly sample `picture` at render-texel coordinate `p` (pixel (x, y) center is x+0.5, y+0.5),
// returning premultiplied RGBA with transparent border outside `u.src`.
fn sample_premul(p: vec2<f32>) -> vec4<f32> {
    let local = p - vec2<f32>(u.src.xy);
    let size = vec2<f32>(u.src.zw);
    if local.x <= -0.5 || local.y <= -0.5 || local.x >= size.x + 0.5 || local.y >= size.y + 0.5 {
        return vec4<f32>(0.0);
    }
    // Straight inputs cannot be linearly filtered before premultiplying without color fringe;
    // do manual bilinear in premultiplied space for Straight or when origin != (0,0) / border.
    if u.origin.z == 0u && u.origin.x == 0u && u.origin.y == 0u {
        let dims = vec2<f32>(textureDimensions(picture));
        let inside = saturate(min(local, size - local) + 0.5);
        let at = clamp(local, vec2<f32>(0.5), size - 0.5) / dims;
        return textureSampleLevel(picture, linear_clamp, at, 0.0) * (inside.x * inside.y);
    }
    let f = local - 0.5;
    let i0 = vec2<i32>(floor(f));
    let t = f - vec2<f32>(i0);
    let c00 = load_premul(i0);
    let c10 = load_premul(i0 + vec2<i32>(1, 0));
    let c01 = load_premul(i0 + vec2<i32>(0, 1));
    let c11 = load_premul(i0 + vec2<i32>(1, 1));
    return mix(mix(c00, c10, t.x), mix(c01, c11, t.x), t.y);
}

fn mask_factor(r: f32) -> f32 {
    if (u.modes.w & 2u) == 0u {
        return 1.0;
    }
    let half_f = 0.5 * u.pre.z;
    if half_f <= 1e-5 {
        return select(0.0, 1.0, r <= u.pre.y);
    }
    let t = saturate((r - (u.pre.y - half_f)) / u.pre.z);
    return 1.0 - t * t * (3.0 - 2.0 * t);
}

// Extract the scalar channel selected by `Base On...` from premultiplied RGBA.
fn base_scalar(c: vec4<f32>) -> f32 {
    switch u.modes.y {
        case 0u: { // Lightness: (R+G+B)/3 * alpha
            return (c.r + c.g + c.b) * (1.0 / 3.0);
        }
        case 1u: { // Luminance: calibrated Trapcode Shine weights (117/385, 204/385, 64/385)
            return dot(c.rgb, vec3<f32>(0.3038961, 0.5298701, 0.1662338));
        }
        case 2u: { // Alpha
            return c.a;
        }
        case 4u: { // Red
            return c.r;
        }
        case 5u: { // Green
            return c.g;
        }
        case 6u: { // Blue
            return c.b;
        }
        default: {
            return (c.r + c.g + c.b) * (1.0 / 3.0);
        }
    }
}

fn preprocess_scalar(p: vec2<f32>, r: f32) -> f32 {
    let m = mask_factor(r);
    if m <= 0.0 {
        return 0.0;
    }
    var v = max(0.0, base_scalar(sample_premul(p)));
    if u.pre.x > 0.0 && v < u.pre.x {
        v = 0.0;
    }
    return v * m;
}

fn preprocess_rgba(p: vec2<f32>, r: f32) -> vec4<f32> {
    let m = mask_factor(r);
    if m <= 0.0 {
        return vec4<f32>(0.0);
    }
    var c = sample_premul(p);
    if u.pre.x > 0.0 && base_scalar(c) < u.pre.x {
        c = vec4<f32>(0.0);
    }
    return c * m;
}

fn ray_weight(r: f32) -> f32 {
    let ray_len = u.ray.w;
    if ray_len <= 0.0 || r <= 0.0 {
        return 1.0;
    }
    let t = saturate(ray_len);
    let smooth_t = t * t * (3.0 - 2.0 * t);
    let num = max(0.05, 1.0 - 0.5 * (r / u.ray.z) * smooth_t);
    let den = 1.0 + (0.1 * ray_len + 0.001 * t) * r;
    return clamp(num / den, 0.0, 1.0);
}

@compute @workgroup_size(64, 1, 1)
fn sweep_scalar(@builtin(global_invocation_id) id: vec3<u32>) {
    let k = id.x;
    let n_theta = u.polar.x;
    if k >= n_theta {
        return;
    }
    let theta = u.grid.x + f32(k) * u.grid.y;
    let dir = vec2<f32>(cos(theta), sin(theta));
    let r_start = u.polar.y;
    let r_store_start = u.polar.z;
    let r_steps = u.polar.w;
    let stride = max(1u, u32(round(u.grid.z)));
    let r_end = r_store_start + (r_steps - 1u) * stride;

    var acc: f32 = 0.0;
    for (var r_i = r_start; r_i <= r_end; r_i = r_i + 1u) {
        let r = f32(r_i);
        let v = preprocess_scalar(u.ray.xy + dir * r, r);
        let w = ray_weight(r);
        acc = select(mix(acc, v, w), v, r_i == 0u);
        if r_i >= r_store_start {
            let rel = r_i - r_store_start;
            if (rel % stride) == 0u {
                let r_idx = rel / stride;
                if r_idx < r_steps {
                    polar[r_idx * n_theta + k] = acc;
                }
            }
        }
    }
}

@compute @workgroup_size(64, 1, 1)
fn sweep_rgba(@builtin(global_invocation_id) id: vec3<u32>) {
    let k = id.x;
    let n_theta = u.polar.x;
    if k >= n_theta {
        return;
    }
    let theta = u.grid.x + f32(k) * u.grid.y;
    let dir = vec2<f32>(cos(theta), sin(theta));
    let r_start = u.polar.y;
    let r_store_start = u.polar.z;
    let r_steps = u.polar.w;
    let stride = max(1u, u32(round(u.grid.z)));
    let r_end = r_store_start + (r_steps - 1u) * stride;

    var acc = vec4<f32>(0.0);
    for (var r_i = r_start; r_i <= r_end; r_i = r_i + 1u) {
        let r = f32(r_i);
        let v = preprocess_rgba(u.ray.xy + dir * r, r);
        let w = ray_weight(r);
        acc = select(mix(acc, v, w), v, r_i == 0u);
        if r_i >= r_store_start {
            let rel = r_i - r_store_start;
            if (rel % stride) == 0u {
                let r_idx = rel / stride;
                if r_idx < r_steps {
                    let base = (r_idx * n_theta + k) * 4u;
                    polar[base] = acc.r;
                    polar[base + 1u] = acc.g;
                    polar[base + 2u] = acc.b;
                    polar[base + 3u] = acc.a;
                }
            }
        }
    }
}

fn read_polar_rgba(r_idx: u32, k: u32) -> vec4<f32> {
    let base = (r_idx * u.polar.x + k) * 4u;
    return vec4<f32>(polar[base], polar[base + 1u], polar[base + 2u], polar[base + 3u]);
}

fn polar_indices(pos: vec2<f32>) -> vec4<f32> {
    let d = pos - u.ray.xy;
    let r = length(d);
    let rf = clamp((r - f32(u.polar.z)) / u.grid.z, 0.0, f32(u.polar.w - 1u));
    var ang = atan2(d.y, d.x) - u.grid.x;
    if (u.modes.w & 1u) != 0u {
        // Full circle: wrap into [0, TAU)
        ang = ang - floor(ang / TAU) * TAU;
        let kf = ang / u.grid.y;
        return vec4<f32>(rf, kf, r, 1.0);
    }
    // Wedge: unwrap relative to theta_start into [-PI, PI] then map to [0, n_theta - 1]
    ang = ang - round(ang / TAU) * TAU;
    if ang < 0.0 {
        ang = ang + TAU;
    }
    let kf = clamp(ang / u.grid.y, 0.0, f32(u.polar.x - 1u));
    return vec4<f32>(rf, kf, r, 0.0);
}

fn sample_polar_scalar(pos: vec2<f32>) -> f32 {
    let idx = polar_indices(pos);
    let r0 = u32(floor(idx.x));
    let r1 = min(r0 + 1u, u.polar.w - 1u);
    let fr = idx.x - f32(r0);
    let n_theta = u.polar.x;
    var k0: u32;
    var k1: u32;
    var fk: f32;
    if idx.w > 0.5 {
        let kf = idx.y;
        let ki = u32(floor(kf));
        k0 = ki % n_theta;
        k1 = (ki + 1u) % n_theta;
        fk = kf - floor(kf);
    } else {
        k0 = min(u32(floor(idx.y)), n_theta - 1u);
        k1 = min(k0 + 1u, n_theta - 1u);
        fk = idx.y - f32(k0);
    }
    let v00 = polar[r0 * n_theta + k0];
    let v10 = polar[r0 * n_theta + k1];
    let v01 = polar[r1 * n_theta + k0];
    let v11 = polar[r1 * n_theta + k1];
    return mix(mix(v00, v10, fk), mix(v01, v11, fk), fr);
}

fn sample_polar_rgba(pos: vec2<f32>) -> vec4<f32> {
    let idx = polar_indices(pos);
    let r0 = u32(floor(idx.x));
    let r1 = min(r0 + 1u, u.polar.w - 1u);
    let fr = idx.x - f32(r0);
    let n_theta = u.polar.x;
    var k0: u32;
    var k1: u32;
    var fk: f32;
    if idx.w > 0.5 {
        let kf = idx.y;
        let ki = u32(floor(kf));
        k0 = ki % n_theta;
        k1 = (ki + 1u) % n_theta;
        fk = kf - floor(kf);
    } else {
        k0 = min(u32(floor(idx.y)), n_theta - 1u);
        k1 = min(k0 + 1u, n_theta - 1u);
        fk = idx.y - f32(k0);
    }
    let v00 = read_polar_rgba(r0, k0);
    let v10 = read_polar_rgba(r0, k1);
    let v01 = read_polar_rgba(r1, k0);
    let v11 = read_polar_rgba(r1, k1);
    return mix(mix(v00, v10, fk), mix(v01, v11, fk), fr);
}

fn ramp_3color(v: f32) -> vec3<f32> {
    // Calibrated stops: Shadows <= 60/255, Midtones at 200/255, Highlights at 255/255.
    let s0 = 60.0 / 255.0;
    let s1 = 200.0 / 255.0;
    if v <= s0 {
        return u.c_shad.rgb;
    }
    if v <= s1 {
        let t = (v - s0) / (s1 - s0);
        return mix(u.c_shad.rgb, u.c_mid.rgb, t);
    }
    let t = saturate((v - s1) / (1.0 - s1));
    return mix(u.c_mid.rgb, u.c_hi.rgb, t);
}

fn ramp_5color(v: f32) -> vec3<f32> {
    // Calibrated stops: 50, 120, 160, 220, 255 out of 255.
    let s0 = 50.0 / 255.0;
    let s1 = 120.0 / 255.0;
    let s2 = 160.0 / 255.0;
    let s3 = 220.0 / 255.0;
    if v <= s0 {
        return u.c_shad.rgb;
    }
    if v <= s1 {
        return mix(u.c_shad.rgb, u.c_mid_lo.rgb, (v - s0) / (s1 - s0));
    }
    if v <= s2 {
        return mix(u.c_mid_lo.rgb, u.c_mid.rgb, (v - s1) / (s2 - s1));
    }
    if v <= s3 {
        return mix(u.c_mid.rgb, u.c_mid_hi.rgb, (v - s2) / (s3 - s2));
    }
    return mix(u.c_mid_hi.rgb, u.c_hi.rgb, saturate((v - s3) / (1.0 - s3)));
}

fn overlay_ch(b: f32, s: f32) -> f32 {
    return select(1.0 - 2.0 * (1.0 - b) * (1.0 - s), 2.0 * b * s, b < 0.5);
}

fn soft_light_ch(b: f32, s: f32) -> f32 {
    if s <= 0.5 {
        return b - (1.0 - 2.0 * s) * b * (1.0 - b);
    }
    let d = select(sqrt(max(0.0, b)), ((16.0 * b - 12.0) * b + 4.0) * b, b <= 0.25);
    return b + (2.0 * s - 1.0) * (d - b);
}

fn blend_channel(b: f32, s: f32, mode: u32, is_float: bool) -> f32 {
    switch mode {
        case 1u: { return s; } // Normal
        case 2u: { return b + s; } // Add
        case 3u: { return b * s; } // Multiply
        case 4u: { // Screen (acts as Add in 32-bit float in Trapcode Shine)
            return select(b + s - b * s, b + s, is_float);
        }
        case 5u: { return overlay_ch(b, s); } // Overlay
        case 6u: { return soft_light_ch(b, s); } // Soft Light
        case 7u: { return overlay_ch(s, b); } // Hard Light
        case 8u: { return min(b, s); } // Darken
        case 9u: { return max(b, s); } // Lighten
        default: { return s; }
    }
}

@compute @workgroup_size(8, 8)
fn compose(@builtin(global_invocation_id) id: vec3<u32>) {
    let pixel = vec2<i32>(id.xy);
    if any(pixel >= u.dst.zw) {
        return;
    }
    let layer_px = u.dst.xy + pixel;
    let pos = vec2<f32>(layer_px) + 0.5;
    let is_float = (u.modes.w & 4u) != 0u;
    let has_rays = (u.modes.w & 8u) != 0u;
    let boost = u.grid.w;

    var shine_rgb = vec3<f32>(0.0);
    var shine_a = 0.0;

    if u.modes.x == 0u {
        // Colorize: None
        var ray_p: vec4<f32>;
        if has_rays {
            ray_p = sample_polar_rgba(pos);
        } else {
            ray_p = preprocess_rgba(pos, length(pos - u.ray.xy));
        }
        shine_a = saturate(ray_p.a) * u.opacity.y;
        let straight = select(vec3<f32>(0.0), ray_p.rgb / max(ray_p.a, 1e-6), ray_p.a > 1e-6);
        shine_rgb = select(straight, straight * exp(0.15 * boost), is_float);
    } else {
        // Scalar Colorize: One Color (1), 3-Color (2), 5-Color (3)
        var v: f32;
        if has_rays {
            v = sample_polar_scalar(pos);
        } else {
            v = preprocess_scalar(pos, length(pos - u.ray.xy));
        }
        v = max(0.0, v);
        var ramp_v = v;
        var rgb_mul = 1.0;
        if is_float {
            rgb_mul = exp(0.15 * boost);
        } else {
            // Calibrated 8/16-bit Boost Light curve: exact v + boost * 0.6204 * v^2 * (1 - v)
            let vc = saturate(v);
            ramp_v = saturate(vc + boost * 0.6204 * vc * vc * (1.0 - vc));
        }
        if u.modes.x == 1u {
            shine_rgb = u.c_mid.rgb * rgb_mul;
        } else if u.modes.x == 2u {
            shine_rgb = ramp_3color(ramp_v) * rgb_mul;
        } else {
            shine_rgb = ramp_5color(ramp_v) * rgb_mul;
        }
        shine_a = saturate(ramp_v) * u.opacity.y;
    }

    // Source pixel at `layer_px`.
    let src_p = load_premul(layer_px - u.src.xy);
    let src_a = saturate(src_p.a) * u.opacity.x;
    let src_rgb = select(vec3<f32>(0.0), src_p.rgb / max(src_p.a, 1e-6), src_p.a > 1e-6);

    var out_premul: vec4<f32>;
    let bm = u.modes.z;
    if bm == 0u {
        // Blend Mode = None: shine only
        out_premul = vec4<f32>(shine_rgb * shine_a, shine_a);
    } else if bm == 10u {
        // Behind: source over shine
        let out_a = src_a + shine_a * (1.0 - src_a);
        let rgb_p = src_rgb * src_a + shine_rgb * shine_a * (1.0 - src_a);
        out_premul = vec4<f32>(rgb_p, out_a);
    } else if bm == 2u || (bm == 4u && is_float) {
        // Add (and 32-bit float Screen): additive premul RGB with Porter-Duff union alpha
        let out_a = src_a + shine_a * (1.0 - src_a);
        let rgb_p = src_rgb * src_a + shine_rgb * shine_a;
        out_premul = vec4<f32>(rgb_p, out_a);
    } else {
        // Standard Porter-Duff blend mode compositing
        let out_a = src_a + shine_a * (1.0 - src_a);
        let blended = vec3<f32>(
            blend_channel(src_rgb.r, shine_rgb.r, bm, is_float),
            blend_channel(src_rgb.g, shine_rgb.g, bm, is_float),
            blend_channel(src_rgb.b, shine_rgb.b, bm, is_float),
        );
        let rgb_p = shine_rgb * (shine_a * (1.0 - src_a))
            + src_rgb * (src_a * (1.0 - shine_a))
            + blended * (src_a * shine_a);
        out_premul = vec4<f32>(rgb_p, out_a);
    }

    textureStore(out, vec2<u32>(pixel), fx_stored(out_premul, u.origin.w));
}
