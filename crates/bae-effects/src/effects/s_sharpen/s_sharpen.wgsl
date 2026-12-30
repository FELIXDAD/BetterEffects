// Clean-room GPU stand-in for Sapphire S_Sharpen (`bae.effects.s_sharpen`).
//
// Quality = Best:
//   Four-scale edge-preserving Domain Transform Normalized Convolution (DT-NC)
//   at sigma_k = [0.5, 1.0, 2.0, 4.0] * Small Detail Size * scale, followed by
//   per-band detail reconstruction tanh(17/16 * g_k * (B_k - B_{k+1})) where
//   g_k = 1 + Sharpen Amp * chan_gain * (Scale_k - 1).
//   When Sharpen Luma == 1 and Sharpen Chroma == 1, RGB is filtered jointly
//   under the L1 mean metric and scaled by (Red, Green, Blue). Otherwise,
//   luminance Y = dot(rgb, [5/16, 8/16, 3/16]) and chroma C = rgb - Y are
//   packed into a single vec4 (C.rgb, Y) and filtered simultaneously under
//   their own metrics with gains (Chroma, Luma).
//
//   Execution paths:
//   - Local tiled path (N = 2 DT-NC, 64x4 horizontal / 4x64 vertical workgroups,
//     single-pass it=0, precomputed per-step edge diffs, early-exit r0 loop with
//     exact single boundary r1 check, compile-time SPLIT_YC & tile-size variants,
//     <= 9.6 KB shared memory for 100% SM occupancy):
//     * Small radii (halo_3 <= 18, covering Small Detail Size <= 1.85 at 1x):
//       all 4 bands run at full resolution.
//     * Medium radii (1.85 < SDS <= 6.0 at 1x): B_1 and B_2 run at full
//       resolution while B_3 and B_4 run on a layer-anchored 2x2 downsampled
//       grid and are fused in `dt_v_2_combine` via 4-tap joint bilateral
//       upsampling against full-resolution `work`.
//   - Arbitrary-radius path (SDS > 6.0 at 1x): exact N = 3 HV-HV-HV 1D passes.
//
// Quality = Fast:
//   Three-pass separable box blur with half-sample reflection in layer bounds,
//   total half-radius R = round(Sharpen Width * scale) split evenly across the
//   three passes, followed by Luma/Chroma/RGB unsharp masking.

struct SSharpenUniform {
    // 0: Output rect of the current pass: (x0, y0, width, height).
    dst: vec4<i32>,
    // 16: Primary source rect: (x0, y0, width, height).
    src: vec4<i32>,
    // 32: (src_origin_x, src_origin_y, input_alpha_mode, store_mode).
    origin: vec4<u32>,
    // 48: (opacity_mode [1=AllOpaque,2=Normal,3=AsPremult], split_yc [0/1], halo_or_r0, flags_or_axis).
    cfg: vec4<u32>,
    // 64: Valid domain bounds in current grid coords: (x0, y0, x1, y1).
    bounds: vec4<i32>,
    // 80: Auxiliary rect 0 (e.g. need_h or cur rect): (x0, y0, w, h).
    extra_i: vec4<i32>,
    // 96: dt_h_2 / dt_v_2 / dt_v_2_combine: (sigma_a, ratio_a, sigma_b, ratio_b).
    ratios: vec4<f32>,
    // 112: (et, amp, luma, chroma).
    params_a: vec4<f32>,
    // 128: (scale_tiny, scale_small, scale_med, scale_large).
    scales: vec4<f32>,
    // 144: Best: chan_gain (R,G,B,1) or (C,C,C,L). Fast: (R, G, B, 0).
    chan: vec4<f32>,
    // 160: Auxiliary rect 1 (for dt_v_2_combine: B_3/B_4 rect): (x0, y0, w, h).
    aux_rect: vec4<i32>,
    // 176: Layer origin & half-grid rect (for JBU): (layer_x0, layer_y0, half_x0, half_y0).
    jbu_i: vec4<i32>,
}

@group(0) @binding(0) var<uniform> u: SSharpenUniform;
@group(0) @binding(1) var tex_in: texture_2d<f32>;
@group(0) @binding(2) var tex_b0: texture_2d<f32>;
@group(0) @binding(3) var tex_b1: texture_2d<f32>;
@group(0) @binding(4) var tex_b2: texture_2d<f32>;
@group(0) @binding(5) var tex_b3: texture_2d<f32>;
@group(0) @binding(6) var tex_work: texture_2d<f32>;
@group(0) @binding(10) var out_0: texture_storage_2d<WORKING_FORMAT, write>;
@group(0) @binding(11) var out_h0: texture_storage_2d<rgba16float, write>;
@group(0) @binding(12) var out_h1: texture_storage_2d<rgba16float, write>;

const LUMA_W: vec3<f32> = vec3<f32>(0.3125, 0.5, 0.1875);
const INV_SQRT_15: f32 = 0.2581988897471611;
const TANH_GAIN: f32 = 1.0625;
const HALF_MAX: f32 = 65504.0;

// Compile-time specialized constants replaced per kernel variant:
const SPLIT_YC: bool = SPLIT_YC_VAL;
const DT_TILE: i32 = DT_TILE_VAL;
const DT_STRIDE: i32 = DT_STRIDE_VAL;

// Local 2D-block DT-NC shared memory (8.25 KB small tile / 9.56 KB med tile -> 100% SM occupancy).
var<workgroup> sm_step: array<vec2<f32>, DT_SLOTS_VAL>;
var<workgroup> sm_a: array<vec2<u32>, DT_SLOTS_VAL>;
var<workgroup> sm_b: array<vec2<u32>, DT_SLOTS_VAL>;

// Fast-mode 1D tiled sliding window: 256 + 2 * 66 = 388 slots (6,208 B total).
const FAST_TILE: i32 = 256;
var<workgroup> sm_fa: array<vec2<u32>, 388>;
var<workgroup> sm_fb: array<vec2<u32>, 388>;

fn pack4(v: vec4<f32>) -> vec2<u32> {
    let c = clamp(v, vec4<f32>(-HALF_MAX), vec4<f32>(HALF_MAX));
    return vec2<u32>(pack2x16float(c.xy), pack2x16float(c.zw));
}

fn unpack4(p: vec2<u32>) -> vec4<f32> {
    return vec4<f32>(unpack2x16float(p.x), unpack2x16float(p.y));
}

fn load_in_premul(px: vec2<i32>) -> vec4<f32> {
    let clamped = clamp(px, u.src.xy, u.src.xy + u.src.zw - vec2<i32>(1));
    let local = vec2<u32>(clamped - u.src.xy) + u.origin.xy;
    let c = textureLoad(tex_in, local, 0);
    if u.origin.z == 2u {
        return vec4<f32>(c.rgb, 1.0);
    }
    if u.origin.z == 1u {
        return vec4<f32>(c.rgb * c.a, c.a);
    }
    return c;
}

fn premul_to_work_rgb(c: vec4<f32>) -> vec3<f32> {
    if u.cfg.x == 2u {
        return c.rgb;
    }
    return select(vec3<f32>(0.0), c.rgb / c.a, c.a > 1e-6);
}

fn load_work_packed(px: vec2<i32>) -> vec4<f32> {
    let c = load_in_premul(px);
    let w_rgb = premul_to_work_rgb(c);
    if u.cfg.y != 0u {
        let y = dot(w_rgb, LUMA_W);
        return vec4<f32>(w_rgb - vec3<f32>(y), y);
    }
    return vec4<f32>(w_rgb, c.a);
}

fn finalize_output(out_rgb: vec3<f32>, alpha: f32) -> vec4<f32> {
    var premul: vec4<f32>;
    if u.cfg.x == 1u {
        premul = vec4<f32>(out_rgb, 1.0);
    } else if u.cfg.x == 3u {
        premul = vec4<f32>(out_rgb * alpha, alpha);
    } else {
        premul = vec4<f32>(select(vec3<f32>(0.0), out_rgb, alpha > 1e-6), alpha);
    }
    return fx_stored(premul, u.origin.w);
}

fn safe_tanh4(x: vec4<f32>) -> vec4<f32> {
    return tanh(clamp(x, vec4<f32>(-20.0), vec4<f32>(20.0)));
}

fn reconstruct_best(
    b0: vec4<f32>,
    b1: vec4<f32>,
    b2: vec4<f32>,
    b3: vec4<f32>,
    b4: vec4<f32>,
    alpha: f32,
) -> vec4<f32> {
    let amp = u.params_a.y;
    let cg = u.chan;
    let g0 = vec4<f32>(1.0) + amp * cg * (u.scales.x - 1.0);
    let g1 = vec4<f32>(1.0) + amp * cg * (u.scales.y - 1.0);
    let g2 = vec4<f32>(1.0) + amp * cg * (u.scales.z - 1.0);
    let g3 = vec4<f32>(1.0) + amp * cg * (u.scales.w - 1.0);
    let res = b4
        + safe_tanh4(TANH_GAIN * g0 * (b0 - b1))
        + safe_tanh4(TANH_GAIN * g1 * (b1 - b2))
        + safe_tanh4(TANH_GAIN * g2 * (b2 - b3))
        + safe_tanh4(TANH_GAIN * g3 * (b3 - b4));
    let out_rgb = select(res.rgb, res.rgb + vec3<f32>(res.a), u.cfg.y != 0u);
    return finalize_output(out_rgb, alpha);
}

fn finalize_fast(orig_rgb: vec3<f32>, blur_rgb: vec3<f32>, alpha: f32) -> vec4<f32> {
    let d = orig_rgb - blur_rgb;
    let amp = u.params_a.y;
    let rgb_g = u.chan.rgb;
    var out_rgb: vec3<f32>;
    if u.cfg.y == 0u {
        out_rgb = orig_rgb + amp * rgb_g * d;
    } else {
        let yd = dot(d, LUMA_W);
        let luma = u.params_a.z;
        let chroma = u.params_a.w;
        out_rgb = orig_rgb + amp * (vec3<f32>(luma * yd) + chroma * rgb_g * (d - vec3<f32>(yd)));
    }
    return finalize_output(out_rgb, alpha);
}

fn reflect_index(coord: i32, lo: i32, hi: i32) -> i32 {
    let n = hi - lo;
    if n <= 1 {
        return lo;
    }
    let period = 2 * n;
    var k = (coord - lo) % period;
    if k < 0 {
        k += period;
    }
    if k >= n {
        k = period - 1 - k;
    }
    return lo + k;
}

// ============================================================================
// Exact early-exit r0 loop with single-pixel boundary r1 check.
// Since step >= 1.0, at most one pixel on each side can lie in (r0, r1].
// Compile-time SPLIT_YC eliminates all Y code/registers for RGB-only passes.
// ============================================================================
fn dt_eval_a(base: i32, s: i32, valid_lo: i32, valid_hi: i32, ratio: f32, r: f32) -> vec4<f32> {
    let center = unpack4(sm_a[base + s]);
    if r <= 0.0 {
        return center;
    }
    let r0 = floor(r);
    let r1 = r0 + 1.0;
    let fr = r - r0;
    let ir1 = i32(r1);
    let lo = max(valid_lo, s - ir1);
    let hi = min(valid_hi, s + ir1);

    var sum0 = center.rgb;
    var cnt0 = 1.0;
    var sum1 = vec3<f32>(0.0);
    var cnt1 = 0.0;

    var dc = 0.0;
    for (var j = s - 1; j >= lo; j--) {
        dc += 1.0 + ratio * sm_step[base + j + 1].x;
        if dc > r0 {
            if dc <= r1 {
                sum1 += unpack4(sm_a[base + j]).rgb;
                cnt1 += 1.0;
            }
            break;
        }
        sum0 += unpack4(sm_a[base + j]).rgb;
        cnt0 += 1.0;
    }
    dc = 0.0;
    for (var j = s + 1; j <= hi; j++) {
        dc += 1.0 + ratio * sm_step[base + j].x;
        if dc > r0 {
            if dc <= r1 {
                sum1 += unpack4(sm_a[base + j]).rgb;
                cnt1 += 1.0;
            }
            break;
        }
        sum0 += unpack4(sm_a[base + j]).rgb;
        cnt0 += 1.0;
    }
    let out_rgb = mix(sum0 / cnt0, (sum0 + sum1) / (cnt0 + cnt1), fr);

    if !SPLIT_YC {
        return vec4<f32>(out_rgb, center.a);
    }

    var sy0 = center.a;
    var cy0 = 1.0;
    var sy1 = 0.0;
    var cy1 = 0.0;

    var dy = 0.0;
    for (var j = s - 1; j >= lo; j--) {
        dy += 1.0 + ratio * sm_step[base + j + 1].y;
        if dy > r0 {
            if dy <= r1 {
                sy1 += unpack2x16float(sm_a[base + j].y).y;
                cy1 += 1.0;
            }
            break;
        }
        sy0 += unpack2x16float(sm_a[base + j].y).y;
        cy0 += 1.0;
    }
    dy = 0.0;
    for (var j = s + 1; j <= hi; j++) {
        dy += 1.0 + ratio * sm_step[base + j].y;
        if dy > r0 {
            if dy <= r1 {
                sy1 += unpack2x16float(sm_a[base + j].y).y;
                cy1 += 1.0;
            }
            break;
        }
        sy0 += unpack2x16float(sm_a[base + j].y).y;
        cy0 += 1.0;
    }
    return vec4<f32>(out_rgb, mix(sy0 / cy0, (sy0 + sy1) / (cy0 + cy1), fr));
}

fn dt_eval_b(base: i32, s: i32, valid_lo: i32, valid_hi: i32, ratio: f32, r: f32) -> vec4<f32> {
    let center = unpack4(sm_b[base + s]);
    if r <= 0.0 {
        return center;
    }
    let r0 = floor(r);
    let r1 = r0 + 1.0;
    let fr = r - r0;
    let ir1 = i32(r1);
    let lo = max(valid_lo, s - ir1);
    let hi = min(valid_hi, s + ir1);

    var sum0 = center.rgb;
    var cnt0 = 1.0;
    var sum1 = vec3<f32>(0.0);
    var cnt1 = 0.0;

    var dc = 0.0;
    for (var j = s - 1; j >= lo; j--) {
        dc += 1.0 + ratio * sm_step[base + j + 1].x;
        if dc > r0 {
            if dc <= r1 {
                sum1 += unpack4(sm_b[base + j]).rgb;
                cnt1 += 1.0;
            }
            break;
        }
        sum0 += unpack4(sm_b[base + j]).rgb;
        cnt0 += 1.0;
    }
    dc = 0.0;
    for (var j = s + 1; j <= hi; j++) {
        dc += 1.0 + ratio * sm_step[base + j].x;
        if dc > r0 {
            if dc <= r1 {
                sum1 += unpack4(sm_b[base + j]).rgb;
                cnt1 += 1.0;
            }
            break;
        }
        sum0 += unpack4(sm_b[base + j]).rgb;
        cnt0 += 1.0;
    }
    let out_rgb = mix(sum0 / cnt0, (sum0 + sum1) / (cnt0 + cnt1), fr);

    if !SPLIT_YC {
        return vec4<f32>(out_rgb, center.a);
    }

    var sy0 = center.a;
    var cy0 = 1.0;
    var sy1 = 0.0;
    var cy1 = 0.0;

    var dy = 0.0;
    for (var j = s - 1; j >= lo; j--) {
        dy += 1.0 + ratio * sm_step[base + j + 1].y;
        if dy > r0 {
            if dy <= r1 {
                sy1 += unpack2x16float(sm_b[base + j].y).y;
                cy1 += 1.0;
            }
            break;
        }
        sy0 += unpack2x16float(sm_b[base + j].y).y;
        cy0 += 1.0;
    }
    dy = 0.0;
    for (var j = s + 1; j <= hi; j++) {
        dy += 1.0 + ratio * sm_step[base + j].y;
        if dy > r0 {
            if dy <= r1 {
                sy1 += unpack2x16float(sm_b[base + j].y).y;
                cy1 += 1.0;
            }
            break;
        }
        sy0 += unpack2x16float(sm_b[base + j].y).y;
        cy0 += 1.0;
    }
    return vec4<f32>(out_rgb, mix(sy0 / cy0, (sy0 + sy1) / (cy0 + cy1), fr));
}

fn compute_lane_steps(base: i32, tid: i32, n_tile: i32, valid_lo: i32, valid_hi: i32) {
    for (var pass_i = 0; pass_i < 2; pass_i++) {
        let s = tid + pass_i * 64;
        if s < n_tile {
            if s > valid_lo && s <= valid_hi {
                let cur = unpack4(sm_a[base + s]);
                let prev = unpack4(sm_a[base + s - 1]);
                let dr = abs(cur.rgb - prev.rgb);
                sm_step[base + s] = vec2<f32>((dr.r + dr.g + dr.b) * (1.0 / 3.0), abs(cur.a - prev.a));
            } else {
                sm_step[base + s] = vec2<f32>(0.0);
            }
        }
    }
}

// ============================================================================
// Entry 1: Identity RGB with Opacity + Store normalization.
// ============================================================================
@compute @workgroup_size(8, 8, 1)
fn opacity_only(@builtin(global_invocation_id) gid: vec3<u32>) {
    if i32(gid.x) >= u.dst.z || i32(gid.y) >= u.dst.w {
        return;
    }
    let px = u.dst.xy + vec2<i32>(gid.xy);
    let c = load_in_premul(px);
    let w_rgb = premul_to_work_rgb(c);
    textureStore(out_0, vec2<u32>(gid.xy), finalize_output(w_rgb, c.a));
}

// ============================================================================
// Entry 2: Layer-anchored 2x2 box downsample into packed work_half (rgba16f).
// ============================================================================
@compute @workgroup_size(8, 8, 1)
fn downsample_work_2x2(@builtin(global_invocation_id) gid: vec3<u32>) {
    if i32(gid.x) >= u.dst.z || i32(gid.y) >= u.dst.w {
        return;
    }
    let h_coord = u.dst.xy + vec2<i32>(gid.xy);
    let base_px = u.jbu_i.xy + h_coord * 2;
    let b_lo = u.bounds.xy;
    let b_hi = u.bounds.zw - vec2<i32>(1);
    let p00 = load_work_packed(clamp(base_px, b_lo, b_hi));
    let p10 = load_work_packed(clamp(base_px + vec2<i32>(1, 0), b_lo, b_hi));
    let p01 = load_work_packed(clamp(base_px + vec2<i32>(0, 1), b_lo, b_hi));
    let p11 = load_work_packed(clamp(base_px + vec2<i32>(1, 1), b_lo, b_hi));
    let avg = 0.25 * (p00 + p10 + p01 + p11);
    textureStore(out_h0, vec2<u32>(gid.xy), avg);
}

// ============================================================================
// Entry 3: Coalesced 2-scale horizontal N=2 DT-NC (64x4 = 256 threads).
// ============================================================================
@compute @workgroup_size(64, 4, 1)
fn dt_h_2(
    @builtin(local_invocation_id) lid: vec3<u32>,
    @builtin(workgroup_id) wgid: vec3<u32>,
) {
    let tid = i32(lid.x);
    let lane = i32(lid.y);
    let base = lane * DT_STRIDE;
    let out_y = i32(wgid.y) * 4 + lane;
    let gy = u.dst.y + out_y;
    let halo = i32(u.cfg.z);
    let n_tile = DT_TILE + 2 * halo;
    let out_x = i32(wgid.x) * DT_TILE + tid;
    let tile_x0 = u.dst.x + i32(wgid.x) * DT_TILE;
    let origin_x = tile_x0 - halo;
    let valid_lo = max(0, u.bounds.x - origin_x);
    let valid_hi = min(n_tile - 1, (u.bounds.z - 1) - origin_x);
    let prepacked = u.cfg.w != 0u;
    let in_y = out_y < u.dst.w;

    for (var pass_i = 0; pass_i < 2; pass_i++) {
        let s = tid + pass_i * 64;
        if s < n_tile {
            let gx = origin_x + s;
            if in_y && s >= valid_lo && s <= valid_hi {
                var v: vec4<f32>;
                if prepacked {
                    let lc = clamp(vec2<i32>(gx, gy) - u.src.xy, vec2<i32>(0), u.src.zw - vec2<i32>(1));
                    v = textureLoad(tex_work, vec2<u32>(lc), 0);
                } else {
                    v = load_work_packed(vec2<i32>(gx, gy));
                }
                sm_a[base + s] = pack4(v);
            } else {
                sm_a[base + s] = vec2<u32>(0u);
            }
        }
    }
    workgroupBarrier();
    compute_lane_steps(base, tid, n_tile, valid_lo, valid_hi);
    workgroupBarrier();

    let in_out = tid < DT_TILE && out_x < u.dst.z && in_y;
    let out_slot = halo + tid;

    // Scale A: sm_a -> sm_b (single pass!) -> out_h0
    {
        let r0 = 6.0 * u.ratios.x * INV_SQRT_15;
        let r1 = 3.0 * u.ratios.x * INV_SQRT_15;
        let c1 = i32(ceil(r1));
        let s0 = (halo - c1) + tid;
        if s0 >= valid_lo && s0 <= min(valid_hi, halo + DT_TILE - 1 + c1) {
            sm_b[base + s0] = pack4(dt_eval_a(base, s0, valid_lo, valid_hi, u.ratios.y, r0));
        }
        workgroupBarrier();
        if in_out {
            let v = dt_eval_b(base, out_slot, valid_lo, valid_hi, u.ratios.y, r1);
            textureStore(out_h0, vec2<u32>(u32(out_x), u32(out_y)), v);
        }
        workgroupBarrier();
    }

    // Scale B: sm_a (preserved!) -> sm_b (single pass!) -> out_h1
    {
        let r0 = 6.0 * u.ratios.z * INV_SQRT_15;
        let r1 = 3.0 * u.ratios.z * INV_SQRT_15;
        let c1 = i32(ceil(r1));
        let s0 = (halo - c1) + tid;
        if s0 >= valid_lo && s0 <= min(valid_hi, halo + DT_TILE - 1 + c1) {
            sm_b[base + s0] = pack4(dt_eval_a(base, s0, valid_lo, valid_hi, u.ratios.w, r0));
        }
        workgroupBarrier();
        if in_out {
            let v = dt_eval_b(base, out_slot, valid_lo, valid_hi, u.ratios.w, r1);
            textureStore(out_h1, vec2<u32>(u32(out_x), u32(out_y)), v);
        }
    }
}

// ============================================================================
// Entry 4: Coalesced 2-scale vertical N=2 DT-NC (4x64 = 256 threads).
// ============================================================================
@compute @workgroup_size(4, 64, 1)
fn dt_v_2(
    @builtin(local_invocation_id) lid: vec3<u32>,
    @builtin(workgroup_id) wgid: vec3<u32>,
) {
    let tid = i32(lid.y);
    let lane = i32(lid.x);
    let base = lane * DT_STRIDE;
    let out_x = i32(wgid.x) * 4 + lane;
    let gx = u.dst.x + out_x;
    let halo = i32(u.cfg.z);
    let n_tile = DT_TILE + 2 * halo;
    let out_y = i32(wgid.y) * DT_TILE + tid;
    let tile_y0 = u.dst.y + i32(wgid.y) * DT_TILE;
    let origin_y = tile_y0 - halo;
    let need_y0 = u.extra_i.y;
    let need_y1 = u.extra_i.y + u.extra_i.w;
    let valid_lo = max(0, need_y0 - origin_y);
    let valid_hi = min(n_tile - 1, (need_y1 - 1) - origin_y);
    let prepacked = u.cfg.w != 0u;
    let in_x = out_x < u.dst.z;
    let hx = u32(max(0, gx - u.extra_i.x));

    for (var pass_i = 0; pass_i < 2; pass_i++) {
        let s = tid + pass_i * 64;
        if s < n_tile {
            let gy = origin_y + s;
            if in_x && s >= valid_lo && s <= valid_hi {
                var v: vec4<f32>;
                if prepacked {
                    let lc = clamp(vec2<i32>(gx, gy) - u.src.xy, vec2<i32>(0), u.src.zw - vec2<i32>(1));
                    v = textureLoad(tex_work, vec2<u32>(lc), 0);
                } else {
                    v = load_work_packed(vec2<i32>(gx, gy));
                }
                sm_a[base + s] = pack4(v);
            } else {
                sm_a[base + s] = vec2<u32>(0u);
            }
        }
    }
    workgroupBarrier();
    compute_lane_steps(base, tid, n_tile, valid_lo, valid_hi);
    workgroupBarrier();

    let in_out = tid < DT_TILE && in_x && out_y < u.dst.w;
    let out_slot = halo + tid;

    // Scale A: tex_b0 -> sm_a -> sm_b -> out_h0
    {
        for (var pass_i = 0; pass_i < 2; pass_i++) {
            let s = tid + pass_i * 64;
            if s < n_tile {
                let gy = origin_y + s;
                if in_x && s >= valid_lo && s <= valid_hi {
                    sm_a[base + s] = pack4(textureLoad(tex_b0, vec2<u32>(hx, u32(gy - need_y0)), 0));
                } else {
                    sm_a[base + s] = vec2<u32>(0u);
                }
            }
        }
        workgroupBarrier();
        let r0 = 6.0 * u.ratios.x * INV_SQRT_15;
        let r1 = 3.0 * u.ratios.x * INV_SQRT_15;
        let c1 = i32(ceil(r1));
        let s0 = (halo - c1) + tid;
        if s0 >= valid_lo && s0 <= min(valid_hi, halo + DT_TILE - 1 + c1) {
            sm_b[base + s0] = pack4(dt_eval_a(base, s0, valid_lo, valid_hi, u.ratios.y, r0));
        }
        workgroupBarrier();
        if in_out {
            let v = dt_eval_b(base, out_slot, valid_lo, valid_hi, u.ratios.y, r1);
            textureStore(out_h0, vec2<u32>(u32(out_x), u32(out_y)), v);
        }
        workgroupBarrier();
    }

    // Scale B: tex_b1 -> sm_a -> sm_b -> out_h1
    {
        for (var pass_i = 0; pass_i < 2; pass_i++) {
            let s = tid + pass_i * 64;
            if s < n_tile {
                let gy = origin_y + s;
                if in_x && s >= valid_lo && s <= valid_hi {
                    sm_a[base + s] = pack4(textureLoad(tex_b1, vec2<u32>(hx, u32(gy - need_y0)), 0));
                } else {
                    sm_a[base + s] = vec2<u32>(0u);
                }
            }
        }
        workgroupBarrier();
        let r0 = 6.0 * u.ratios.z * INV_SQRT_15;
        let r1 = 3.0 * u.ratios.z * INV_SQRT_15;
        let c1 = i32(ceil(r1));
        let s0 = (halo - c1) + tid;
        if s0 >= valid_lo && s0 <= min(valid_hi, halo + DT_TILE - 1 + c1) {
            sm_b[base + s0] = pack4(dt_eval_a(base, s0, valid_lo, valid_hi, u.ratios.w, r0));
        }
        workgroupBarrier();
        if in_out {
            let v = dt_eval_b(base, out_slot, valid_lo, valid_hi, u.ratios.w, r1);
            textureStore(out_h1, vec2<u32>(u32(out_x), u32(out_y)), v);
        }
    }
}

// ============================================================================
// Entry 5: Coalesced full-res vertical B_1 + B_2 + fused combine (direct or
// 4-tap rational JBU upsample of half-res B_3 + B_4) -> out_0.
// ============================================================================
@compute @workgroup_size(4, 64, 1)
fn dt_v_2_combine(
    @builtin(local_invocation_id) lid: vec3<u32>,
    @builtin(workgroup_id) wgid: vec3<u32>,
) {
    let tid = i32(lid.y);
    let lane = i32(lid.x);
    let base = lane * DT_STRIDE;
    let out_x = i32(wgid.x) * 4 + lane;
    let gx = u.dst.x + out_x;
    let halo = i32(u.cfg.z);
    let n_tile = DT_TILE + 2 * halo;
    let out_y = i32(wgid.y) * DT_TILE + tid;
    let tile_y0 = u.dst.y + i32(wgid.y) * DT_TILE;
    let origin_y = tile_y0 - halo;
    let need_y0 = u.extra_i.y;
    let need_y1 = u.extra_i.y + u.extra_i.w;
    let valid_lo = max(0, need_y0 - origin_y);
    let valid_hi = min(n_tile - 1, (need_y1 - 1) - origin_y);
    let use_jbu = u.cfg.w != 0u;
    let in_x = out_x < u.dst.z;
    let hx = u32(max(0, gx - u.extra_i.x));

    for (var pass_i = 0; pass_i < 2; pass_i++) {
        let s = tid + pass_i * 64;
        if s < n_tile {
            let gy = origin_y + s;
            if in_x && s >= valid_lo && s <= valid_hi {
                sm_a[base + s] = pack4(load_work_packed(vec2<i32>(gx, gy)));
            } else {
                sm_a[base + s] = vec2<u32>(0u);
            }
        }
    }
    workgroupBarrier();

    let in_out = tid < DT_TILE && in_x && out_y < u.dst.w;
    let out_slot = halo + tid;
    var b0 = vec4<f32>(0.0);
    if in_out {
        b0 = unpack4(sm_a[base + out_slot]);
    }
    compute_lane_steps(base, tid, n_tile, valid_lo, valid_hi);
    workgroupBarrier();

    // Scale 0 (Tiny): tex_b0 -> b1
    var b1 = vec4<f32>(0.0);
    {
        for (var pass_i = 0; pass_i < 2; pass_i++) {
            let s = tid + pass_i * 64;
            if s < n_tile {
                let gy = origin_y + s;
                if in_x && s >= valid_lo && s <= valid_hi {
                    sm_a[base + s] = pack4(textureLoad(tex_b0, vec2<u32>(hx, u32(gy - need_y0)), 0));
                } else {
                    sm_a[base + s] = vec2<u32>(0u);
                }
            }
        }
        workgroupBarrier();
        let r0 = 6.0 * u.ratios.x * INV_SQRT_15;
        let r1 = 3.0 * u.ratios.x * INV_SQRT_15;
        let c1 = i32(ceil(r1));
        let s0 = (halo - c1) + tid;
        if s0 >= valid_lo && s0 <= min(valid_hi, halo + DT_TILE - 1 + c1) {
            sm_b[base + s0] = pack4(dt_eval_a(base, s0, valid_lo, valid_hi, u.ratios.y, r0));
        }
        workgroupBarrier();
        if in_out {
            b1 = dt_eval_b(base, out_slot, valid_lo, valid_hi, u.ratios.y, r1);
        }
        workgroupBarrier();
    }

    // Scale 1 (Small): tex_b1 -> b2
    var b2 = vec4<f32>(0.0);
    {
        for (var pass_i = 0; pass_i < 2; pass_i++) {
            let s = tid + pass_i * 64;
            if s < n_tile {
                let gy = origin_y + s;
                if in_x && s >= valid_lo && s <= valid_hi {
                    sm_a[base + s] = pack4(textureLoad(tex_b1, vec2<u32>(hx, u32(gy - need_y0)), 0));
                } else {
                    sm_a[base + s] = vec2<u32>(0u);
                }
            }
        }
        workgroupBarrier();
        let r0 = 6.0 * u.ratios.z * INV_SQRT_15;
        let r1 = 3.0 * u.ratios.z * INV_SQRT_15;
        let c1 = i32(ceil(r1));
        let s0 = (halo - c1) + tid;
        if s0 >= valid_lo && s0 <= min(valid_hi, halo + DT_TILE - 1 + c1) {
            sm_b[base + s0] = pack4(dt_eval_a(base, s0, valid_lo, valid_hi, u.ratios.w, r0));
        }
        workgroupBarrier();
        if in_out {
            b2 = dt_eval_b(base, out_slot, valid_lo, valid_hi, u.ratios.w, r1);
        }
    }

    if !in_out {
        return;
    }

    let gy = u.dst.y + out_y;
    var orig_alpha = b0.a;
    if SPLIT_YC {
        let orig_c = load_in_premul(vec2<i32>(gx, gy));
        orig_alpha = orig_c.a;
        let w_rgb = premul_to_work_rgb(orig_c);
        let y0 = dot(w_rgb, LUMA_W);
        b0 = vec4<f32>(w_rgb - vec3<f32>(y0), y0);
    } else if u.origin.w == 1u {
        let orig_c = load_in_premul(vec2<i32>(gx, gy));
        orig_alpha = orig_c.a;
        b0 = vec4<f32>(premul_to_work_rgb(orig_c), orig_alpha);
    }

    var b3: vec4<f32>;
    var b4: vec4<f32>;
    if !use_jbu {
        let c2 = vec2<u32>(u32(out_x), u32(out_y));
        b3 = textureLoad(tex_b2, c2, 0);
        b4 = textureLoad(tex_b3, c2, 0);
    } else {
        let fx_full = f32(gx - u.jbu_i.x);
        let fy_full = f32(gy - u.jbu_i.y);
        let cx = (fx_full + 0.5) * 0.5 - 0.5;
        let cy = (fy_full + 0.5) * 0.5 - 0.5;
        let x0 = i32(floor(cx));
        let y0 = i32(floor(cy));
        let fx = clamp(cx - f32(x0), 0.0, 1.0);
        let fy = clamp(cy - f32(y0), 0.0, 1.0);

        let b_lo = u.aux_rect.xy;
        let b_hi = u.aux_rect.xy + u.aux_rect.zw - vec2<i32>(1);
        let inv_et_sq = 9.0 / max(u.params_a.x * u.params_a.x, 1e-8);

        var acc3_rgb = vec3<f32>(0.0);
        var acc4_rgb = vec3<f32>(0.0);
        var wsum_c = 0.0;
        var acc3_y = 0.0;
        var acc4_y = 0.0;
        var wsum_y = 0.0;

        for (var dy_i = 0; dy_i <= 1; dy_i++) {
            let wy = select(1.0 - fy, fy, dy_i == 1);
            let qy = clamp(y0 + dy_i, b_lo.y, b_hi.y);
            for (var dx_i = 0; dx_i <= 1; dx_i++) {
                let ws = select(1.0 - fx, fx, dx_i == 1) * wy;
                let qx = clamp(x0 + dx_i, b_lo.x, b_hi.x);
                let bc = vec2<u32>(vec2<i32>(qx, qy) - u.aux_rect.xy);
                let wc = vec2<u32>(vec2<i32>(qx, qy) - u.jbu_i.zw);
                let cg = textureLoad(tex_work, wc, 0);
                let v3 = textureLoad(tex_b2, bc, 0);
                let v4 = textureLoad(tex_b3, bc, 0);

                let dr = abs(b0.rgb - cg.rgb);
                let dc = (dr.r + dr.g + dr.b) * (1.0 / 3.0);
                let xc = dc * dc * inv_et_sq;
                let w_c = ws / (1.0 + xc + 0.5 * xc * xc) + 1e-7 * ws;
                acc3_rgb += w_c * v3.rgb;
                acc4_rgb += w_c * v4.rgb;
                wsum_c += w_c;

                if SPLIT_YC {
                    let dy = abs(b0.a - cg.a);
                    let xy = dy * dy * inv_et_sq;
                    let w_y = ws / (1.0 + xy + 0.5 * xy * xy) + 1e-7 * ws;
                    acc3_y += w_y * v3.a;
                    acc4_y += w_y * v4.a;
                    wsum_y += w_y;
                }
            }
        }
        b3 = vec4<f32>(acc3_rgb / wsum_c, select(0.0, acc3_y / wsum_y, SPLIT_YC));
        b4 = vec4<f32>(acc4_rgb / wsum_c, select(0.0, acc4_y / wsum_y, SPLIT_YC));
    }

    textureStore(out_0, vec2<u32>(u32(out_x), u32(out_y)), reconstruct_best(b0, b1, b2, b3, b4, orig_alpha));
}

// ============================================================================
// Entries 6-8: Arbitrary-radius exact N=3 Best-mode passes.
// ============================================================================
@compute @workgroup_size(8, 8, 1)
fn prep_work(@builtin(global_invocation_id) gid: vec3<u32>) {
    if i32(gid.x) >= u.dst.z || i32(gid.y) >= u.dst.w {
        return;
    }
    let px = u.dst.xy + vec2<i32>(gid.xy);
    textureStore(out_0, vec2<u32>(gid.xy), load_work_packed(px));
}

@compute @workgroup_size(8, 8, 1)
fn dt_1d_general(@builtin(global_invocation_id) gid: vec3<u32>) {
    if i32(gid.x) >= u.dst.z || i32(gid.y) >= u.dst.w {
        return;
    }
    let px = u.dst.xy + vec2<i32>(gid.xy);
    let guide_orig = u.src.xy;
    let cur_orig = u.extra_i.xy;
    let dir = select(vec2<i32>(0, 1), vec2<i32>(1, 0), u.cfg.w == 0u);
    let ratio = u.ratios.x;
    let r = u.ratios.y;
    let split_yc = u.cfg.y != 0u;

    let center = textureLoad(tex_b1, vec2<u32>(px - cur_orig), 0);
    if r <= 0.0 {
        textureStore(out_0, vec2<u32>(gid.xy), center);
        return;
    }
    let g_center = textureLoad(tex_b0, vec2<u32>(px - guide_orig), 0);
    let r0 = floor(r);
    let r1 = r0 + 1.0;
    let fr = r - r0;
    let ir1 = i32(r1);

    let coord = select(px.y, px.x, u.cfg.w == 0u);
    let dom_lo = select(u.bounds.y, u.bounds.x, u.cfg.w == 0u);
    let dom_hi = select(u.bounds.w, u.bounds.z, u.cfg.w == 0u) - 1;
    let max_left = min(ir1, coord - dom_lo);
    let max_right = min(ir1, dom_hi - coord);

    var sum0 = center.rgb;
    var cnt0 = 1.0;
    var sum1 = vec3<f32>(0.0);
    var cnt1 = 0.0;
    var sy0 = center.a;
    var cy0 = 1.0;
    var sy1 = 0.0;
    var cy1 = 0.0;

    var prev_g = g_center;
    var dist_c = 0.0;
    var dist_y = 0.0;
    for (var step = 1; step <= max_left; step++) {
        let q = px - dir * step;
        let g = textureLoad(tex_b0, vec2<u32>(q - guide_orig), 0);
        let drgb = abs(g.rgb - prev_g.rgb);
        dist_c += 1.0 + ratio * (drgb.r + drgb.g + drgb.b) * (1.0 / 3.0);
        dist_y += 1.0 + ratio * abs(g.a - prev_g.a);
        prev_g = g;
        if dist_c > r1 && (!split_yc || dist_y > r1) {
            break;
        }
        let v = textureLoad(tex_b1, vec2<u32>(q - cur_orig), 0);
        if dist_c <= r0 {
            sum0 += v.rgb;
            cnt0 += 1.0;
        } else if dist_c <= r1 {
            sum1 += v.rgb;
            cnt1 += 1.0;
        }
        if split_yc {
            if dist_y <= r0 {
                sy0 += v.a;
                cy0 += 1.0;
            } else if dist_y <= r1 {
                sy1 += v.a;
                cy1 += 1.0;
            }
        }
    }

    prev_g = g_center;
    dist_c = 0.0;
    dist_y = 0.0;
    for (var step = 1; step <= max_right; step++) {
        let q = px + dir * step;
        let g = textureLoad(tex_b0, vec2<u32>(q - guide_orig), 0);
        let drgb = abs(g.rgb - prev_g.rgb);
        dist_c += 1.0 + ratio * (drgb.r + drgb.g + drgb.b) * (1.0 / 3.0);
        dist_y += 1.0 + ratio * abs(g.a - prev_g.a);
        prev_g = g;
        if dist_c > r1 && (!split_yc || dist_y > r1) {
            break;
        }
        let v = textureLoad(tex_b1, vec2<u32>(q - cur_orig), 0);
        if dist_c <= r0 {
            sum0 += v.rgb;
            cnt0 += 1.0;
        } else if dist_c <= r1 {
            sum1 += v.rgb;
            cnt1 += 1.0;
        }
        if split_yc {
            if dist_y <= r0 {
                sy0 += v.a;
                cy0 += 1.0;
            } else if dist_y <= r1 {
                sy1 += v.a;
                cy1 += 1.0;
            }
        }
    }

    let out_rgb = mix(sum0 / cnt0, (sum0 + sum1) / (cnt0 + cnt1), fr);
    let out_a = select(center.a, mix(sy0 / cy0, (sy0 + sy1) / (cy0 + cy1), fr), split_yc);
    textureStore(out_0, vec2<u32>(gid.xy), vec4<f32>(out_rgb, out_a));
}

@compute @workgroup_size(8, 8, 1)
fn dt_combine_general(@builtin(global_invocation_id) gid: vec3<u32>) {
    if i32(gid.x) >= u.dst.z || i32(gid.y) >= u.dst.w {
        return;
    }
    let px = u.dst.xy + vec2<i32>(gid.xy);
    let alpha = load_in_premul(px).a;
    let b0 = textureLoad(tex_work, vec2<u32>(px - u.extra_i.xy), 0);
    let coord = vec2<u32>(gid.xy);
    let b1 = textureLoad(tex_b0, coord, 0);
    let b2 = textureLoad(tex_b1, coord, 0);
    let b3 = textureLoad(tex_b2, coord, 0);
    let b4 = textureLoad(tex_b3, coord, 0);
    textureStore(out_0, coord, reconstruct_best(b0, b1, b2, b3, b4, alpha));
}

// ============================================================================
// Entries 9-10: O(1) sliding-window tiled 3-pass box blur (R <= 66, 256 px/wg).
// ============================================================================
fn seg_bounds_32(tid: i32, lo: i32, hi: i32) -> vec2<i32> {
    let count = hi - lo + 1;
    let per_t = (count + 31) / 32;
    let s0 = lo + tid * per_t;
    let s1 = min(hi, s0 + per_t - 1);
    return vec2<i32>(s0, s1);
}

fn box_sweep_a_to_b(seg_lo: i32, seg_hi: i32, r: i32) {
    if seg_lo > seg_hi {
        return;
    }
    let inv = 1.0 / f32(2 * r + 1);
    var acc = vec3<f32>(0.0);
    for (var k = -r; k <= r; k++) {
        acc += unpack4(sm_fa[seg_lo + k]).rgb;
    }
    sm_fb[seg_lo] = pack4(vec4<f32>(acc * inv, 0.0));
    for (var s = seg_lo + 1; s <= seg_hi; s++) {
        acc += unpack4(sm_fa[s + r]).rgb - unpack4(sm_fa[s - r - 1]).rgb;
        sm_fb[s] = pack4(vec4<f32>(acc * inv, 0.0));
    }
}

fn box_sweep_b_to_a(seg_lo: i32, seg_hi: i32, r: i32) {
    if seg_lo > seg_hi {
        return;
    }
    let inv = 1.0 / f32(2 * r + 1);
    var acc = vec3<f32>(0.0);
    for (var k = -r; k <= r; k++) {
        acc += unpack4(sm_fb[seg_lo + k]).rgb;
    }
    sm_fa[seg_lo] = pack4(vec4<f32>(acc * inv, 0.0));
    for (var s = seg_lo + 1; s <= seg_hi; s++) {
        acc += unpack4(sm_fb[s + r]).rgb - unpack4(sm_fb[s - r - 1]).rgb;
        sm_fa[s] = pack4(vec4<f32>(acc * inv, 0.0));
    }
}

@compute @workgroup_size(32, 1, 1)
fn fast_h_tiled(
    @builtin(local_invocation_id) lid: vec3<u32>,
    @builtin(workgroup_id) wgid: vec3<u32>,
) {
    let tid = lid.x;
    let tid_i = i32(tid);
    let gy = u.dst.y + i32(wgid.y);
    let r0 = u.extra_i.x;
    let r1 = u.extra_i.y;
    let r2 = u.extra_i.z;
    let halo = u.extra_i.w;
    let n_tile = u32(FAST_TILE + 2 * halo);
    let tile_x0 = u.dst.x + i32(wgid.x) * FAST_TILE;
    let origin_x = tile_x0 - halo;
    let in_y = i32(wgid.y) < u.dst.w;

    for (var pass_i = 0u; pass_i < 13u; pass_i++) {
        let s = tid + pass_i * 32u;
        if s < n_tile {
            let gx = reflect_index(origin_x + i32(s), u.bounds.x, u.bounds.z);
            if in_y {
                let c = load_in_premul(vec2<i32>(gx, gy));
                sm_fa[s] = pack4(vec4<f32>(premul_to_work_rgb(c), 0.0));
            } else {
                sm_fa[s] = vec2<u32>(0u);
            }
        }
    }
    workgroupBarrier();

    let b0 = seg_bounds_32(tid_i, halo - r1 - r2, halo + FAST_TILE - 1 + r1 + r2);
    box_sweep_a_to_b(b0.x, b0.y, r0);
    workgroupBarrier();

    let b1 = seg_bounds_32(tid_i, halo - r2, halo + FAST_TILE - 1 + r2);
    box_sweep_b_to_a(b1.x, b1.y, r1);
    workgroupBarrier();

    let b2 = seg_bounds_32(tid_i, halo, halo + FAST_TILE - 1);
    box_sweep_a_to_b(b2.x, b2.y, r2);
    workgroupBarrier();

    let out_base_x = i32(wgid.x) * FAST_TILE;
    if in_y {
        for (var m = 0; m < 8; m++) {
            let ox = out_base_x + m * 32 + tid_i;
            if ox < u.dst.z {
                let v = unpack4(sm_fb[halo + m * 32 + tid_i]).rgb;
                textureStore(out_0, vec2<u32>(u32(ox), wgid.y), vec4<f32>(v, 1.0));
            }
        }
    }
}

@compute @workgroup_size(1, 32, 1)
fn fast_v_combine_tiled(
    @builtin(local_invocation_id) lid: vec3<u32>,
    @builtin(workgroup_id) wgid: vec3<u32>,
) {
    let tid = lid.y;
    let tid_i = i32(tid);
    let gx = u.dst.x + i32(wgid.x);
    let r0 = i32(u.ratios.x);
    let r1 = i32(u.ratios.y);
    let r2 = i32(u.ratios.z);
    let halo = r0 + r1 + r2;
    let n_tile = u32(FAST_TILE + 2 * halo);
    let tile_y0 = u.dst.y + i32(wgid.y) * FAST_TILE;
    let origin_y = tile_y0 - halo;
    let in_x = i32(wgid.x) < u.dst.z;
    let hx = u32(max(0, gx - u.extra_i.x));
    let need_y0 = u.extra_i.y;

    for (var pass_i = 0u; pass_i < 13u; pass_i++) {
        let s = tid + pass_i * 32u;
        if s < n_tile {
            let gy = reflect_index(origin_y + i32(s), u.bounds.y, u.bounds.w);
            if in_x {
                let hy = u32(clamp(gy - need_y0, 0, u.extra_i.w - 1));
                sm_fa[s] = pack4(textureLoad(tex_b0, vec2<u32>(hx, hy), 0));
            } else {
                sm_fa[s] = vec2<u32>(0u);
            }
        }
    }
    workgroupBarrier();

    let b0 = seg_bounds_32(tid_i, halo - r1 - r2, halo + FAST_TILE - 1 + r1 + r2);
    box_sweep_a_to_b(b0.x, b0.y, r0);
    workgroupBarrier();

    let b1 = seg_bounds_32(tid_i, halo - r2, halo + FAST_TILE - 1 + r2);
    box_sweep_b_to_a(b1.x, b1.y, r1);
    workgroupBarrier();

    let b2 = seg_bounds_32(tid_i, halo, halo + FAST_TILE - 1);
    box_sweep_a_to_b(b2.x, b2.y, r2);
    workgroupBarrier();

    let out_base_y = i32(wgid.y) * FAST_TILE;
    if in_x {
        for (var m = 0; m < 8; m++) {
            let oy = out_base_y + m * 32 + tid_i;
            if oy < u.dst.w {
                let blur_rgb = unpack4(sm_fb[halo + m * 32 + tid_i]).rgb;
                let c = load_in_premul(vec2<i32>(gx, u.dst.y + oy));
                let orig_rgb = premul_to_work_rgb(c);
                textureStore(out_0, vec2<u32>(wgid.x, u32(oy)), finalize_fast(orig_rgb, blur_rgb, c.a));
            }
        }
    }
}

// ============================================================================
// Entries 11-13: Arbitrary-radius / small-layer Fast-mode passes.
// ============================================================================
@compute @workgroup_size(8, 8, 1)
fn prep_fast_rgb(@builtin(global_invocation_id) gid: vec3<u32>) {
    if i32(gid.x) >= u.dst.z || i32(gid.y) >= u.dst.w {
        return;
    }
    let px = u.dst.xy + vec2<i32>(gid.xy);
    let c = load_in_premul(px);
    textureStore(out_0, vec2<u32>(gid.xy), vec4<f32>(premul_to_work_rgb(c), 1.0));
}

@compute @workgroup_size(8, 8, 1)
fn fast_box_1d(@builtin(global_invocation_id) gid: vec3<u32>) {
    if i32(gid.x) >= u.dst.z || i32(gid.y) >= u.dst.w {
        return;
    }
    let px = u.dst.xy + vec2<i32>(gid.xy);
    let r = i32(u.cfg.z);
    let horiz = u.cfg.w == 0u;
    let cur_orig = u.extra_i.xy;
    let cur_max = u.extra_i.zw - vec2<i32>(1);
    var acc = vec3<f32>(0.0);
    for (var k = -r; k <= r; k++) {
        var q = px;
        if horiz {
            q.x = reflect_index(px.x + k, u.bounds.x, u.bounds.z);
        } else {
            q.y = reflect_index(px.y + k, u.bounds.y, u.bounds.w);
        }
        let lc = clamp(q - cur_orig, vec2<i32>(0), cur_max);
        acc += textureLoad(tex_b0, vec2<u32>(lc), 0).rgb;
    }
    textureStore(out_0, vec2<u32>(gid.xy), vec4<f32>(acc / f32(2 * r + 1), 1.0));
}

@compute @workgroup_size(8, 8, 1)
fn fast_box_v_combine(@builtin(global_invocation_id) gid: vec3<u32>) {
    if i32(gid.x) >= u.dst.z || i32(gid.y) >= u.dst.w {
        return;
    }
    let px = u.dst.xy + vec2<i32>(gid.xy);
    let r = i32(u.cfg.z);
    let cur_orig = u.extra_i.xy;
    let cur_max = u.extra_i.zw - vec2<i32>(1);
    var acc = vec3<f32>(0.0);
    for (var k = -r; k <= r; k++) {
        let qy = reflect_index(px.y + k, u.bounds.y, u.bounds.w);
        let lc = clamp(vec2<i32>(px.x, qy) - cur_orig, vec2<i32>(0), cur_max);
        acc += textureLoad(tex_b0, vec2<u32>(lc), 0).rgb;
    }
    let blur_rgb = acc / f32(2 * r + 1);
    let c = load_in_premul(px);
    let orig_rgb = premul_to_work_rgb(c);
    textureStore(out_0, vec2<u32>(gid.xy), finalize_fast(orig_rgb, blur_rgb, c.a));
}
