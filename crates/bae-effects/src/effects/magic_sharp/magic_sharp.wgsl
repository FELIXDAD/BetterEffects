// Multi-band edge-preserving guided-filter sharpening for BCC+ Magic Sharp
// (`bae.effects.magic_sharp`).
//
// Each enabled detail band (Fine = 1x, Small = 2x, Medium = 4x, Coarse = 8x of
// Sharpen Radius scaled by layer_height / 1080) computes a per-channel fast
// guided filter q_j = mean_a_j * I + mean_b_j in premultiplied RGB:
//   - stride = clamp(floor(r_px), 1, 4), r_sub = r_px / stride
//   - blur kernel = separable fractional box filter of half-width r_sub
//   - eps = 0.0001 + 0.001 * (100 - Edge Sensitivity)
//
// When taps <= 3 (all stride < 4 cases and all r_px < 12), each band runs in
// two workgroup-tiled passes (`guided_ab_tiled` + `guided_mean_ab_tiled`).
// Larger radii run via four separable box passes (`box_h_moments`, `box_v_ab`,
// `box_h_ab`, `box_v_mean_ab`).
//
// A single full-resolution `compose` pass combines up to four active bands via
// the telescoping detail decomposition:
//   detail = sum_j band_weight_j * (prev_{j-1} - q_j),  prev_0 = I, prev_j = q_j
// followed by soft thresholding, Sharpen Amount scaling, Rec.601 Luma/Chroma &
// RGB channel tuning, optional Highlight/Midtone/Shadow range weighting, and
// Mix with Original.

struct MagicSharpUniform {
    // Output rect of the current pass: (x0, y0, width, height).
    dst: vec4<i32>,
    // Source rect of the current pass: (x0, y0, width, height).
    src: vec4<i32>,
    // src texture origin (xy), input alpha mode (0 premul, 1 straight, 2 opaque) (z),
    // output Store mode (w).
    origin: vec4<u32>,
    // Guided passes: (anchor_x, anchor_y, full_sw, full_sh).
    // Compose pass:  (anchor_x, anchor_y, band_count, range_on).
    grid: vec4<i32>,
    // Guided passes: (stride, taps, 0, 0).
    box_i: vec4<i32>,
    // Guided passes: (norm, outer_w, eps, 0).
    box_f: vec4<f32>,
    // Compose: each active band's subsampled rect (sub_x0, sub_y0, sub_w, sub_h).
    band_rect: array<vec4<i32>, 4>,
    // Compose: each active band's integer stride (1..4).
    band_stride: vec4<i32>,
    // Compose: each active band's weight (band_sharpen / 100).
    band_weight: vec4<f32>,
    // Compose: (gain = 2 * amount / 100, thresh = thresh / 100, mix_sharp, luma_w).
    sharp: vec4<f32>,
    // Compose: (chroma_w, red_w, green_w, blue_w).
    chan: vec4<f32>,
    // Compose: (shadow_th, mid_lo_th, mid_hi_th, high_th) in [0, 1].
    range_th: vec4<f32>,
    // Compose: (shadow_g, mid_g, high_g, 0).
    range_g: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: MagicSharpUniform;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var in_a: texture_2d<f32>;
@group(0) @binding(3) var in_b: texture_2d<f32>;
@group(0) @binding(4) var mean_a1: texture_2d<f32>;
@group(0) @binding(5) var mean_b1: texture_2d<f32>;
@group(0) @binding(6) var mean_a2: texture_2d<f32>;
@group(0) @binding(7) var mean_b2: texture_2d<f32>;
@group(0) @binding(8) var mean_a3: texture_2d<f32>;
@group(0) @binding(9) var mean_b3: texture_2d<f32>;
@group(0) @binding(10) var out_a: texture_storage_2d<rgba32float, write>;
@group(0) @binding(11) var out_b: texture_storage_2d<rgba32float, write>;
@group(0) @binding(12) var out_img: texture_storage_2d<WORKING_FORMAT, write>;

const LUMA_601: vec3<f32> = vec3<f32>(0.299, 0.587, 0.114);
const TILE_W: i32 = 22;
const TILE_H: i32 = 14;
const HALO: i32 = 3;

var<workgroup> sm_p0: array<vec3<f32>, 308>;
var<workgroup> sm_p1: array<vec3<f32>, 308>;
var<workgroup> sm_h1: array<vec3<f32>, 224>;

// Load premultiplied RGBA from `src` at layer texel `layer_px`, clamping to `u.src`.
fn load_src_premul(layer_px: vec2<i32>) -> vec4<f32> {
    let clamped = clamp(layer_px, u.src.xy, u.src.xy + u.src.zw - vec2<i32>(1));
    let local = vec2<u32>(clamped - u.src.xy) + u.origin.xy;
    let c = textureLoad(src, local, 0);
    if u.origin.z == 2u {
        return vec4<f32>(c.rgb, 1.0);
    }
    if u.origin.z == 1u {
        return vec4<f32>(c.rgb * c.a, c.a);
    }
    return c;
}

// Load subsampled premultiplied RGB at full-grid subsampled index `s`.
fn load_sub_rgb(s: vec2<i32>) -> vec3<f32> {
    let cs = clamp(s, vec2<i32>(0), u.grid.zw - vec2<i32>(1));
    let layer_px = u.grid.xy + cs * u.box_i.x;
    return load_src_premul(layer_px).rgb;
}

// Load `in_a` or `in_b` at subsampled coord `s`, clamped to `u.src`.
fn load_sub_tex(tex: texture_2d<f32>, s: vec2<i32>) -> vec3<f32> {
    let cs = clamp(s, u.src.xy, u.src.xy + u.src.zw - vec2<i32>(1)) - u.src.xy;
    return textureLoad(tex, vec2<u32>(cs), 0).rgb;
}

fn tap_weight(k: i32, taps: i32, norm: f32, outer_w: f32) -> f32 {
    return select(norm, outer_w, abs(k) == taps && taps > 0);
}

// Fast fused 2D guided pass 1 (taps <= 3): computes (a, b) directly from `src`.
@compute @workgroup_size(16, 8, 1)
fn guided_ab_tiled(
    @builtin(global_invocation_id) gid: vec3<u32>,
    @builtin(local_invocation_id) lid: vec3<u32>,
) {
    let local_idx = lid.y * 16u + lid.x;
    let base = u.dst.xy + vec2<i32>(gid.xy) - vec2<i32>(lid.xy);
    let taps = u.box_i.y;
    let norm = u.box_f.x;
    let outer_w = u.box_f.y;

    for (var idx = local_idx; idx < 308u; idx = idx + 128u) {
        let tx = i32(idx % 22u);
        let ty = i32(idx / 22u);
        sm_p0[idx] = load_sub_rgb(base + vec2<i32>(tx - HALO, ty - HALO));
    }
    workgroupBarrier();

    for (var idx = local_idx; idx < 224u; idx = idx + 128u) {
        let ox = i32(idx % 16u);
        let ty = i32(idx / 16u);
        let cx = ox + HALO;
        var sum_i = vec3<f32>(0.0);
        var sum_ii = vec3<f32>(0.0);
        for (var k = -taps; k <= taps; k = k + 1) {
            let w = tap_weight(k, taps, norm, outer_w);
            let v = sm_p0[ty * TILE_W + (cx + k)];
            sum_i = sum_i + v * w;
            sum_ii = sum_ii + (v * v) * w;
        }
        sm_p1[idx] = sum_i;
        sm_h1[idx] = sum_ii;
    }
    workgroupBarrier();

    let ox = i32(gid.x);
    let oy = i32(gid.y);
    if ox < u.dst.z && oy < u.dst.w {
        let lx = i32(lid.x);
        let cy = i32(lid.y) + HALO;
        var mean_i = vec3<f32>(0.0);
        var mean_ii = vec3<f32>(0.0);
        for (var k = -taps; k <= taps; k = k + 1) {
            let w = tap_weight(k, taps, norm, outer_w);
            let idx = (cy + k) * 16 + lx;
            mean_i = mean_i + sm_p1[idx] * w;
            mean_ii = mean_ii + sm_h1[idx] * w;
        }
        let var_i = max(vec3<f32>(0.0), mean_ii - mean_i * mean_i);
        let a = var_i / (var_i + vec3<f32>(u.box_f.z));
        let b = mean_i - a * mean_i;
        textureStore(out_a, vec2<u32>(gid.xy), vec4<f32>(a, 1.0));
        textureStore(out_b, vec2<u32>(gid.xy), vec4<f32>(b, 1.0));
    }
}

// Fast fused 2D guided pass 2 (taps <= 3): blurs (in_a, in_b) -> (mean_a, mean_b).
@compute @workgroup_size(16, 8, 1)
fn guided_mean_ab_tiled(
    @builtin(global_invocation_id) gid: vec3<u32>,
    @builtin(local_invocation_id) lid: vec3<u32>,
) {
    let local_idx = lid.y * 16u + lid.x;
    let base = u.dst.xy + vec2<i32>(gid.xy) - vec2<i32>(lid.xy);
    let taps = u.box_i.y;
    let norm = u.box_f.x;
    let outer_w = u.box_f.y;

    for (var idx = local_idx; idx < 308u; idx = idx + 128u) {
        let tx = i32(idx % 22u);
        let ty = i32(idx / 22u);
        let s = base + vec2<i32>(tx - HALO, ty - HALO);
        sm_p0[idx] = load_sub_tex(in_a, s);
        sm_p1[idx] = load_sub_tex(in_b, s);
    }
    workgroupBarrier();

    // Horizontal pass into private registers so sm_p0/sm_p1 can be reused cleanly.
    var ha0 = vec3<f32>(0.0);
    var hb0 = vec3<f32>(0.0);
    {
        let ox = i32(local_idx % 16u);
        let ty = i32(local_idx / 16u);
        let cx = ox + HALO;
        for (var k = -taps; k <= taps; k = k + 1) {
            let w = tap_weight(k, taps, norm, outer_w);
            let idx = ty * TILE_W + (cx + k);
            ha0 = ha0 + sm_p0[idx] * w;
            hb0 = hb0 + sm_p1[idx] * w;
        }
    }
    var ha1 = vec3<f32>(0.0);
    var hb1 = vec3<f32>(0.0);
    let idx1 = local_idx + 128u;
    if idx1 < 224u {
        let ox = i32(idx1 % 16u);
        let ty = i32(idx1 / 16u);
        let cx = ox + HALO;
        for (var k = -taps; k <= taps; k = k + 1) {
            let w = tap_weight(k, taps, norm, outer_w);
            let idx = ty * TILE_W + (cx + k);
            ha1 = ha1 + sm_p0[idx] * w;
            hb1 = hb1 + sm_p1[idx] * w;
        }
    }
    workgroupBarrier();

    sm_p0[local_idx] = ha0;
    sm_p1[local_idx] = hb0;
    if idx1 < 224u {
        sm_p0[idx1] = ha1;
        sm_p1[idx1] = hb1;
    }
    workgroupBarrier();

    let ox = i32(gid.x);
    let oy = i32(gid.y);
    if ox < u.dst.z && oy < u.dst.w {
        let lx = i32(lid.x);
        let cy = i32(lid.y) + HALO;
        var ma = vec3<f32>(0.0);
        var mb = vec3<f32>(0.0);
        for (var k = -taps; k <= taps; k = k + 1) {
            let w = tap_weight(k, taps, norm, outer_w);
            let idx = (cy + k) * 16 + lx;
            ma = ma + sm_p0[idx] * w;
            mb = mb + sm_p1[idx] * w;
        }
        textureStore(out_a, vec2<u32>(gid.xy), vec4<f32>(ma, 1.0));
        textureStore(out_b, vec2<u32>(gid.xy), vec4<f32>(mb, 1.0));
    }
}

// Separable fallback passes for large radii (taps > 3).
@compute @workgroup_size(8, 8, 1)
fn box_h_moments(@builtin(global_invocation_id) gid: vec3<u32>) {
    let p = vec2<i32>(gid.xy);
    if p.x >= u.dst.z || p.y >= u.dst.w {
        return;
    }
    let s = u.dst.xy + p;
    let taps = u.box_i.y;
    let norm = u.box_f.x;
    let outer_w = u.box_f.y;
    var sum_i = vec3<f32>(0.0);
    var sum_ii = vec3<f32>(0.0);
    for (var k = -taps; k <= taps; k = k + 1) {
        let w = tap_weight(k, taps, norm, outer_w);
        let v = load_sub_rgb(vec2<i32>(s.x + k, s.y));
        sum_i = sum_i + v * w;
        sum_ii = sum_ii + (v * v) * w;
    }
    textureStore(out_a, vec2<u32>(gid.xy), vec4<f32>(sum_i, 1.0));
    textureStore(out_b, vec2<u32>(gid.xy), vec4<f32>(sum_ii, 1.0));
}

@compute @workgroup_size(8, 8, 1)
fn box_v_ab(@builtin(global_invocation_id) gid: vec3<u32>) {
    let p = vec2<i32>(gid.xy);
    if p.x >= u.dst.z || p.y >= u.dst.w {
        return;
    }
    let s = u.dst.xy + p;
    let taps = u.box_i.y;
    let norm = u.box_f.x;
    let outer_w = u.box_f.y;
    var mean_i = vec3<f32>(0.0);
    var mean_ii = vec3<f32>(0.0);
    for (var k = -taps; k <= taps; k = k + 1) {
        let w = tap_weight(k, taps, norm, outer_w);
        let q = vec2<i32>(s.x, s.y + k);
        mean_i = mean_i + load_sub_tex(in_a, q) * w;
        mean_ii = mean_ii + load_sub_tex(in_b, q) * w;
    }
    let var_i = max(vec3<f32>(0.0), mean_ii - mean_i * mean_i);
    let a = var_i / (var_i + vec3<f32>(u.box_f.z));
    let b = mean_i - a * mean_i;
    textureStore(out_a, vec2<u32>(gid.xy), vec4<f32>(a, 1.0));
    textureStore(out_b, vec2<u32>(gid.xy), vec4<f32>(b, 1.0));
}

@compute @workgroup_size(8, 8, 1)
fn box_h_ab(@builtin(global_invocation_id) gid: vec3<u32>) {
    let p = vec2<i32>(gid.xy);
    if p.x >= u.dst.z || p.y >= u.dst.w {
        return;
    }
    let s = u.dst.xy + p;
    let taps = u.box_i.y;
    let norm = u.box_f.x;
    let outer_w = u.box_f.y;
    var sa = vec3<f32>(0.0);
    var sb = vec3<f32>(0.0);
    for (var k = -taps; k <= taps; k = k + 1) {
        let w = tap_weight(k, taps, norm, outer_w);
        let q = vec2<i32>(s.x + k, s.y);
        sa = sa + load_sub_tex(in_a, q) * w;
        sb = sb + load_sub_tex(in_b, q) * w;
    }
    textureStore(out_a, vec2<u32>(gid.xy), vec4<f32>(sa, 1.0));
    textureStore(out_b, vec2<u32>(gid.xy), vec4<f32>(sb, 1.0));
}

@compute @workgroup_size(8, 8, 1)
fn box_v_mean_ab(@builtin(global_invocation_id) gid: vec3<u32>) {
    let p = vec2<i32>(gid.xy);
    if p.x >= u.dst.z || p.y >= u.dst.w {
        return;
    }
    let s = u.dst.xy + p;
    let taps = u.box_i.y;
    let norm = u.box_f.x;
    let outer_w = u.box_f.y;
    var ma = vec3<f32>(0.0);
    var mb = vec3<f32>(0.0);
    for (var k = -taps; k <= taps; k = k + 1) {
        let w = tap_weight(k, taps, norm, outer_w);
        let q = vec2<i32>(s.x, s.y + k);
        ma = ma + load_sub_tex(in_a, q) * w;
        mb = mb + load_sub_tex(in_b, q) * w;
    }
    textureStore(out_a, vec2<u32>(gid.xy), vec4<f32>(ma, 1.0));
    textureStore(out_b, vec2<u32>(gid.xy), vec4<f32>(mb, 1.0));
}

fn eval_band_q(
    tex_a: texture_2d<f32>,
    tex_b: texture_2d<f32>,
    rect: vec4<i32>,
    stride: i32,
    rel_px: vec2<i32>,
    orig: vec3<f32>,
) -> vec3<f32> {
    let f = vec2<f32>(rel_px) / f32(stride);
    let i0 = vec2<i32>(floor(f));
    let t = f - vec2<f32>(i0);
    let hi = rect.xy + rect.zw - vec2<i32>(1);
    let p0 = vec2<u32>(clamp(i0, rect.xy, hi) - rect.xy);
    let p1 = vec2<u32>(clamp(i0 + vec2<i32>(1), rect.xy, hi) - rect.xy);

    let a00 = textureLoad(tex_a, vec2<u32>(p0.x, p0.y), 0).rgb;
    let a10 = textureLoad(tex_a, vec2<u32>(p1.x, p0.y), 0).rgb;
    let a01 = textureLoad(tex_a, vec2<u32>(p0.x, p1.y), 0).rgb;
    let a11 = textureLoad(tex_a, vec2<u32>(p1.x, p1.y), 0).rgb;
    let ma = mix(mix(a00, a10, t.x), mix(a01, a11, t.x), t.y);

    let b00 = textureLoad(tex_b, vec2<u32>(p0.x, p0.y), 0).rgb;
    let b10 = textureLoad(tex_b, vec2<u32>(p1.x, p0.y), 0).rgb;
    let b01 = textureLoad(tex_b, vec2<u32>(p0.x, p1.y), 0).rgb;
    let b11 = textureLoad(tex_b, vec2<u32>(p1.x, p1.y), 0).rgb;
    let mb = mix(mix(b00, b10, t.x), mix(b01, b11, t.x), t.y);

    return ma * orig + mb;
}

@compute @workgroup_size(8, 8, 1)
fn compose(@builtin(global_invocation_id) gid: vec3<u32>) {
    let pixel = vec2<i32>(gid.xy);
    if pixel.x >= u.dst.z || pixel.y >= u.dst.w {
        return;
    }
    let layer_px = u.dst.xy + pixel;
    let rel_px = layer_px - u.grid.xy;
    let src_c = load_src_premul(layer_px);
    let orig = src_c.rgb;
    let alpha = src_c.a;

    let count = u.grid.z;
    var detail = vec3<f32>(0.0);
    var prev = orig;

    if count > 0 {
        let q0 = eval_band_q(in_a, in_b, u.band_rect[0], u.band_stride.x, rel_px, orig);
        detail = detail + (prev - q0) * u.band_weight.x;
        prev = q0;
    }
    if count > 1 {
        let q1 = eval_band_q(mean_a1, mean_b1, u.band_rect[1], u.band_stride.y, rel_px, orig);
        detail = detail + (prev - q1) * u.band_weight.y;
        prev = q1;
    }
    if count > 2 {
        let q2 = eval_band_q(mean_a2, mean_b2, u.band_rect[2], u.band_stride.z, rel_px, orig);
        detail = detail + (prev - q2) * u.band_weight.z;
        prev = q2;
    }
    if count > 3 {
        let q3 = eval_band_q(mean_a3, mean_b3, u.band_rect[3], u.band_stride.w, rel_px, orig);
        detail = detail + (prev - q3) * u.band_weight.w;
    }

    // Soft threshold and Sharpen Amount scaling.
    var d = sign(detail) * max(vec3<f32>(0.0), abs(detail) - vec3<f32>(u.sharp.y)) * u.sharp.x;

    // Channel Tuning (Rec.601 Luma / Chroma split + per-channel RGB gain).
    let y_d = dot(d, LUMA_601);
    d = (vec3<f32>(y_d) * u.sharp.w + (d - vec3<f32>(y_d)) * u.chan.x) * u.chan.yzw;

    // Optional Highlight / Midtone / Shadow luminance range modulation.
    if u.grid.w != 0 {
        let y_in = dot(orig, LUMA_601);
        let w_sh = clamp((u.range_th.y - y_in) / max(1e-6, u.range_th.y - u.range_th.x), 0.0, 1.0);
        let w_hi = clamp((y_in - u.range_th.z) / max(1e-6, u.range_th.w - u.range_th.z), 0.0, 1.0);
        let w_mid = max(0.0, 1.0 - w_sh - w_hi);
        let rg = w_sh * u.range_g.x + w_mid * u.range_g.y + w_hi * u.range_g.z;
        d = d * rg;
    }

    let out_rgb = select(vec3<f32>(0.0), orig + d * u.sharp.z, alpha > 1e-6);
    textureStore(out_img, vec2<u32>(pixel), fx_stored(vec4<f32>(out_rgb, alpha), u.origin.w));
}
