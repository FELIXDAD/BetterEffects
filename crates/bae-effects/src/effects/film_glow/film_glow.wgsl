// Threshold + highlight boost + desaturation extraction, pyramid 2-box tent blur
// (Transparent / Repeat / Reflect edge modes), and composite for BCC+ Film Glow
// (`bae.effects/film-glow`).
//
// Pipeline:
// 1. Pre-blur extraction (`Threshold w Boost + Desat`):
//      Operates on premultiplied RGB directly, symmetric under channel permutations,
//      linear in Intensity and Color.rgb:
//        t = max(rgb - th, 0)
//        p1 = pow(rgb, PX) * pow(t, PTX)
//        p2 = pow(rgb, MX) * pow(t, MTX)
//        def = th > 0 ? max(1 - clamp(rgb / th, 0, 1)^4, 0) : 0
//        u_a = max(0, A0 * t_a + K * t_a * (p1_b + p1_c) + M * (p2_b + p2_c)
//                     - W * th^PW * (def_b + def_c))
//        pre = u * Color.rgb * (Intensity / 100)
// 2. Blur:
//      Separable 2-pass fractional box (= tent) kernel with box half-radius
//      r_box = 0.717 * Radius * (RadiusAxis / 100) * (layer_height / 512).
//      Evaluated at 1x when 2*r_box <= 36 px, or on a power-of-two box-averaged
//      pyramid with variance compensation and layer-anchored edge handling
//      (Transparent / Repeat / Reflect) so ROI tiling matches full-frame output.
// 3. Composite:
//      glow_alpha = clamp(max(G.r, G.g, G.b), 0, 1)
//      View = Output: Screen (unclamped HDR max(I, G) when I > 1 or G > 1),
//                     Add (I + G), or Normal (G + I * (1 - glow_alpha)),
//                     with Porter-Duff Over alpha and Mix with Original before
//                     final Store clamping (`fx_stored`).
//      View = Glow:   vec4(G.rgb, glow_alpha)
//      View = Threshold: per-channel hard threshold `(rgb > th) ? rgb : 0`, alpha preserved
//      View = Threshold w Boost + Desat: `vec4(pre, src.a)`

struct FilmGlowUniform {
    // Output rect of current pass: (x0, y0, width, height).
    dst: vec4<i32>,
    // Source rect of current pass: (x0, y0, width, height).
    src: vec4<i32>,
    // src texture origin (xy), input alpha mode (0 premul, 1 straight, 2 opaque) (z),
    // output Store mode (w).
    origin: vec4<u32>,
    // extract / compose: (layer_x0, layer_y0, step_x, step_y).
    // downsample:        (step_x, step_y, prev_layer_w, prev_layer_h).
    // conv_h / conv_v:   (radius, edge_mode, coarse_layer_w, coarse_layer_h).
    grid: vec4<i32>,
    // Auxiliary texture rect (blurred glow): (x0, y0, width, height).
    // extract_glow_down: (layer_w, layer_h, edge_mode, 0).
    aux_rect: vec4<i32>,
    // compose: (aux_fx, aux_fy, view_mode, blend_mode).
    // downsample: (edge_mode, 0, 0, 0).
    aux_info: vec4<i32>,
    // (threshold, mix_orig, d_scale, 0.0).
    params_f: vec4<f32>,
    // (gain_r, gain_g, gain_b, 0.0) = Color.rgb * (Intensity / 100.0).
    gain_rgb: vec4<f32>,
    // Symmetric 1D tent FIR weights for offsets 0..=44 packed into 12 vec4s.
    weights: array<vec4<f32>, 12>,
}

@group(0) @binding(0) var<uniform> u: FilmGlowUniform;
@group(0) @binding(1) var src_tex: texture_2d<f32>;
@group(0) @binding(2) var aux_tex: texture_2d<f32>;
@group(0) @binding(3) var out_img: texture_storage_2d<WORKING_FORMAT, write>;

const MAX_TAPS: i32 = 44;

// Calibrated Boost + Desat coefficients (Intensity = 100, Desaturation = 100).
const FG_A0: f32 = 1.236859;
const FG_K: f32 = 2.217985;
const FG_M: f32 = 1.271497;
const FG_PX: f32 = 0.706089;
const FG_PTX: f32 = 1.725293;
const FG_MX: f32 = 1.880691;
const FG_MTX: f32 = 1.178892;

const EDGE_TRANSPARENT: i32 = 1;
const EDGE_REPEAT: i32 = 2;
const EDGE_REFLECT: i32 = 3;

const VIEW_OUTPUT: i32 = 1;
const VIEW_GLOW: i32 = 2;
const VIEW_THRESHOLD: i32 = 3;
const VIEW_THRESHOLD_BOOST_DESAT: i32 = 4;

const BLEND_NORMAL: i32 = 2;
const BLEND_SCREEN: i32 = 6;
const BLEND_ADD: i32 = 14;

// Shared memory for separable 1D convolution:
// - conv_h: 128 output px + 2*44 halo = 216 vec4<f32> (3,456 bytes)
// - conv_v: 8 cols * (32 output rows + 2*44 halo = 120 rows) = 960 vec4<f32> (15,360 bytes)
var<workgroup> sm_line: array<vec4<f32>, 216>;
var<workgroup> sm_tile: array<vec4<f32>, 960>;

fn pow_pos(x: f32, e: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    return pow(x, e);
}

fn eval_boost_desat(premul_rgb: vec3<f32>) -> vec3<f32> {
    let th = u.params_f.x;
    let d_scale = u.params_f.z;
    let c = max(premul_rgb, vec3<f32>(0.0));
    let t = max(c - vec3<f32>(th), vec3<f32>(0.0));

    let p1r = pow_pos(c.r, FG_PX) * pow_pos(t.r, FG_PTX);
    let p1g = pow_pos(c.g, FG_PX) * pow_pos(t.g, FG_PTX);
    let p1b = pow_pos(c.b, FG_PX) * pow_pos(t.b, FG_PTX);

    let p2r = pow_pos(c.r, FG_MX) * pow_pos(t.r, FG_MTX);
    let p2g = pow_pos(c.g, FG_MX) * pow_pos(t.g, FG_MTX);
    let p2b = pow_pos(c.b, FG_MX) * pow_pos(t.b, FG_MTX);

    var def = vec3<f32>(0.0);
    if th > 1e-6 {
        let q = clamp(c / th, vec3<f32>(0.0), vec3<f32>(1.0));
        let q2 = q * q;
        def = max(vec3<f32>(1.0) - q2 * q2, vec3<f32>(0.0));
    }

    let ur = max(0.0, FG_A0 * t.r + FG_K * t.r * (p1g + p1b) + FG_M * (p2g + p2b) - d_scale * (def.g + def.b));
    let ug = max(0.0, FG_A0 * t.g + FG_K * t.g * (p1r + p1b) + FG_M * (p2r + p2b) - d_scale * (def.r + def.b));
    let ub = max(0.0, FG_A0 * t.b + FG_K * t.b * (p1r + p1g) + FG_M * (p2r + p2g) - d_scale * (def.r + def.g));

    return vec3<f32>(ur, ug, ub) * u.gain_rgb.rgb;
}

fn map_edge_coord(v_in: i32, limit: i32, edge_mode: i32) -> i32 {
    if limit <= 1 {
        if edge_mode == EDGE_TRANSPARENT && v_in != 0 {
            return -1;
        }
        return 0;
    }
    if edge_mode == EDGE_TRANSPARENT {
        if v_in < 0 || v_in >= limit {
            return -1;
        }
        return v_in;
    }
    if edge_mode == EDGE_REPEAT {
        return clamp(v_in, 0, limit - 1);
    }
    // EDGE_REFLECT: mirror around 0 and limit - 1.
    var v = v_in;
    let max_i = limit - 1;
    let period = 2 * max_i;
    v = v % period;
    if v < 0 {
        v = v + period;
    }
    if v > max_i {
        v = period - v;
    }
    return v;
}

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

fn load_level_edge(
    tex: texture_2d<f32>,
    rect: vec4<i32>,
    coord: vec2<i32>,
    limit: vec2<i32>,
    edge_mode: i32,
) -> vec4<f32> {
    let mx = map_edge_coord(coord.x, limit.x, edge_mode);
    let my = map_edge_coord(coord.y, limit.y, edge_mode);
    if mx < 0 || my < 0 {
        return vec4<f32>(0.0);
    }
    let c = clamp(vec2<i32>(mx, my), rect.xy, rect.xy + rect.zw - vec2<i32>(1)) - rect.xy;
    return textureLoad(tex, vec2<u32>(c), 0);
}

fn load_level_clamped(tex: texture_2d<f32>, rect: vec4<i32>, coord: vec2<i32>) -> vec4<f32> {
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
    let c00 = load_level_clamped(aux_tex, u.aux_rect, i0);
    let c10 = load_level_clamped(aux_tex, u.aux_rect, i0 + vec2<i32>(1, 0));
    let c01 = load_level_clamped(aux_tex, u.aux_rect, i0 + vec2<i32>(0, 1));
    let c11 = load_level_clamped(aux_tex, u.aux_rect, i0 + vec2<i32>(1, 1));
    return mix(mix(c00, c10, t.x), mix(c01, c11, t.x), t.y);
}

fn weight_at(k: i32) -> f32 {
    return u.weights[u32(k) >> 2u][u32(k) & 3u];
}

// Extracts Boost + Desat pre-blur glow from `src_tex` and averages a `step_x x step_y` block.
@compute @workgroup_size(8, 8, 1)
fn extract_glow_down(@builtin(global_invocation_id) gid: vec3<u32>) {
    let p = vec2<i32>(gid.xy);
    if p.x >= u.dst.z || p.y >= u.dst.w {
        return;
    }
    let out_coord = u.dst.xy + p;
    let sx = u.grid.z;
    let sy = u.grid.w;
    let layer_w = u.aux_rect.x;
    let layer_h = u.aux_rect.y;
    let edge_mode = u.aux_rect.z;
    let base_rel = out_coord * vec2<i32>(sx, sy);

    var sum = vec3<f32>(0.0);
    for (var dy = 0; dy < sy; dy = dy + 1) {
        let ry = map_edge_coord(base_rel.y + dy, layer_h, edge_mode);
        for (var dx = 0; dx < sx; dx = dx + 1) {
            let rx = map_edge_coord(base_rel.x + dx, layer_w, edge_mode);
            if rx >= 0 && ry >= 0 {
                let c = load_src_premul(u.grid.xy + vec2<i32>(rx, ry));
                sum = sum + eval_boost_desat(c.rgb);
            }
        }
    }
    let avg = sum / f32(sx * sy);
    textureStore(out_img, vec2<u32>(gid.xy), vec4<f32>(avg, 1.0));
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
    let limit = vec2<i32>(u.grid.z, u.grid.w);
    let edge_mode = u.aux_info.x;
    let base = out_coord * vec2<i32>(sx, sy);

    var sum = vec4<f32>(0.0);
    for (var dy = 0; dy < sy; dy = dy + 1) {
        for (var dx = 0; dx < sx; dx = dx + 1) {
            sum = sum + load_level_edge(src_tex, u.src, base + vec2<i32>(dx, dy), limit, edge_mode);
        }
    }
    textureStore(out_img, vec2<u32>(gid.xy), sum / f32(sx * sy));
}

// Separable 1D horizontal symmetric tent FIR convolution (radius <= 44) with workgroup caching.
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
    let edge_mode = u.grid.y;
    let limit = vec2<i32>(u.grid.z, u.grid.w);
    let base_x = u.dst.x + i32(wid.x) * 128;
    let coord_y = u.dst.y + y;
    let total = 128 + 2 * MAX_TAPS;
    for (var idx = i32(lid.x); idx < total; idx = idx + 128) {
        let sx = base_x + idx - MAX_TAPS;
        sm_line[idx] = load_level_edge(src_tex, u.src, vec2<i32>(sx, coord_y), limit, edge_mode);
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

// Separable 1D vertical symmetric tent FIR convolution (radius <= 44) with coalesced 8-column tile.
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
    let edge_mode = u.grid.y;
    let limit = vec2<i32>(u.grid.z, u.grid.w);
    let rows = 32 + 2 * MAX_TAPS;

    for (var row = i32(lid.y); row < rows; row = row + 16) {
        let sy = u.dst.y + base_y + row - MAX_TAPS;
        sm_tile[row * 8 + i32(lid.x)] =
            load_level_edge(src_tex, u.src, vec2<i32>(coord_x, sy), limit, edge_mode);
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

fn screen_channel(a: f32, b: f32) -> f32 {
    if a > 1.0 || b > 1.0 {
        return max(a, b);
    }
    return a + b - a * b;
}

// Final full-resolution composite (Output / Glow / Threshold / Threshold w Boost + Desat).
@compute @workgroup_size(8, 8, 1)
fn compose(@builtin(global_invocation_id) gid: vec3<u32>) {
    let pixel = vec2<i32>(gid.xy);
    if pixel.x >= u.dst.z || pixel.y >= u.dst.w {
        return;
    }
    let layer_px = u.dst.xy + pixel;
    let rel_px = layer_px - u.grid.xy;
    let src_c = load_src_premul(layer_px);
    let view_mode = u.aux_info.z;
    let blend_mode = u.aux_info.w;
    let th = u.params_f.x;
    let mix_orig = u.params_f.y;

    if view_mode == VIEW_THRESHOLD {
        let out_rgb = select(vec3<f32>(0.0), src_c.rgb, src_c.rgb > vec3<f32>(th));
        let out_c = mix(vec4<f32>(out_rgb, src_c.a), src_c, mix_orig);
        textureStore(out_img, vec2<u32>(pixel), fx_stored(out_c, u.origin.w));
        return;
    }

    if view_mode == VIEW_THRESHOLD_BOOST_DESAT {
        let pre = eval_boost_desat(src_c.rgb);
        let out_c = mix(vec4<f32>(pre, src_c.a), src_c, mix_orig);
        textureStore(out_img, vec2<u32>(pixel), fx_stored(out_c, u.origin.w));
        return;
    }

    // Obtain blurred glow (or inline when Radius == 0, signaled by aux_fx == 0).
    var g: vec3<f32>;
    if u.aux_info.x <= 0 {
        g = eval_boost_desat(src_c.rgb);
    } else {
        g = max(sample_aux_bilinear(rel_px, u.aux_info.x, u.aux_info.y).rgb, vec3<f32>(0.0));
    }
    let ga = clamp(max(max(g.r, g.g), g.b), 0.0, 1.0);

    if view_mode == VIEW_GLOW {
        let out_c = mix(vec4<f32>(g, ga), src_c, mix_orig);
        textureStore(out_img, vec2<u32>(pixel), fx_stored(out_c, u.origin.w));
        return;
    }

    // View = Output
    var blended_rgb: vec3<f32>;
    if blend_mode == BLEND_ADD {
        blended_rgb = src_c.rgb + g;
    } else if blend_mode == BLEND_NORMAL {
        blended_rgb = g + src_c.rgb * (1.0 - ga);
    } else {
        // BLEND_SCREEN (default)
        blended_rgb = vec3<f32>(
            screen_channel(src_c.r, g.r),
            screen_channel(src_c.g, g.g),
            screen_channel(src_c.b, g.b),
        );
    }
    let blended_a = src_c.a + ga * (1.0 - src_c.a);
    let out_c = mix(vec4<f32>(blended_rgb, blended_a), src_c, mix_orig);
    textureStore(out_img, vec2<u32>(pixel), fx_stored(out_c, u.origin.w));
}
