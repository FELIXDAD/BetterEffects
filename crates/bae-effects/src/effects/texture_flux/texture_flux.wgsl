// Clean-room procedural liquid/bubble flux texture for Sapphire `S_TextureFlux`
// (`bae.effects.texture_flux`).
//
// Algorithm:
//   1. Counter-drifting 2D bicubic B-spline value-noise octaves along
//      ±(Morph X, Morph Y) * Morph Speed * time produce continuous boiling/flowing
//      motion without net screen drift.
//   2. A smooth gradient-advection warp (RK2 midpoint integration along the
//      rotated 5-tap Gaussian-smoothed lattice gradient, with smooth attenuation
//      at large `Bubble Smooth` and soft displacement limiting at high `Bubble Amount`)
//      expands low regions into organic bubbles and pinches high regions into
//      luminous caustic ridges, or swirls tangentially at `Rotate Warp Dir = ±90°`.
//   3. Linear color mapping `mix(Color0, Color1 * Brightness1, Offset0 + (1 - Offset0) * v)`
//      preserves negative undershoot and HDR values in 32-bit float (`Store::All`),
//      followed by straight-RGB Combine (`Texture Only`, `Mult`, `Add`, `Screen`,
//      `Difference`, `Overlay`) and `Output Opacity` (`All Opaque` or `Copy From Input`).

struct FluxUniform {
    // Output ROI: x0, y0, width, height (render texels).
    dst: vec4<i32>,
    // Input image rect: x0, y0, width, height (render texels).
    src: vec4<i32>,
    // Input texture origin (xy); input alpha mode (0 premul, 1 straight, 2 opaque) (z);
    // output Store mode (0 Cut, 1 All/32f, 2 Whole8, 3 Whole16) (w).
    origin: vec4<u32>,
    // combine (1 TextureOnly, 2 Mult, 3 Add, 4 Screen, 5 Diff, 6 Overlay) (x),
    // output_opacity (1 AllOpaque, 2 CopyFromInput) (y),
    // octaves (1..10) (z),
    // warp_steps (0..10) (w).
    modes: vec4<u32>,
    // seedA (x), seedB (y), warp_octaves (z), pad (w).
    seeds: vec4<u32>,
    // shift_texels (xy), inv_layer_w_texels (z), pixel_aspect (w).
    geom: vec4<f32>,
    // lattice scale (sx, sy), drift in lattice units (drift_x, drift_y).
    noise_scale: vec4<f32>,
    // 5-tap Gaussian kernel sigmas (kern_sig_x, kern_sig_y) and high-smooth attenuation (atten_x, atten_y).
    warp_sig: vec4<f32>,
    // rot_cos (x), rot_sin (y), rk2_dt (z), soft_cap (w).
    warp_rot: vec4<f32>,
    // color0 (rgb), offset0 (w).
    c0: vec4<f32>,
    // color1 * brightness1 (rgb), base_mean (w).
    c1: vec4<f32>,
    // oct0_std (x), oct_decay (y), sigma_w_x (z), sigma_w_y (w).
    tuning: vec4<f32>,
    // Per-octave warp weights for octaves 0..3 and 4..7.
    oct_w0: vec4<f32>,
    oct_w1: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: FluxUniform;
@group(0) @binding(1) var picture: texture_2d<f32>;
@group(0) @binding(2) var out: texture_storage_2d<WORKING_FORMAT, write>;

// 1 / std of 2D uniform cubic B-spline over uniform[-1, 1] lattice values:
// std = sqrt((1/3) * (151/315)^2) ~= 0.276771
const INV_BSPLINE_STD: f32 = 3.613095;
const INV_SQRT2: f32 = 0.70710678;
const SIGMA_B_SQ: f32 = 0.33333334; // (1 / sqrt(3))^2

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

// Deterministic integer lattice hash returning uniform float in [-1.0, 1.0].
fn hash2(ix: i32, iy: i32, seed: u32) -> f32 {
    var h: u32 = bitcast<u32>(ix) * 374761393u + bitcast<u32>(iy) * 668265263u + seed * 1442695041u;
    h = (h ^ (h >> 13u)) * 1274126177u;
    h = h ^ (h >> 16u);
    return f32(h >> 8u) * (1.0 / 8388607.5) - 1.0;
}

fn bspline4(t: f32) -> vec4<f32> {
    let t2 = t * t;
    let t3 = t2 * t;
    let om = 1.0 - t;
    let om3 = om * om * om;
    return vec4<f32>(
        om3 * (1.0 / 6.0),
        (3.0 * t3 - 6.0 * t2 + 4.0) * (1.0 / 6.0),
        (-3.0 * t3 + 3.0 * t2 + 3.0 * t + 1.0) * (1.0 / 6.0),
        t3 * (1.0 / 6.0),
    );
}

fn noise_bspline(p: vec2<f32>, seed: u32) -> f32 {
    let f = floor(p);
    let ix = i32(f.x);
    let iy = i32(f.y);
    let wx = bspline4(p.x - f.x);
    let wy = bspline4(p.y - f.y);

    var acc = 0.0;
    for (var j = 0; j < 4; j = j + 1) {
        let row_y = iy + j - 1;
        let row_v = wx.x * hash2(ix - 1, row_y, seed)
            + wx.y * hash2(ix, row_y, seed)
            + wx.z * hash2(ix + 1, row_y, seed)
            + wx.w * hash2(ix + 2, row_y, seed);
        acc = acc + wy[j] * row_v;
    }
    return acc * INV_BSPLINE_STD;
}

// 5-tap Gaussian-convolved lattice gradient (exact analytic derivative of G_sigma * lattice).
fn noise_smooth_grad(p: vec2<f32>, sigma: vec2<f32>, seed: u32) -> vec2<f32> {
    let r = floor(p + 0.5);
    let rx = i32(r.x);
    let ry = i32(r.y);
    let d = p - r;

    let inv_s2 = 1.0 / (sigma * sigma);
    let inv_2s2 = 0.5 * inv_s2;

    var wx: array<f32, 5>;
    var dwx: array<f32, 5>;
    var wy: array<f32, 5>;
    var dwy: array<f32, 5>;
    var sum_wx = 0.0;
    var sum_wy = 0.0;

    for (var k = 0; k < 5; k = k + 1) {
        let off = f32(k - 2);
        let rx_f = d.x - off;
        let ry_f = d.y - off;
        let gx = exp(-rx_f * rx_f * inv_2s2.x);
        let gy = exp(-ry_f * ry_f * inv_2s2.y);
        wx[k] = gx;
        dwx[k] = -rx_f * inv_s2.x * gx;
        wy[k] = gy;
        dwy[k] = -ry_f * inv_s2.y * gy;
        sum_wx = sum_wx + gx;
        sum_wy = sum_wy + gy;
    }

    let inv_sum_x = 1.0 / sum_wx;
    let inv_sum_y = 1.0 / sum_wy;
    for (var k = 0; k < 5; k = k + 1) {
        wx[k] = wx[k] * inv_sum_x;
        dwx[k] = dwx[k] * inv_sum_x;
        wy[k] = wy[k] * inv_sum_y;
        dwy[k] = dwy[k] * inv_sum_y;
    }

    var grad = vec2<f32>(0.0);
    for (var j = 0; j < 5; j = j + 1) {
        let row_y = ry + j - 2;
        var rv = 0.0;
        var rgx = 0.0;
        for (var i = 0; i < 5; i = i + 1) {
            let h = hash2(rx + i - 2, row_y, seed);
            rv = rv + wx[i] * h;
            rgx = rgx + dwx[i] * h;
        }
        grad.x = grad.x + wy[j] * rgx;
        grad.y = grad.y + dwy[j] * rv;
    }
    return grad * INV_BSPLINE_STD;
}

fn oct_warp_weight(o: u32) -> f32 {
    if o < 4u {
        return u.oct_w0[o];
    }
    if o < 8u {
        return u.oct_w1[o - 4u];
    }
    return 0.0;
}

fn warp_grad(p: vec2<f32>) -> vec2<f32> {
    let drift = u.noise_scale.zw;
    let count = u.seeds.z;
    var g = vec2<f32>(0.0);
    var fm = 1.0;

    for (var o = 0u; o < count; o = o + 1u) {
        let w = oct_warp_weight(o);
        if w >= 0.03 {
            let s_a = u.seeds.x + o * 1013u;
            let s_b = u.seeds.y + o * 1013u;
            var ksig: vec2<f32>;
            var atten: vec2<f32>;
            if o == 0u {
                ksig = u.warp_sig.xy;
                atten = u.warp_sig.zw;
            } else {
                let sw = u.tuning.zw * fm;
                ksig = min(vec2<f32>(1.20), sqrt(vec2<f32>(SIGMA_B_SQ) + sw * sw));
                atten = vec2<f32>(1.0);
            }
            let ga = noise_smooth_grad((p + drift) * fm, ksig, s_a);
            let gb = noise_smooth_grad((p - drift) * fm, ksig, s_b);
            g = g + (w * fm * INV_SQRT2) * atten * (ga + gb);
        }
        fm = fm * 2.0;
    }
    return g;
}

fn eval_base_noise(p: vec2<f32>) -> f32 {
    let drift = u.noise_scale.zw;
    let count = u.modes.z;
    let decay = u.tuning.y;
    var sum = 0.0;
    var fm = 1.0;
    var amp = 1.0;

    for (var o = 0u; o < count; o = o + 1u) {
        let s_a = u.seeds.x + o * 1013u;
        let s_b = u.seeds.y + o * 1013u;
        let va = noise_bspline((p + drift) * fm, s_a);
        let vb = noise_bspline((p - drift) * fm, s_b);
        sum = sum + amp * (va + vb) * INV_SQRT2;
        fm = fm * 2.0;
        amp = amp * decay;
    }
    return u.c1.w + u.tuning.x * sum;
}

fn rotate_vec(v: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(
        u.warp_rot.x * v.x - u.warp_rot.y * v.y,
        u.warp_rot.y * v.x + u.warp_rot.x * v.y,
    );
}

fn overlay_ch(base: f32, blend: f32) -> f32 {
    return select(1.0 - 2.0 * (1.0 - base) * (1.0 - blend), 2.0 * base * blend, base < 0.5);
}

fn combine_rgb(src_rgb: vec3<f32>, tex_rgb: vec3<f32>, mode: u32) -> vec3<f32> {
    switch mode {
        case 2u: { // Mult
            return src_rgb * tex_rgb;
        }
        case 3u: { // Add
            return src_rgb + tex_rgb;
        }
        case 4u: { // Screen (negative texture clamped at 0 to match Sapphire float32 behavior)
            let tc = max(tex_rgb, vec3<f32>(0.0));
            return src_rgb + tc - src_rgb * tc;
        }
        case 5u: { // Difference
            return abs(src_rgb - tex_rgb);
        }
        case 6u: { // Overlay
            return vec3<f32>(
                overlay_ch(src_rgb.r, tex_rgb.r),
                overlay_ch(src_rgb.g, tex_rgb.g),
                overlay_ch(src_rgb.b, tex_rgb.b),
            );
        }
        default: { // Texture Only (1u)
            return tex_rgb;
        }
    }
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let pixel = vec2<i32>(id.xy);
    if any(pixel >= u.dst.zw) {
        return;
    }
    let layer_px = u.dst.xy + pixel;
    let src_p = load_premul(layer_px - u.src.xy);
    let src_a = saturate(src_p.a);

    // Fast path: Copy From Input with zero source alpha produces transparent black.
    if u.modes.y == 2u && src_a <= 0.0 {
        textureStore(out, vec2<u32>(pixel), vec4<f32>(0.0));
        return;
    }

    let pos = vec2<f32>(layer_px) + 0.5;
    let norm = (pos - u.geom.xy) * u.geom.z * vec2<f32>(u.geom.w, 1.0);
    let u0 = norm * u.noise_scale.xy;
    var p = u0;

    let steps = u.modes.w;
    if steps > 0u {
        let dt = u.warp_rot.z;
        if (u.seeds.w & 1u) != 0u {
            // Single-step Euler fast path when total warp displacement is tiny (e.g. large Bubble Smooth).
            p = p + dt * rotate_vec(warp_grad(p));
        } else {
            for (var st = 0u; st < steps; st = st + 1u) {
                let v1 = rotate_vec(warp_grad(p));
                let mid = p + (0.5 * dt) * v1;
                let v2 = rotate_vec(warp_grad(mid));
                p = p + dt * v2;
            }
        }
        let disp = p - u0;
        let dlen = length(disp);
        if dlen > 1e-6 {
            let scaled = dlen * u.warp_rot.w;
            let soft = tanh(scaled) / scaled;
            p = u0 + disp * soft;
        }
    }

    let v_raw = eval_base_noise(p);
    let v = u.c0.w + (1.0 - u.c0.w) * v_raw;
    let tex_rgb = u.c0.rgb + (u.c1.rgb - u.c0.rgb) * v;

    let src_rgb = select(vec3<f32>(0.0), src_p.rgb / max(src_a, 1e-6), src_a > 1e-6);
    let res_rgb = combine_rgb(src_rgb, tex_rgb, u.modes.x);
    let out_a = select(src_a, 1.0, u.modes.y == 1u);
    let out_premul = vec4<f32>(res_rgb * out_a, out_a);

    textureStore(out, vec2<u32>(pixel), fx_stored(out_premul, u.origin.w));
}
