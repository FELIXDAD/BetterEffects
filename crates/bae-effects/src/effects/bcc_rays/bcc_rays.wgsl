// Radial volumetric light rays with animated procedural ray texture for
// BorisFX BCC Rays Textured OBSOLETE (`bae.effects/bcc-rays-textured`).
//
// Pass 1 (`sweep_scalar` or `sweep_rgba`):
//   1 thread per angular ray k in [0, n_theta). Sweeps outward from r_start to r_end
//   using a causal radial recurrence with Gaussian distance falloff:
//     w_off(r) = w0 * exp(-c_dec * max(0, r_full - r0_full)^2)
//   When Texture Mode == On and r_full < tex_radius + tex_falloff, a clean-room 3D
//   ridged gradient noise field modulates w(r) smoothly inside the texture envelope.
//   On rising edges (s > acc), an asymmetric quadratic buildup term matches the
//   reference plugin's radial accumulation behavior across all ray lengths and
//   offscreen light source distances.
//
// Pass 2 (`compose`):
//   1 thread per output pixel. In Texture Mode == View, outputs the procedural noise
//   field directly. Otherwise samples the polar buffer bilinearly, applies Intensity,
//   Light Threshold, 6-stop Colorize gradient (or Image / Light Matte), Source/Light
//   Opacity, straight-space Apply Mode compositing, and Mix w Original.

struct BccRaysUniform {
    // Output ROI: x0, y0, width, height (render texels).
    dst: vec4<i32>,
    // Input image rect: x0, y0, width, height (render texels).
    src: vec4<i32>,
    // Input texture origin (xy); input alpha mode (0 premul, 1 straight, 2 opaque) (z);
    // output Store mode (0 Cut, 1 All/32f, 2 Whole8, 3 Whole16) (w).
    origin: vec4<u32>,
    // Polar grid: n_theta (x), r_start (y), r_store_start (z), r_steps (w).
    polar: vec4<u32>,
    // color_mode (0 Colorize, 1 Image, 2 Light Matte),
    // light_from (0 Luma, 1 Alpha, 2 Red, 3 Green, 4 Blue),
    // apply_mode (0 Behind, 1 None, 2 In Front, 3 Lighten, 4 Darken, 5 Multiply,
    //             6 Screen, 7 Add, 8 Overlay, 9 SoftLight, 10 HardLight),
    // flags      (bit 0: full_circle, bit 1: is_float_32, bit 2: has_rays,
    //             bit 3: tex_on, bit 4: tex_view).
    modes: vec4<u32>,
    // source (xy in render texels), ref_width_full (z), scale (w, render texels / full px).
    ray: vec4<f32>,
    // theta_start (x), theta_step (y), r_stride (z), w0 (w).
    grid: vec4<f32>,
    // c_dec_full (x), r0_full (y), src_thresh (z), light_thresh (w).
    decay: vec4<f32>,
    // intensity (x), src_opacity (y), light_opacity (z), mix_orig (w).
    comp: vec4<f32>,
    // tex_amount_gain (x = 2.5 * tex_amt/100), tex_inv_cell_full (y),
    // tex_rad_full (z), tex_inv_fall_full (w).
    tex_a: vec4<f32>,
    // tex_shift_full (xy = flow_vel_full * time), tex_z (z), grad_black_pt (w).
    tex_b: vec4<f32>,
    // grad_white_pt (x), grad_squeeze (y), grad_offset (z), stop_count (w).
    grad: vec4<f32>,
    // Up to 6 active colorize stops: rgb = stop color, a = stop position in [0, 1].
    stop0: vec4<f32>,
    stop1: vec4<f32>,
    stop2: vec4<f32>,
    stop3: vec4<f32>,
    stop4: vec4<f32>,
    stop5: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: BccRaysUniform;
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

// Clean-room 3D Perlin gradient noise (quintic smoothstep, 12 canonical edge gradients).
fn hash3(ix: i32, iy: i32, iz: i32) -> u32 {
    var h = bitcast<u32>(ix) * 374761393u
        + bitcast<u32>(iy) * 668265263u
        + bitcast<u32>(iz) * 2147483647u;
    h = (h ^ (h >> 13u)) * 1274126177u;
    return h ^ (h >> 16u);
}

fn grad3(h: u32, x: f32, y: f32, z: f32) -> f32 {
    let idx = h & 15u;
    let u_v = select(y, x, idx < 8u);
    let v_v = select(select(z, x, idx == 12u || idx == 14u), y, idx < 4u);
    let a = select(-u_v, u_v, (idx & 1u) == 0u);
    let b = select(-v_v, v_v, (idx & 2u) == 0u);
    return a + b;
}

fn fade(t: f32) -> f32 {
    return t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
}

fn perlin3(p: vec3<f32>) -> f32 {
    let i = vec3<i32>(floor(p));
    let f = p - vec3<f32>(i);
    let u_f = fade(f.x);
    let v_f = fade(f.y);
    let w_f = fade(f.z);

    let n000 = grad3(hash3(i.x, i.y, i.z), f.x, f.y, f.z);
    let n100 = grad3(hash3(i.x + 1, i.y, i.z), f.x - 1.0, f.y, f.z);
    let n010 = grad3(hash3(i.x, i.y + 1, i.z), f.x, f.y - 1.0, f.z);
    let n110 = grad3(hash3(i.x + 1, i.y + 1, i.z), f.x - 1.0, f.y - 1.0, f.z);
    let n001 = grad3(hash3(i.x, i.y, i.z + 1), f.x, f.y, f.z - 1.0);
    let n101 = grad3(hash3(i.x + 1, i.y, i.z + 1), f.x - 1.0, f.y, f.z - 1.0);
    let n011 = grad3(hash3(i.x, i.y + 1, i.z + 1), f.x, f.y - 1.0, f.z - 1.0);
    let n111 = grad3(hash3(i.x + 1, i.y + 1, i.z + 1), f.x - 1.0, f.y - 1.0, f.z - 1.0);

    let nx00 = mix(n000, n100, u_f);
    let nx10 = mix(n010, n110, u_f);
    let nx01 = mix(n001, n101, u_f);
    let nx11 = mix(n011, n111, u_f);
    let nxy0 = mix(nx00, nx10, v_f);
    let nxy1 = mix(nx01, nx11, v_f);
    return mix(nxy0, nxy1, w_f);
}

// Calibrated ridged 3D texture field evaluated in full-resolution layer coordinates.
// Matches measured Texture Mode = View mean (0.223), std (0.161), percentiles,
// spatial correlation, flow velocity/direction, and morph decorrelation rate.
fn eval_ray_texture(p_full: vec2<f32>) -> f32 {
    let q = (p_full - u.tex_b.xy) * u.tex_a.y;
    let a = abs(perlin3(vec3<f32>(q.x, q.y, u.tex_b.z)));
    return saturate(pow(a, 1.05) * 1.015);
}

fn extract_scalar(c: vec4<f32>, is_float: bool) -> f32 {
    var v: f32;
    switch u.modes.y {
        case 0u: { // Luma (BT.601 premultiplied)
            v = dot(c.rgb, vec3<f32>(0.299, 0.587, 0.114));
        }
        case 1u: { // Alpha
            v = c.a;
        }
        case 2u: { // Red
            v = c.r;
        }
        case 3u: { // Green
            v = c.g;
        }
        case 4u: { // Blue
            v = c.b;
        }
        default: {
            v = dot(c.rgb, vec3<f32>(0.299, 0.587, 0.114));
        }
    }
    if !is_float {
        v = saturate(v);
    }
    return max(0.0, v - u.decay.z);
}

fn radial_decay_weight(r_full: f32, p_full: vec2<f32>, tex_on: bool) -> f32 {
    let dr = max(0.0, r_full - u.decay.y);
    var w = u.grid.w * exp(-u.decay.x * dr * dr);
    if tex_on {
        let t = saturate((r_full - u.tex_a.z) * u.tex_a.w);
        let env = 1.0 - t * t * (3.0 - 2.0 * t);
        if env > 0.0 {
            let tv = eval_ray_texture(p_full);
            w = w * max(0.0, 1.0 - u.tex_a.x * env * tv);
        }
    }
    return w;
}

// Convert a single full-res pixel step weight k_1 into a dt = 1/scale render-texel step weight
// so half/quarter resolution renders match full resolution closely.
fn scale_step_weight(k_1: f32, dt: f32) -> f32 {
    if abs(dt - 1.0) < 1e-4 {
        return k_1;
    }
    return 1.0 - pow(max(0.0, 1.0 - k_1), dt);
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

    let is_float = (u.modes.w & 2u) != 0u;
    let tex_on = (u.modes.w & 8u) != 0u;
    let inv_scale = 1.0 / max(u.ray.w, 1e-4);
    let w0 = max(u.grid.w, 1e-6);

    var acc: f32 = 0.0;
    for (var r_i = r_start; r_i <= r_end; r_i = r_i + 1u) {
        let r = f32(r_i) + 0.5;
        let pos = u.ray.xy + dir * r;
        let s = extract_scalar(sample_premul(pos), is_float);
        if r_i == 0u {
            acc = s;
        } else {
            let r_full = r * inv_scale;
            let w = radial_decay_weight(r_full, pos * inv_scale, tex_on);
            let d = s - acc;
            let k_1 = select(w, min(1.0, w + 0.018 * (1.0 - w / w0) * d), d > 0.0);
            let k_eff = scale_step_weight(k_1, inv_scale);
            acc = acc + k_eff * d;
        }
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

    let is_float = (u.modes.w & 2u) != 0u;
    let tex_on = (u.modes.w & 8u) != 0u;
    let inv_scale = 1.0 / max(u.ray.w, 1e-4);
    let w0 = max(u.grid.w, 1e-6);

    var acc: f32 = 0.0;
    var col = vec4<f32>(0.0);
    for (var r_i = r_start; r_i <= r_end; r_i = r_i + 1u) {
        let r = f32(r_i) + 0.5;
        let pos = u.ray.xy + dir * r;
        let p = sample_premul(pos);
        let s = extract_scalar(p, is_float);
        if r_i == 0u {
            acc = s;
            col = p;
        } else {
            let r_full = r * inv_scale;
            let w = radial_decay_weight(r_full, pos * inv_scale, tex_on);
            let d = s - acc;
            let k_1 = select(w, min(1.0, w + 0.018 * (1.0 - w / w0) * d), d > 0.0);
            let k_eff = scale_step_weight(k_1, inv_scale);
            acc = acc + k_eff * d;

            // Color = Image: 32-bit float sweeps color channel at 0.5*w; 8/16-bit sweeps at w.
            let wc_1 = select(w, 0.5 * w, is_float);
            let wc = scale_step_weight(wc_1, inv_scale);
            col = mix(col, p, wc);
        }
        if r_i >= r_store_start {
            let rel = r_i - r_store_start;
            if (rel % stride) == 0u {
                let r_idx = rel / stride;
                if r_idx < r_steps {
                    let base = (r_idx * n_theta + k) * 5u;
                    polar[base] = acc;
                    polar[base + 1u] = col.r;
                    polar[base + 2u] = col.g;
                    polar[base + 3u] = col.b;
                    polar[base + 4u] = col.a;
                }
            }
        }
    }
}

fn polar_indices(pos: vec2<f32>) -> vec4<f32> {
    let d = pos - u.ray.xy;
    let r = length(d);
    let rf = clamp(((r - 0.5) - f32(u.polar.z)) / u.grid.z, 0.0, f32(u.polar.w - 1u));
    var ang = atan2(d.y, d.x) - u.grid.x;
    if (u.modes.w & 1u) != 0u {
        ang = ang - floor(ang / TAU) * TAU;
        let kf = ang / u.grid.y;
        return vec4<f32>(rf, kf, r, 1.0);
    }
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

struct PolarSample5 {
    scalar: f32,
    rgba: vec4<f32>,
}

fn read_polar5(r_idx: u32, k: u32) -> PolarSample5 {
    let base = (r_idx * u.polar.x + k) * 5u;
    return PolarSample5(
        polar[base],
        vec4<f32>(polar[base + 1u], polar[base + 2u], polar[base + 3u], polar[base + 4u]),
    );
}

fn sample_polar_image(pos: vec2<f32>) -> PolarSample5 {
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
    let p00 = read_polar5(r0, k0);
    let p10 = read_polar5(r0, k1);
    let p01 = read_polar5(r1, k0);
    let p11 = read_polar5(r1, k1);
    let sc = mix(mix(p00.scalar, p10.scalar, fk), mix(p01.scalar, p11.scalar, fk), fr);
    let col = mix(mix(p00.rgba, p10.rgba, fk), mix(p01.rgba, p11.rgba, fk), fr);
    return PolarSample5(sc, col);
}

fn get_stop(idx: u32) -> vec4<f32> {
    switch idx {
        case 0u: { return u.stop0; }
        case 1u: { return u.stop1; }
        case 2u: { return u.stop2; }
        case 3u: { return u.stop3; }
        case 4u: { return u.stop4; }
        default: { return u.stop5; }
    }
}

fn eval_gradient(v_raw: f32) -> vec3<f32> {
    let bp = u.tex_b.w;
    let wp = u.grad.x;
    let span = wp - bp;
    var t: f32;
    if abs(span) < 1e-5 {
        t = select(0.0, 1.0, v_raw >= bp);
    } else {
        t = (v_raw - bp) / span;
    }
    let sq = u.grad.y;
    if abs(sq) > 1e-5 {
        t = 0.5 + (t - 0.5) / max(0.01, 1.0 - sq);
    }
    t = saturate(t + u.grad.z);

    let count = max(2u, u32(round(u.grad.w)));
    for (var i = 0u; i < 5u; i = i + 1u) {
        if i + 1u >= count {
            break;
        }
        let a = get_stop(i);
        let b = get_stop(i + 1u);
        if t <= b.w || i + 2u == count {
            let f = saturate((t - a.w) / max(1e-6, b.w - a.w));
            return mix(a.rgb, b.rgb, f);
        }
    }
    return u.stop0.rgb;
}

fn overlay_ch(b: f32, f: f32) -> f32 {
    return select(1.0 - 2.0 * (1.0 - b) * (1.0 - f), 2.0 * b * f, b < 0.5);
}

fn soft_light_ch(b: f32, f: f32) -> f32 {
    if f <= 0.5 {
        return b - (1.0 - 2.0 * f) * b * (1.0 - b);
    }
    let d = select(sqrt(max(0.0, b)), ((16.0 * b - 12.0) * b + 4.0) * b, b <= 0.25);
    return b + (2.0 * f - 1.0) * (d - b);
}

fn blend_ch(b: f32, f: f32, mode: u32, is_float: bool) -> f32 {
    switch mode {
        case 3u: { return max(b, f); } // Lighten
        case 4u: { return min(b, f); } // Darken
        case 5u: { return b * f; } // Multiply
        case 6u: { return b + f - b * f; } // Screen
        case 7u: { return select(min(1.0, b + f), b + f, is_float); } // Add
        case 8u: { return overlay_ch(b, f); } // Overlay
        case 9u: { return soft_light_ch(b, f); } // Soft Light
        case 10u: { return overlay_ch(f, b); } // Hard Light
        default: { return f; }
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
    let is_float = (u.modes.w & 2u) != 0u;
    let has_rays = (u.modes.w & 4u) != 0u;
    let tex_view = (u.modes.w & 16u) != 0u;

    let src_p = load_premul(layer_px - u.src.xy);

    // Texture Mode = View: render the procedural noise field directly.
    if tex_view {
        let inv_scale = 1.0 / max(u.ray.w, 1e-4);
        let tv = eval_ray_texture(pos * inv_scale);
        var out_p = vec4<f32>(tv, tv, tv, 1.0);
        if u.comp.w > 0.0 {
            out_p = mix(out_p, src_p, saturate(u.comp.w));
        }
        textureStore(out, vec2<u32>(pixel), fx_stored(out_p, u.origin.w));
        return;
    }

    var scalar_acc: f32 = 0.0;
    var img_col = vec4<f32>(0.0);
    if u.modes.x == 1u {
        // Color = Image
        if has_rays {
            let ps = sample_polar_image(pos);
            scalar_acc = ps.scalar;
            img_col = ps.rgba;
        } else {
            scalar_acc = extract_scalar(src_p, is_float);
            img_col = src_p;
        }
    } else {
        if has_rays {
            scalar_acc = sample_polar_scalar(pos);
        } else {
            scalar_acc = extract_scalar(src_p, is_float);
        }
    }

    let v_raw = max(0.0, scalar_acc * u.comp.x - u.decay.w);

    var out_premul: vec4<f32>;
    if u.modes.x == 2u {
        // Color = Light Matte: grayscale clamped to [0, 1], opaque alpha = 1.
        let vc = saturate(v_raw);
        out_premul = vec4<f32>(vc, vc, vc, 1.0);
    } else {
        var ray_s: vec3<f32>;
        var ray_a: f32;
        if u.modes.x == 1u {
            // Color = Image
            let ca = img_col.a;
            let cs = select(vec3<f32>(0.0), img_col.rgb / max(ca, 1e-6), ca > 1e-6);
            let mult = select(1.0, max(1.0, v_raw), is_float);
            ray_s = cs * mult;
            ray_a = saturate(ca * v_raw * u.comp.z);
        } else {
            // Color = Colorize (6-stop ramp)
            ray_s = eval_gradient(v_raw);
            ray_a = saturate(v_raw * u.comp.z);
        }

        let sa = saturate(src_p.a) * u.comp.y;
        let src_s = select(vec3<f32>(0.0), src_p.rgb / max(src_p.a, 1e-6), src_p.a > 1e-6);
        let oa = ray_a + sa * (1.0 - ray_a);

        let am = u.modes.z;
        if am == 1u {
            // Apply Mode = None: ray only
            out_premul = vec4<f32>(ray_s * ray_a, ray_a);
        } else if am == 2u {
            // Apply Mode = In Front: ray over source
            out_premul = vec4<f32>(ray_s * ray_a + src_s * (sa * (1.0 - ray_a)), oa);
        } else if am == 0u {
            // Apply Mode = Behind: source over ray
            out_premul = vec4<f32>(src_s * sa + ray_s * (ray_a * (1.0 - sa)), oa);
        } else {
            // Straight-space blend compositing: mix(src_s, blend(src_s, ray_s), ray_a / oa) * oa
            let w = select(0.0, ray_a / oa, oa > 1e-6);
            let bl = vec3<f32>(
                blend_ch(src_s.r, ray_s.r, am, is_float),
                blend_ch(src_s.g, ray_s.g, am, is_float),
                blend_ch(src_s.b, ray_s.b, am, is_float),
            );
            out_premul = vec4<f32>(mix(src_s, bl, w) * oa, oa);
        }
    }

    if u.comp.w > 0.0 {
        out_premul = mix(out_premul, src_p, saturate(u.comp.w));
    }
    textureStore(out, vec2<u32>(pixel), fx_stored(out_premul, u.origin.w));
}
