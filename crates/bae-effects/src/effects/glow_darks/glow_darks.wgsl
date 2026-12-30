// Dark-matte extraction, pyramid 2-pass exponential blur, and straight/premul
// composite for BCC+ Glow Darks (`bae.effects/glow-darks`).
//
// Algorithm:
// 1. Dark matte:
//      L = dot(src_premul.rgb, vec3(0.299, 0.587, 0.114))
//      t = clamp(abs(L - Position/100) / ((Range/100) * (4/3)), 0, 1)
//      m = 1 - t*t*(3 - 2*t)
//    Optionally blurred by Matte Blur via the same 2-pass exponential pyramid.
// 2. Glow Darks blur:
//      dark_rgba = src_premul * m   (both RGB and Alpha weighted by matte)
//    Convolved with the separable 2-pass causal+anticausal exponential impulse
//    response h2[k] ~ ((1 + a^2)/(1 - a^2) + |k|) * a^|k|, where
//      tau = blur * (layer_height / 1080) / sqrt(2 * pi),  a = exp(-1 / tau).
//    For tau > 5.2 px, evaluated on a power-of-two box-averaged pyramid with a
//    1-texel edge-clamped border (anchored to layer origin for bit-exact ROI
//    tiling), then bilinearly upsampled into the final compose pass.
// 3. Composite (`View = Output`):
//      ba = clamp(blur_dark.a * amt, 0, 1)
//      ga = ba + src.a * (1 - ba)
//      sr = src.a > 1e-6 ? src.rgb / src.a : 0
//      glow_premul = vec4((blur_dark.rgb * amt + sr * (1 - ba)) * ga, ga)
//      out = mix(glow_premul, src, mix_orig)

struct GlowDarksUniform {
    // Output rect of current pass: (x0, y0, width, height).
    dst: vec4<i32>,
    // Source rect of current pass: (x0, y0, width, height).
    src: vec4<i32>,
    // src texture origin (xy), input alpha mode (0 premul, 1 straight, 2 opaque) (z),
    // output Store mode (w).
    origin: vec4<u32>,
    // extract / compose: (anchor_x, anchor_y, factor_x, factor_y).
    // downsample:        (step_x, step_y, 0, 0).
    // conv_h / conv_v:   (radius, 0, 0, 0).
    grid: vec4<i32>,
    // Auxiliary texture rect (blurred matte or blurred dark): (x0, y0, width, height).
    aux_rect: vec4<i32>,
    // Auxiliary info: (aux_fx, aux_fy, mode, 0).
    aux_info: vec4<i32>,
    // (matte_pos, matte_inv_width, amount, mix_orig).
    params_f: vec4<f32>,
    // Symmetric 1D FIR weights for offsets 0..=44 packed into 12 vec4s.
    weights: array<vec4<f32>, 12>,
}

@group(0) @binding(0) var<uniform> u: GlowDarksUniform;
@group(0) @binding(1) var src_tex: texture_2d<f32>;
@group(0) @binding(2) var aux_tex: texture_2d<f32>;
@group(0) @binding(3) var out_img: texture_storage_2d<WORKING_FORMAT, write>;

const LUMA_601: vec3<f32> = vec3<f32>(0.299, 0.587, 0.114);
const MAX_TAPS: i32 = 44;

// Shared memory for separable 1D convolution:
// - conv_h: 128 output px + 2*44 halo = 216 vec4<f32> (3,456 bytes)
// - conv_v: 8 cols * (32 output rows + 2*44 halo = 120 rows) = 960 vec4<f32> (15,360 bytes)
var<workgroup> sm_line: array<vec4<f32>, 216>;
var<workgroup> sm_tile: array<vec4<f32>, 960>;

fn load_src_premul(layer_px: vec2<i32>) -> vec4<f32> {
    let clamped = clamp(layer_px, u.src.xy, u.src.xy + u.src.zw - vec2<i32>(1));
    let local = vec2<u32>(clamped - u.src.xy) + u.origin.xy;
    let c = textureLoad(src_tex, local, 0);
    if u.origin.z == 2u {
        return vec4<f32>(c.rgb, 1.0);
    }
    if u.origin.z == 1u {
        return vec4<f32>(c.rgb * c.a, c.a);
    }
    return c;
}

fn load_level(tex: texture_2d<f32>, rect: vec4<i32>, coord: vec2<i32>) -> vec4<f32> {
    let c = clamp(coord, rect.xy, rect.xy + rect.zw - vec2<i32>(1)) - rect.xy;
    return textureLoad(tex, vec2<u32>(c), 0);
}

fn sample_aux_bilinear(rel_px: vec2<i32>, fx: i32, fy: i32) -> vec4<f32> {
    var ux: f32;
    if fx <= 1 {
        ux = f32(rel_px.x);
    } else {
        ux = (f32(rel_px.x) + 0.5) / f32(fx) - 0.5;
    }
    var uy: f32;
    if fy <= 1 {
        uy = f32(rel_px.y);
    } else {
        uy = (f32(rel_px.y) + 0.5) / f32(fy) - 0.5;
    }
    let i0 = vec2<i32>(i32(floor(ux)), i32(floor(uy)));
    let t = vec2<f32>(ux - f32(i0.x), uy - f32(i0.y));
    let c00 = load_level(aux_tex, u.aux_rect, i0);
    let c10 = load_level(aux_tex, u.aux_rect, i0 + vec2<i32>(1, 0));
    let c01 = load_level(aux_tex, u.aux_rect, i0 + vec2<i32>(0, 1));
    let c11 = load_level(aux_tex, u.aux_rect, i0 + vec2<i32>(1, 1));
    return mix(mix(c00, c10, t.x), mix(c01, c11, t.x), t.y);
}

fn compute_matte(premul_rgb: vec3<f32>) -> f32 {
    let luma = dot(premul_rgb, LUMA_601);
    let d = abs(luma - u.params_f.x);
    var t: f32;
    if u.params_f.y > 0.0 {
        t = clamp(d * u.params_f.y, 0.0, 1.0);
    } else {
        t = select(1.0, 0.0, d < 1e-6);
    }
    return 1.0 - t * t * (3.0 - 2.0 * t);
}

fn weight_at(k: i32) -> f32 {
    return u.weights[u32(k) >> 2u][u32(k) & 3u];
}

// Extracts dark matte from `src_tex` and averages a `step_x x step_y` block (1 or 2 per axis).
@compute @workgroup_size(8, 8, 1)
fn extract_matte_down(@builtin(global_invocation_id) gid: vec3<u32>) {
    let p = vec2<i32>(gid.xy);
    if p.x >= u.dst.z || p.y >= u.dst.w {
        return;
    }
    let out_coord = u.dst.xy + p;
    let sx = u.grid.z;
    let sy = u.grid.w;
    let base_rel = out_coord * vec2<i32>(sx, sy);
    var sum = 0.0;
    for (var dy = 0; dy < sy; dy = dy + 1) {
        for (var dx = 0; dx < sx; dx = dx + 1) {
            let layer_px = u.grid.xy + base_rel + vec2<i32>(dx, dy);
            let c = load_src_premul(layer_px);
            sum = sum + compute_matte(c.rgb);
        }
    }
    let m = sum / f32(sx * sy);
    textureStore(out_img, vec2<u32>(gid.xy), vec4<f32>(m, 0.0, 0.0, 1.0));
}

// Extracts `src_premul * matte` (inline or from blurred `aux_tex`) and averages `step_x x step_y`.
@compute @workgroup_size(8, 8, 1)
fn extract_dark_down(@builtin(global_invocation_id) gid: vec3<u32>) {
    let p = vec2<i32>(gid.xy);
    if p.x >= u.dst.z || p.y >= u.dst.w {
        return;
    }
    let out_coord = u.dst.xy + p;
    let sx = u.grid.z;
    let sy = u.grid.w;
    let base_rel = out_coord * vec2<i32>(sx, sy);
    let use_aux_matte = u.aux_info.z != 0;
    var sum = vec4<f32>(0.0);
    for (var dy = 0; dy < sy; dy = dy + 1) {
        for (var dx = 0; dx < sx; dx = dx + 1) {
            let rel_px = base_rel + vec2<i32>(dx, dy);
            let layer_px = u.grid.xy + rel_px;
            let c = load_src_premul(layer_px);
            var m: f32;
            if use_aux_matte {
                let clamped_rel = clamp(
                    layer_px,
                    u.src.xy,
                    u.src.xy + u.src.zw - vec2<i32>(1),
                ) - u.grid.xy;
                m = clamp(sample_aux_bilinear(clamped_rel, u.aux_info.x, u.aux_info.y).x, 0.0, 1.0);
            } else {
                m = compute_matte(c.rgb);
            }
            sum = sum + c * m;
        }
    }
    let avg = sum / f32(sx * sy);
    textureStore(out_img, vec2<u32>(gid.xy), avg);
}

// Box-averages `step_x x step_y` (each 1 or 2) from a level texture into the next pyramid level.
@compute @workgroup_size(8, 8, 1)
fn downsample(@builtin(global_invocation_id) gid: vec3<u32>) {
    let p = vec2<i32>(gid.xy);
    if p.x >= u.dst.z || p.y >= u.dst.w {
        return;
    }
    let out_coord = u.dst.xy + p;
    let sx = u.grid.x;
    let sy = u.grid.y;
    let base = out_coord * vec2<i32>(sx, sy);
    var sum = vec4<f32>(0.0);
    for (var dy = 0; dy < sy; dy = dy + 1) {
        for (var dx = 0; dx < sx; dx = dx + 1) {
            sum = sum + load_level(src_tex, u.src, base + vec2<i32>(dx, dy));
        }
    }
    textureStore(out_img, vec2<u32>(gid.xy), sum / f32(sx * sy));
}

// Separable 1D horizontal symmetric FIR convolution (radius <= 44) with workgroup caching.
@compute @workgroup_size(128, 1, 1)
fn conv_h(
    @builtin(global_invocation_id) gid: vec3<u32>,
    @builtin(local_invocation_id) lid: vec3<u32>,
    @builtin(workgroup_id) wid: vec3<u32>,
) {
    let y = i32(wid.y);
    if y >= u.dst.w {
        return;
    }
    let r = u.grid.x;
    let base_x = u.dst.x + i32(wid.x) * 128;
    let coord_y = u.dst.y + y;
    let total = 128 + 2 * MAX_TAPS;
    for (var idx = i32(lid.x); idx < total; idx = idx + 128) {
        let sx = base_x + idx - MAX_TAPS;
        sm_line[idx] = load_level(src_tex, u.src, vec2<i32>(sx, coord_y));
    }
    workgroupBarrier();

    let ox = i32(gid.x);
    if ox < u.dst.z {
        let center = i32(lid.x) + MAX_TAPS;
        var acc = sm_line[center] * weight_at(0);
        for (var k = 1; k <= r; k = k + 1) {
            acc = acc + (sm_line[center - k] + sm_line[center + k]) * weight_at(k);
        }
        textureStore(out_img, vec2<u32>(u32(ox), u32(y)), acc);
    }
}

// Separable 1D vertical symmetric FIR convolution (radius <= 44) with coalesced 8-column tile.
// Dispatch: ceil(dst.w / 8) x ceil(dst.h / 32) x 1.
@compute @workgroup_size(8, 16, 1)
fn conv_v(
    @builtin(local_invocation_id) lid: vec3<u32>,
    @builtin(workgroup_id) wid: vec3<u32>,
) {
    let ox = i32(wid.x) * 8 + i32(lid.x);
    let base_y = i32(wid.y) * 32;
    let coord_x = u.dst.x + ox;
    let r = u.grid.x;
    let rows = 32 + 2 * MAX_TAPS;

    // Load 120 rows x 8 cols into shared memory (16 threads per column -> 7..8 loads each).
    for (var row = i32(lid.y); row < rows; row = row + 16) {
        let sy = u.dst.y + base_y + row - MAX_TAPS;
        sm_tile[row * 8 + i32(lid.x)] = load_level(src_tex, u.src, vec2<i32>(coord_x, sy));
    }
    workgroupBarrier();

    if ox >= u.dst.z {
        return;
    }

    let lx = i32(lid.x);
    for (var pass_i = 0; pass_i < 2; pass_i = pass_i + 1) {
        let oy = base_y + i32(lid.y) + pass_i * 16;
        if oy < u.dst.w {
            let cy = i32(lid.y) + pass_i * 16 + MAX_TAPS;
            var acc = sm_tile[cy * 8 + lx] * weight_at(0);
            for (var k = 1; k <= r; k = k + 1) {
                let top = sm_tile[(cy - k) * 8 + lx];
                let bot = sm_tile[(cy + k) * 8 + lx];
                acc = acc + (top + bot) * weight_at(k);
            }
            textureStore(out_img, vec2<u32>(u32(ox), u32(oy)), acc);
        }
    }
}

// Final full-resolution composite (or View = Matte output).
@compute @workgroup_size(8, 8, 1)
fn compose(@builtin(global_invocation_id) gid: vec3<u32>) {
    let pixel = vec2<i32>(gid.xy);
    if pixel.x >= u.dst.z || pixel.y >= u.dst.w {
        return;
    }
    let layer_px = u.dst.xy + pixel;
    let rel_px = layer_px - u.grid.xy;
    let src_c = load_src_premul(layer_px);
    let mode = u.aux_info.z;

    if mode == 1 {
        // View = Matte (unblurred)
        let m = compute_matte(src_c.rgb);
        let out_c = mix(vec4<f32>(m, m, m, 1.0), src_c, u.params_f.w);
        textureStore(out_img, vec2<u32>(pixel), fx_stored(out_c, u.origin.w));
        return;
    }
    if mode == 2 {
        // View = Matte (blurred in aux_tex)
        let m = clamp(sample_aux_bilinear(rel_px, u.aux_info.x, u.aux_info.y).x, 0.0, 1.0);
        let out_c = mix(vec4<f32>(m, m, m, 1.0), src_c, u.params_f.w);
        textureStore(out_img, vec2<u32>(pixel), fx_stored(out_c, u.origin.w));
        return;
    }

    // View = Output
    let blur_dark = sample_aux_bilinear(rel_px, u.aux_info.x, u.aux_info.y);
    let amt = u.params_f.z;
    let mix_orig = u.params_f.w;

    let ba = clamp(blur_dark.a * amt, 0.0, 1.0);
    let ga = ba + src_c.a * (1.0 - ba);
    let sr = select(vec3<f32>(0.0), src_c.rgb / src_c.a, src_c.a > 1e-6);
    let glow_straight = blur_dark.rgb * amt + sr * (1.0 - ba);
    let glow_premul = vec4<f32>(glow_straight * ga, ga);
    let out_c = mix(glow_premul, src_c, mix_orig);
    textureStore(out_img, vec2<u32>(pixel), fx_stored(out_c, u.origin.w));
}
