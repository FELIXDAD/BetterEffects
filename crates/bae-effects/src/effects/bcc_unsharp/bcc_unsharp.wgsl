// Clean-room GPU compute kernels for BorisFX BCC Unsharp Mask (`BCC3Unsharp Mask`).
//
// Pass layout:
//   1. `box_h_tiled` (r <= 64) or `box_h_sliding` (r > 64):
//      Horizontal inside-edge box average of premultiplied RGBA (`Edge::Inside`: averages
//      only samples inside `src_rect`). In 8-bit mode (`is_eight_bit`), operates on exact
//      integer 0..255 premultiplied channels with integer floor division.
//   2. `box_v_unsharp` (all r >= 1):
//      Coalesced O(1) vertical sliding-window inside-edge box average fused with
//      alpha-weighted straight unsharp mask, channel selection, soft threshold, and
//      Mix with Original.
//   3. `reduce_flicker` (only when Reduce Flicker != Off):
//      3-tap vertical weighted filter with clamped top/bottom borders:
//      1-2-1 = (16, 32, 16)/64, 2-3-2 = (18, 28, 18)/64, 1-1-1 = (21, 22, 21)/64.
//
// Prepended with `crate::common::STORED` (`fx_stored`) at pipeline compilation time.

struct Params {
    // [x0, y0, width, height] of the current pass's output image.
    dst_rect: vec4<i32>,
    // [x0, y0, x1, y1] of the blur/flicker source image.
    src_rect: vec4<i32>,
    // [x0, y0, x1, y1] of the original unblurred input image (used in V-unsharp).
    orig_rect: vec4<i32>,
    // [src_origin.x, src_origin.y, orig_origin.x, orig_origin.y] in texel coords.
    origins: vec4<u32>,
    // [r_box, seg, flags, channel_mask]
    //   flags:
    //     bit 0: is_eight_bit
    //     bit 1: is_float (Store::All)
    //     bits 2..3: src_alpha (0=Premultiplied, 1=Straight, 2=Opaque)
    //     bits 4..5: store (Store as u32)
    //     bit 6: emit_raw (1 when reduce_flicker follows this pass)
    ctrl: vec4<i32>,
    // Float parameters (32f / 16f path): [gain, thresh_val, mix_f, 0.0]
    fparams: vec4<f32>,
    // Integer parameters (8u path + flicker mode): [amt_q, ti, mix_q, flicker_mode]
    iparams: vec4<i32>,
}

@group(0) @binding(0) var<uniform> u: Params;
@group(0) @binding(1) var src_tex: texture_2d<f32>;
@group(0) @binding(2) var orig_tex: texture_2d<f32>;
@group(0) @binding(3) var dst_tex: texture_storage_2d<WORKING_FORMAT, write>;

fn is_eight_bit() -> bool {
    return (u.ctrl.z & 1) != 0;
}

fn is_float_depth() -> bool {
    return (u.ctrl.z & 2) != 0;
}

fn src_alpha_mode() -> u32 {
    return u32((u.ctrl.z >> 2) & 3);
}

fn store_mode() -> u32 {
    return u32((u.ctrl.z >> 4) & 3);
}

fn emit_raw() -> bool {
    return (u.ctrl.z & 64) != 0;
}

fn to_premul(c: vec4<f32>, mode: u32) -> vec4<f32> {
    if (mode == 1u) {
        return vec4<f32>(c.rgb * c.a, c.a);
    }
    if (mode == 2u) {
        return vec4<f32>(c.rgb, 1.0);
    }
    return c;
}

fn to_straight(c: vec4<f32>, mode: u32) -> vec4<f32> {
    if (mode == 1u) {
        return c;
    }
    if (mode == 2u) {
        return vec4<f32>(c.rgb, 1.0);
    }
    if (c.a > 0.0) {
        return vec4<f32>(c.rgb / c.a, c.a);
    }
    return vec4<f32>(0.0);
}

fn quantize_u8_straight(c: vec4<f32>, mode: u32) -> vec4<i32> {
    let s = to_straight(c, mode);
    return vec4<i32>(floor(saturate(s) * 255.0 + vec4<f32>(0.5)));
}

// Loads original input at render coord (x, y) as premultiplied (f32) or integer
// 0..255 premultiplied (8u) for the horizontal box blur pass.
fn load_h_input(x: i32, y: i32) -> vec4<f32> {
    let tx = x - u.src_rect.x + i32(u.origins.x);
    let ty = y - u.src_rect.y + i32(u.origins.y);
    let raw = textureLoad(src_tex, vec2<i32>(tx, ty), 0);
    let mode = src_alpha_mode();
    if (is_eight_bit()) {
        let s = quantize_u8_straight(raw, mode);
        let a = s.a;
        let pm = (s.rgb * a) / vec3<i32>(255);
        return vec4<f32>(vec3<f32>(pm), f32(a));
    }
    return to_premul(raw, mode);
}

fn load_tmp_h(x: i32, y: i32) -> vec4<f32> {
    let tx = x - u.src_rect.x + i32(u.origins.x);
    let ty = y - u.src_rect.y + i32(u.origins.y);
    return textureLoad(src_tex, vec2<i32>(tx, ty), 0);
}

fn load_orig_raw(x: i32, y: i32) -> vec4<f32> {
    let tx = x - u.orig_rect.x + i32(u.origins.z);
    let ty = y - u.orig_rect.y + i32(u.origins.w);
    return textureLoad(orig_tex, vec2<i32>(tx, ty), 0);
}

fn finish_h_avg(sum: vec4<f32>, cnt: i32) -> vec4<f32> {
    if (is_eight_bit()) {
        let s_u = vec4<u32>(max(sum, vec4<f32>(0.0)) + vec4<f32>(0.5));
        return vec4<f32>(s_u / vec4<u32>(u32(cnt)));
    }
    return sum / f32(cnt);
}

// ---- Pass 1A: Horizontal coalesced tiled sliding-window box blur (r <= 64) ----

const MAX_TILED_R: i32 = 64;
const TILE_X_H: i32 = 512;
const SMEM_H_LEN: i32 = 640; // TILE_X_H + 2 * MAX_TILED_R (10 KiB)

var<workgroup> smem_h: array<vec4<f32>, SMEM_H_LEN>;

@compute @workgroup_size(128, 1, 1)
fn box_h_tiled(
    @builtin(workgroup_id) wg: vec3<u32>,
    @builtin(local_invocation_id) lid: vec3<u32>,
) {
    let y = u.dst_rect.y + i32(wg.y);
    if (y >= u.dst_rect.y + u.dst_rect.w) {
        return;
    }
    let r = u.ctrl.x;
    let x_base = u.dst_rect.x + i32(wg.x) * TILE_X_H;
    let dst_x1 = u.dst_rect.x + u.dst_rect.z;
    let load_len = TILE_X_H + 2 * r;
    let lx = i32(lid.x);

    let ty = y - u.src_rect.y + i32(u.origins.y);
    let eight = is_eight_bit();
    let mode = src_alpha_mode();
    for (var k = lx; k < load_len; k = k + 128) {
        let sx = x_base + k - r;
        if (sx >= u.src_rect.x && sx < u.src_rect.z) {
            let raw = textureLoad(src_tex, vec2<i32>(sx - u.src_rect.x + i32(u.origins.x), ty), 0);
            if (eight) {
                let s = quantize_u8_straight(raw, mode);
                smem_h[k] = vec4<f32>(vec3<f32>((s.rgb * s.a) / vec3<i32>(255)), f32(s.a));
            } else {
                smem_h[k] = to_premul(raw, mode);
            }
        } else {
            smem_h[k] = vec4<f32>(0.0);
        }
    }
    workgroupBarrier();

    let out0 = lx * 4;
    let x0 = x_base + out0;
    if (x0 >= dst_x1) {
        return;
    }
    let dy = y - u.dst_rect.y;
    let span = 2 * r + 1;
    var sum = vec4<f32>(0.0);
    for (var t = 0; t < span; t = t + 1) {
        sum = sum + smem_h[out0 + t];
    }

    let j_end = min(4, dst_x1 - x0);
    for (var j = 0; j < j_end; j = j + 1) {
        let x = x0 + j;
        let lo = max(u.src_rect.x, x - r);
        let hi = min(u.src_rect.z, x + r + 1);
        let cnt = max(hi - lo, 1);
        textureStore(dst_tex, vec2<i32>(x - u.dst_rect.x, dy), finish_h_avg(sum, cnt));
        if (j + 1 < j_end) {
            sum = sum + smem_h[out0 + j + span] - smem_h[out0 + j];
        }
    }
}

// ---- Pass 1B: Horizontal sliding-window inside-box blur (r > 64) ----

@compute @workgroup_size(64, 1, 1)
fn box_h_sliding(@builtin(global_invocation_id) id: vec3<u32>) {
    let y = u.dst_rect.y + i32(id.x);
    if (y >= u.dst_rect.y + u.dst_rect.w) {
        return;
    }
    let seg = u.ctrl.y;
    let dst_x1 = u.dst_rect.x + u.dst_rect.z;
    let x0 = u.dst_rect.x + i32(id.y) * seg;
    if (x0 >= dst_x1) {
        return;
    }
    let x_end = min(dst_x1, x0 + seg);
    let r = u.ctrl.x;
    let dy = y - u.dst_rect.y;

    var sum = vec4<f32>(0.0);
    for (var k = -r; k <= r; k = k + 1) {
        let sx = x0 + k;
        if (sx >= u.src_rect.x && sx < u.src_rect.z) {
            sum = sum + load_h_input(sx, y);
        }
    }

    for (var x = x0; x < x_end; x = x + 1) {
        let lo = max(u.src_rect.x, x - r);
        let hi = min(u.src_rect.z, x + r + 1);
        let cnt = max(hi - lo, 1);
        textureStore(dst_tex, vec2<i32>(x - u.dst_rect.x, dy), finish_h_avg(sum, cnt));
        if (x + 1 < x_end) {
            let old_x = x - r;
            if (old_x >= u.src_rect.x && old_x < u.src_rect.z) {
                sum = sum - load_h_input(old_x, y);
            }
            let new_x = x + r + 1;
            if (new_x >= u.src_rect.x && new_x < u.src_rect.z) {
                sum = sum + load_h_input(new_x, y);
            }
        }
    }
}

// ---- Pass 2: Coalesced O(1) vertical sliding-window box blur + unsharp mask ----

fn eval_unsharp(x: i32, y: i32, sum: vec4<f32>, cnt: i32) -> vec4<f32> {
    let orig_raw = load_orig_raw(x, y);
    let mode = src_alpha_mode();
    let cmask = u.ctrl.w;
    let mask_v = vec4<bool>(
        (cmask & 1) != 0,
        (cmask & 2) != 0,
        (cmask & 4) != 0,
        (cmask & 8) != 0,
    );

    if (is_eight_bit()) {
        let s = quantize_u8_straight(orig_raw, mode);
        let b_u = vec4<u32>(max(sum, vec4<f32>(0.0)) + vec4<f32>(0.5)) / vec4<u32>(u32(cnt));
        let ba = b_u.a;
        var bs = vec4<i32>(0, 0, 0, i32(ba));
        if (ba > 0u) {
            bs = vec4<i32>(
                i32((b_u.r * 255u) / ba),
                i32((b_u.g * 255u) / ba),
                i32((b_u.b * 255u) / ba),
                i32(ba),
            );
        }
        let amt_q3 = u.iparams.x * 3;
        let ti = vec4<i32>(u.iparams.y);
        let delta = ((s - bs) * amt_q3) >> vec4<u32>(8u);
        let raw = clamp(s + delta, vec4<i32>(0), vec4<i32>(255));
        let pos = raw - s;
        let neg = s - raw;
        let sharp_pos = select(s, raw - ti, pos > ti);
        let sharp_neg = select(s, raw + ti, neg > ti);
        let sharp = select(select(s, sharp_neg, raw < s), sharp_pos, raw > s);
        var out_i = select(s, sharp, mask_v);

        let mix_q = u.iparams.z;
        if (mix_q != 0) {
            out_i = clamp(out_i + (((s - out_i) * mix_q) >> vec4<u32>(8u)), vec4<i32>(0), vec4<i32>(255));
        }

        if (emit_raw()) {
            // Preserve exact straight 0..255 integers for the Reduce Flicker pass.
            return vec4<f32>(out_i);
        }
        let out_f = vec4<f32>(out_i) / 255.0;
        let pm = vec4<f32>(out_f.rgb * out_f.a, out_f.a);
        return fx_stored(pm, store_mode());
    }

    // 32-bit float or 16-bit integer continuous path.
    let s = to_straight(orig_raw, mode);
    let bp = sum / f32(cnt);
    var bs = vec4<f32>(0.0, 0.0, 0.0, bp.a);
    if (bp.a > 1e-12) {
        bs = vec4<f32>(bp.rgb / bp.a, bp.a);
    }

    let gain = u.fparams.x;
    let t_v = vec4<f32>(u.fparams.y);
    let is_f32 = is_float_depth();
    var raw = s + gain * (s - bs);
    if (is_f32) {
        raw.a = saturate(raw.a);
    } else {
        raw = saturate(raw);
    }
    let sharp_pos = select(s, raw - t_v, (raw - s) > t_v);
    let sharp_neg = select(s, raw + t_v, (s - raw) > t_v);
    let sharp = select(select(s, sharp_neg, raw < s), sharp_pos, raw > s);
    var out_s = select(s, sharp, mask_v);

    let mix_f = u.fparams.z;
    if (mix_f != 0.0) {
        if (is_f32) {
            out_s = vec4<f32>(out_s.rgb + mix_f * (s.rgb - out_s.rgb), out_s.a);
        } else {
            out_s = saturate(out_s + mix_f * (s - out_s));
        }
    }

    let pm = vec4<f32>(out_s.rgb * out_s.a, out_s.a);
    if (emit_raw()) {
        return pm;
    }
    return fx_stored(pm, store_mode());
}

// ---- Pass 2A: Ring-buffered vertical sliding-window box blur + unsharp (r <= 15) ----
// Each row of `tmp_h` is loaded from VRAM at most once; the trailing tap is read
// from workgroup memory with zero barriers (each lane owns its own column).

var<workgroup> smem_ring: array<vec4<f32>, 1024>; // 32 cols x 32 ring slots = 16 KiB

@compute @workgroup_size(32, 1, 1)
fn box_v_unsharp_ring(
    @builtin(global_invocation_id) id: vec3<u32>,
    @builtin(local_invocation_id) lid: vec3<u32>,
) {
    let x = u.dst_rect.x + i32(id.x);
    if (x >= u.dst_rect.x + u.dst_rect.z) {
        return;
    }
    let seg = u.ctrl.y;
    let dst_y1 = u.dst_rect.y + u.dst_rect.w;
    let y0 = u.dst_rect.y + i32(id.y) * seg;
    if (y0 >= dst_y1) {
        return;
    }
    let y_end = min(dst_y1, y0 + seg);
    let r = u.ctrl.x;
    let dx = x - u.dst_rect.x;
    let lx = lid.x;
    let tx_h = x - u.src_rect.x + i32(u.origins.x);
    let src_y0 = u.src_rect.y;
    let src_y1 = u.src_rect.w;
    let orig_y_off = i32(u.origins.y) - src_y0;

    var sum = vec4<f32>(0.0);
    if (y0 - r >= src_y0 && y_end + r <= src_y1) {
        for (var k = -r; k <= r; k = k + 1) {
            let sy = y0 + k;
            let v = textureLoad(src_tex, vec2<i32>(tx_h, sy + orig_y_off), 0);
            smem_ring[(bitcast<u32>(sy) & 31u) * 32u + lx] = v;
            sum = sum + v;
        }
        let cnt = 2 * r + 1;
        for (var y = y0; y < y_end; y = y + 1) {
            let out = eval_unsharp(x, y, sum, cnt);
            textureStore(dst_tex, vec2<i32>(dx, y - u.dst_rect.y), out);
            if (y + 1 < y_end) {
                let old_v = smem_ring[(bitcast<u32>(y - r) & 31u) * 32u + lx];
                let new_y = y + r + 1;
                let new_v = textureLoad(src_tex, vec2<i32>(tx_h, new_y + orig_y_off), 0);
                smem_ring[(bitcast<u32>(new_y) & 31u) * 32u + lx] = new_v;
                sum = sum + new_v - old_v;
            }
        }
        return;
    }

    for (var k = -r; k <= r; k = k + 1) {
        let sy = y0 + k;
        var v = vec4<f32>(0.0);
        if (sy >= src_y0 && sy < src_y1) {
            v = textureLoad(src_tex, vec2<i32>(tx_h, sy + orig_y_off), 0);
        }
        smem_ring[(bitcast<u32>(sy) & 31u) * 32u + lx] = v;
        sum = sum + v;
    }

    for (var y = y0; y < y_end; y = y + 1) {
        let lo = max(src_y0, y - r);
        let hi = min(src_y1, y + r + 1);
        let cnt = max(hi - lo, 1);
        let out = eval_unsharp(x, y, sum, cnt);
        textureStore(dst_tex, vec2<i32>(dx, y - u.dst_rect.y), out);
        if (y + 1 < y_end) {
            let old_v = smem_ring[(bitcast<u32>(y - r) & 31u) * 32u + lx];
            let new_y = y + r + 1;
            var new_v = vec4<f32>(0.0);
            if (new_y >= src_y0 && new_y < src_y1) {
                new_v = textureLoad(src_tex, vec2<i32>(tx_h, new_y + orig_y_off), 0);
            }
            smem_ring[(bitcast<u32>(new_y) & 31u) * 32u + lx] = new_v;
            sum = sum + new_v - old_v;
        }
    }
}

// ---- Pass 2B: Coalesced O(1) vertical sliding-window box blur + unsharp (r > 15) ----

@compute @workgroup_size(64, 1, 1)
fn box_v_unsharp(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = u.dst_rect.x + i32(id.x);
    if (x >= u.dst_rect.x + u.dst_rect.z) {
        return;
    }
    let seg = u.ctrl.y;
    let dst_y1 = u.dst_rect.y + u.dst_rect.w;
    let y0 = u.dst_rect.y + i32(id.y) * seg;
    if (y0 >= dst_y1) {
        return;
    }
    let y_end = min(dst_y1, y0 + seg);
    let r = u.ctrl.x;
    let dx = x - u.dst_rect.x;
    let tx_h = x - u.src_rect.x + i32(u.origins.x);
    let src_y0 = u.src_rect.y;
    let src_y1 = u.src_rect.w;
    let orig_y_off = i32(u.origins.y) - src_y0;

    // Fast branchless interior segment when the full vertical window stays inside src_rect.
    if (y0 - r >= src_y0 && y_end + r <= src_y1) {
        var sum = vec4<f32>(0.0);
        for (var k = -r; k <= r; k = k + 1) {
            sum = sum + textureLoad(src_tex, vec2<i32>(tx_h, y0 + k + orig_y_off), 0);
        }
        let cnt = 2 * r + 1;
        for (var y = y0; y < y_end; y = y + 1) {
            let out = eval_unsharp(x, y, sum, cnt);
            textureStore(dst_tex, vec2<i32>(dx, y - u.dst_rect.y), out);
            if (y + 1 < y_end) {
                sum = sum
                    + textureLoad(src_tex, vec2<i32>(tx_h, y + r + 1 + orig_y_off), 0)
                    - textureLoad(src_tex, vec2<i32>(tx_h, y - r + orig_y_off), 0);
            }
        }
        return;
    }

    var sum = vec4<f32>(0.0);
    for (var k = -r; k <= r; k = k + 1) {
        let sy = y0 + k;
        if (sy >= src_y0 && sy < src_y1) {
            sum = sum + textureLoad(src_tex, vec2<i32>(tx_h, sy + orig_y_off), 0);
        }
    }

    for (var y = y0; y < y_end; y = y + 1) {
        let lo = max(src_y0, y - r);
        let hi = min(src_y1, y + r + 1);
        let cnt = max(hi - lo, 1);
        let out = eval_unsharp(x, y, sum, cnt);
        textureStore(dst_tex, vec2<i32>(dx, y - u.dst_rect.y), out);
        if (y + 1 < y_end) {
            let old_y = y - r;
            if (old_y >= src_y0 && old_y < src_y1) {
                sum = sum - textureLoad(src_tex, vec2<i32>(tx_h, old_y + orig_y_off), 0);
            }
            let new_y = y + r + 1;
            if (new_y >= src_y0 && new_y < src_y1) {
                sum = sum + textureLoad(src_tex, vec2<i32>(tx_h, new_y + orig_y_off), 0);
            }
        }
    }
}

// ---- Pass 3: Optional vertical 3-tap Reduce Flicker filter ----

@compute @workgroup_size(16, 8, 1)
fn reduce_flicker(@builtin(global_invocation_id) id: vec3<u32>) {
    let lx = i32(id.x);
    let ly = i32(id.y);
    if (lx >= u.dst_rect.z || ly >= u.dst_rect.w) {
        return;
    }
    let x = u.dst_rect.x + lx;
    let y = u.dst_rect.y + ly;
    let ym = max(u.src_rect.y, y - 1);
    let yp = min(u.src_rect.w - 1, y + 1);

    let mode = u.iparams.w;
    var w_side = 16;
    var w_mid = 32;
    if (mode == 3) {
        w_side = 18;
        w_mid = 28;
    } else if (mode == 4) {
        w_side = 21;
        w_mid = 22;
    }

    // If `emit_raw` is set on the flicker pass itself, `src_tex` is the original input
    // (when unsharp was identity, e.g. Amount == 0 or Radius == 0).
    let from_orig = emit_raw();
    let alpha_m = src_alpha_mode();

    if (is_eight_bit()) {
        var p0: vec4<i32>;
        var p1: vec4<i32>;
        var p2: vec4<i32>;
        if (from_orig) {
            p0 = quantize_u8_straight(load_tmp_h(x, ym), alpha_m);
            p1 = quantize_u8_straight(load_tmp_h(x, y), alpha_m);
            p2 = quantize_u8_straight(load_tmp_h(x, yp), alpha_m);
        } else {
            p0 = vec4<i32>(load_tmp_h(x, ym) + vec4<f32>(0.5));
            p1 = vec4<i32>(load_tmp_h(x, y) + vec4<f32>(0.5));
            p2 = vec4<i32>(load_tmp_h(x, yp) + vec4<f32>(0.5));
        }
        let filt = (p0 * w_side + p1 * w_mid + p2 * w_side) >> vec4<u32>(6u);
        let f = vec4<f32>(clamp(filt, vec4<i32>(0), vec4<i32>(255))) / 255.0;
        let pm = vec4<f32>(f.rgb * f.a, f.a);
        textureStore(dst_tex, vec2<i32>(lx, ly), fx_stored(pm, store_mode()));
        return;
    }

    var c0 = load_tmp_h(x, ym);
    var c1 = load_tmp_h(x, y);
    var c2 = load_tmp_h(x, yp);
    if (from_orig) {
        c0 = to_premul(c0, alpha_m);
        c1 = to_premul(c1, alpha_m);
        c2 = to_premul(c2, alpha_m);
    }
    let inv64 = 1.0 / 64.0;
    let out = (c0 * f32(w_side) + c1 * f32(w_mid) + c2 * f32(w_side)) * inv64;
    textureStore(dst_tex, vec2<i32>(lx, ly), fx_stored(out, store_mode()));
}
