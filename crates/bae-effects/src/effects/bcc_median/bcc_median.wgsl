// Clean-room 2D percentile/median compute kernels for BorisFX BCC Median.
//
// All entry points preload the workgroup's tile plus kernel halo into shared memory
// (max tile 26x18 = 468 texels for workgroup 16x8 and kernel dimensions <= 11x11).
//
// - General kernels (`median_by_channel`, `median_argb_sep`) support every rectangular
//   footprint up to 11x11 and every `Median Level` in 0..=100 via a register-only two-pass
//   16-bin (4-bit nibble) radix scan — zero per-thread array spills to local memory.
// - Specialized fast kernels (`median_by_channel_5x5`, `median_by_channel_2x2`) accelerate
//   the standard 50%-level 5x5 and 2x2 footprints with exact register-only min/max
//   selection networks (`k_(11)` of 25 and `k_(1)` of 4), falling back to the exact clipped
//   radix scan on the 1..2 px border pixels so results remain bit-identical everywhere.

struct Params {
    dst_rect: vec4i,    // (x0, y0, width, height) of output ROI
    src_rect: vec4i,    // (x0, y0, x1, y1) of valid input image bounds
    src_origin: vec2u,  // texel origin of input image in its texture
    alpha_mode: u32,    // 0 = Premultiplied, 1 = Straight, 2 = Opaque
    store: u32,         // Store mode for fx_stored
    wid_x: i32,         // horizontal window size (1..=11)
    len_y: i32,         // vertical window size (1..=11)
    ox0: i32,           // -(wid_x / 2)
    oy0: i32,           // -(len_y / 2)
    channel: u32,       // 1=Luma, 2=Lightness, 7=Red, 8=Green, 9=Blue
    preserve_alpha: u32,// 0 or 1
    is_eight_bit: u32,  // 1 for 8-bit integer luma & bin quantization, 0 for float/16b
    _pad0: u32,
    level_frac: f32,    // median_level / 100.0
    mix_orig: f32,      // mix_with_original / 100.0
    _pad1: f32,
    _pad2: f32,
}

@group(0) @binding(0) var<uniform> u: Params;
@group(0) @binding(1) var src_tex: texture_2d<f32>;
@group(0) @binding(2) var dst_tex: texture_storage_2d<WORKING_FORMAT, write>;

// Workgroup 16x8 with max kernel 11x11 (max halo 10 on each axis): 26 * 18 = 468.
const TILE_CAP: u32 = 468u;
var<workgroup> tile_rgba: array<vec4f, TILE_CAP>;
var<workgroup> tile_key: array<u32, TILE_CAP>;

fn load_straight(sx: i32, sy: i32) -> vec4f {
    let raw = textureLoad(src_tex, vec2i(sx, sy), 0);
    if u.alpha_mode == 2u {
        return vec4f(raw.rgb, 1.0);
    }
    if u.alpha_mode == 1u {
        return raw;
    }
    let a = raw.a;
    if a > 1e-6 {
        return vec4f(raw.rgb / a, a);
    }
    return vec4f(0.0, 0.0, 0.0, 0.0);
}

fn quant8_round(v: f32) -> u32 {
    return u32(clamp(floor(v * 255.0 + 0.5), 0.0, 255.0));
}

fn quant8_floor(v: f32) -> u32 {
    return u32(clamp(floor(v * 255.0), 0.0, 255.0));
}

fn compute_channel_bin(c: vec4f) -> u32 {
    if u.is_eight_bit != 0u {
        let r8 = quant8_round(c.r);
        let g8 = quant8_round(c.g);
        let b8 = quant8_round(c.b);
        switch u.channel {
            case 1u: { return (77u * r8 + 150u * g8 + 29u * b8) >> 8u; }
            case 2u: { return (max(r8, max(g8, b8)) + min(r8, min(g8, b8))) >> 1u; }
            case 7u: { return r8; }
            case 8u: { return g8; }
            default: { return b8; }
        }
    }
    var k: f32;
    switch u.channel {
        case 1u: { k = (0.30 * c.r + 0.59 * c.g + 0.11 * c.b) * 255.0; }
        case 2u: { k = 0.5 * (max(c.r, max(c.g, c.b)) + min(c.r, min(c.g, c.b))) * 255.0; }
        case 7u: { k = c.r * 255.0; }
        case 8u: { k = c.g * 255.0; }
        default: { k = c.b * 255.0; }
    }
    return u32(clamp(floor(k), 0.0, 255.0));
}

fn pack_argb_bins(c: vec4f) -> u32 {
    if u.is_eight_bit != 0u {
        let r = quant8_round(c.r);
        let g = quant8_round(c.g);
        let b = quant8_round(c.b);
        let a = quant8_round(c.a);
        return r | (g << 8u) | (b << 16u) | (a << 24u);
    }
    let r = quant8_floor(c.r);
    let g = quant8_floor(c.g);
    let b = quant8_floor(c.b);
    let a = quant8_floor(c.a);
    return r | (g << 8u) | (b << 16u) | (a << 24u);
}

// Locates the first nibble in 0..=15 whose cumulative count reaches `rank_goal`.
// Each u32 holds four 8-bit counters (max count 121 <= 255).
// Returns vec2u(winning_nibble, cumulative_count_before_winner).
fn find_nibble(c0: u32, c1: u32, c2: u32, c3: u32, rank_goal: u32) -> vec2u {
    var cum = 0u;
    for (var i = 0u; i < 4u; i += 1u) {
        let cnt = (c0 >> (i * 8u)) & 0xFFu;
        if cnt > 0u && cum + cnt >= rank_goal {
            return vec2u(i, cum);
        }
        cum += cnt;
    }
    for (var i = 0u; i < 4u; i += 1u) {
        let cnt = (c1 >> (i * 8u)) & 0xFFu;
        if cnt > 0u && cum + cnt >= rank_goal {
            return vec2u(4u + i, cum);
        }
        cum += cnt;
    }
    for (var i = 0u; i < 4u; i += 1u) {
        let cnt = (c2 >> (i * 8u)) & 0xFFu;
        if cnt > 0u && cum + cnt >= rank_goal {
            return vec2u(8u + i, cum);
        }
        cum += cnt;
    }
    for (var i = 0u; i < 4u; i += 1u) {
        let cnt = (c3 >> (i * 8u)) & 0xFFu;
        if cnt > 0u && cum + cnt >= rank_goal {
            return vec2u(12u + i, cum);
        }
        cum += cnt;
    }
    return vec2u(15u, cum);
}

// Two-pass 16-bin radix scan directly over 0..=255 keys in `tile_key`.
fn find_bin_direct(
    lx: i32,
    ly: i32,
    dx_min: i32,
    dx_max: i32,
    dy_min: i32,
    dy_max: i32,
    tile_w: i32,
    rank_goal: u32,
) -> u32 {
    var h0 = 0u;
    var h1 = 0u;
    var h2 = 0u;
    var h3 = 0u;
    for (var dy = dy_min; dy < dy_max; dy += 1) {
        let row = (ly + dy) * tile_w + lx;
        for (var dx = dx_min; dx < dx_max; dx += 1) {
            let hi = tile_key[row + dx] >> 4u;
            let inc = 1u << ((hi & 3u) * 8u);
            let grp = hi >> 2u;
            h0 += select(0u, inc, grp == 0u);
            h1 += select(0u, inc, grp == 1u);
            h2 += select(0u, inc, grp == 2u);
            h3 += select(0u, inc, grp == 3u);
        }
    }
    let hi_res = find_nibble(h0, h1, h2, h3, rank_goal);
    let win_hi = hi_res.x;
    let rem = rank_goal - hi_res.y;

    var l0 = 0u;
    var l1 = 0u;
    var l2 = 0u;
    var l3 = 0u;
    for (var dy = dy_min; dy < dy_max; dy += 1) {
        let row = (ly + dy) * tile_w + lx;
        for (var dx = dx_min; dx < dx_max; dx += 1) {
            let key = tile_key[row + dx];
            let match_hi = (key >> 4u) == win_hi;
            let lo = key & 15u;
            let inc = 1u << ((lo & 3u) * 8u);
            let grp = lo >> 2u;
            l0 += select(0u, inc, match_hi && grp == 0u);
            l1 += select(0u, inc, match_hi && grp == 1u);
            l2 += select(0u, inc, match_hi && grp == 2u);
            l3 += select(0u, inc, match_hi && grp == 3u);
        }
    }
    let lo_res = find_nibble(l0, l1, l2, l3, rem);
    return (win_hi << 4u) | lo_res.x;
}

// Two-pass 16-bin radix scan over a packed byte channel inside `tile_key`.
fn find_bin_shifted(
    lx: i32,
    ly: i32,
    dx_min: i32,
    dx_max: i32,
    dy_min: i32,
    dy_max: i32,
    tile_w: i32,
    rank_goal: u32,
    shift: u32,
) -> u32 {
    var h0 = 0u;
    var h1 = 0u;
    var h2 = 0u;
    var h3 = 0u;
    for (var dy = dy_min; dy < dy_max; dy += 1) {
        let row = (ly + dy) * tile_w + lx;
        for (var dx = dx_min; dx < dx_max; dx += 1) {
            let key = (tile_key[row + dx] >> shift) & 0xFFu;
            let hi = key >> 4u;
            let inc = 1u << ((hi & 3u) * 8u);
            let grp = hi >> 2u;
            h0 += select(0u, inc, grp == 0u);
            h1 += select(0u, inc, grp == 1u);
            h2 += select(0u, inc, grp == 2u);
            h3 += select(0u, inc, grp == 3u);
        }
    }
    let hi_res = find_nibble(h0, h1, h2, h3, rank_goal);
    let win_hi = hi_res.x;
    let rem = rank_goal - hi_res.y;

    var l0 = 0u;
    var l1 = 0u;
    var l2 = 0u;
    var l3 = 0u;
    for (var dy = dy_min; dy < dy_max; dy += 1) {
        let row = (ly + dy) * tile_w + lx;
        for (var dx = dx_min; dx < dx_max; dx += 1) {
            let key = (tile_key[row + dx] >> shift) & 0xFFu;
            let match_hi = (key >> 4u) == win_hi;
            let lo = key & 15u;
            let inc = 1u << ((lo & 3u) * 8u);
            let grp = lo >> 2u;
            l0 += select(0u, inc, match_hi && grp == 0u);
            l1 += select(0u, inc, match_hi && grp == 1u);
            l2 += select(0u, inc, match_hi && grp == 2u);
            l3 += select(0u, inc, match_hi && grp == 3u);
        }
    }
    let lo_res = find_nibble(l0, l1, l2, l3, rem);
    return (win_hi << 4u) | lo_res.x;
}

// Optimal 3-comparator sorting network for 3 u32 values.
fn sort3(v: vec3u) -> vec3u {
    var a = min(v.x, v.y); var b = max(v.x, v.y);
    let b2 = min(b, v.z); let c = max(b, v.z); b = b2;
    let a2 = min(a, b); b = max(a, b); a = a2;
    return vec3u(a, b, c);
}

// Optimal 5-comparator sorting network for 4 u32 values.
fn sort4(v: vec4u) -> vec4u {
    var a = min(v.x, v.y); var b = max(v.x, v.y);
    var c = min(v.z, v.w); var d = max(v.z, v.w);
    let a2 = min(a, c); c = max(a, c); a = a2;
    let b2 = min(b, d); d = max(b, d); b = b2;
    let b3 = min(b, c); c = max(b, c); b = b3;
    return vec4u(a, b, c, d);
}

// Optimal 9-comparator sorting network for 5 u32 values; returns sorted (x0..x3) and x4 via struct.
struct S5 { a: u32, b: u32, c: u32, d: u32, e: u32 }

fn sort5(x0: u32, x1: u32, x2: u32, x3: u32, x4: u32) -> S5 {
    var a = min(x0, x1); var b = max(x0, x1);
    var d = min(x3, x4); var e = max(x3, x4);
    var c = min(x2, e);  e = max(x2, e);
    let c2 = min(c, d);  d = max(c, d); c = c2;
    let b2 = min(b, e);  e = max(b, e); b = b2;
    let a2 = min(a, d);  d = max(a, d); a = a2;
    let a3 = min(a, c);  c = max(a, c); a = a3;
    let b3 = min(b, d);  d = max(b, d); b = b3;
    let b4 = min(b, c);  c = max(b, c); b = b4;
    return S5(a, b, c, d, e);
}

// Exact k_(3) (0-indexed 3rd smallest, matching floor(9 * 0.5) = 4th 1-based rank)
// of a 3x3 neighborhood loaded from `tile_key` at `(lx, ly)` with stride `tile_w`.
fn select9_k3(lx: i32, ly: i32, tile_w: i32) -> u32 {
    let r0i = ly * tile_w + lx;
    let r1i = r0i + tile_w;
    let r2i = r1i + tile_w;
    let r0 = sort3(vec3u(tile_key[r0i], tile_key[r0i + 1], tile_key[r0i + 2]));
    let r1 = sort3(vec3u(tile_key[r1i], tile_key[r1i + 1], tile_key[r1i + 2]));
    let r2 = sort3(vec3u(tile_key[r2i], tile_key[r2i + 1], tile_key[r2i + 2]));
    let c0 = sort3(vec3u(r0.x, r1.x, r2.x));
    let c1 = sort3(vec3u(r0.y, r1.y, r2.y));
    let c2 = sort3(vec3u(r0.z, r1.z, r2.z));
    // c0.x is <= 8 others; c2.z, c2.y, c1.z are >= 5 others (> k_(3)).
    // k_(3) of the 9 elements equals k_(2) (median) of the remaining 5 elements.
    return sort5(c1.x, c2.x, c0.y, c1.y, c0.z).c;
}

// Exact k_(11) (0-indexed 11th smallest, matching floor(25 * 0.5) = 12th 1-based rank)
// of a 5x5 neighborhood loaded from `tile_key` at `(lx, ly)` with stride `tile_w`.
fn select25_k11_shifted(lx: i32, ly: i32, tile_w: i32, shift: u32) -> u32 {
    let r0i = ly * tile_w + lx;
    let r1i = r0i + tile_w;
    let r2i = r1i + tile_w;
    let r3i = r2i + tile_w;
    let r4i = r3i + tile_w;

    let r0 = sort5(
        (tile_key[r0i] >> shift) & 0xFFu,
        (tile_key[r0i + 1] >> shift) & 0xFFu,
        (tile_key[r0i + 2] >> shift) & 0xFFu,
        (tile_key[r0i + 3] >> shift) & 0xFFu,
        (tile_key[r0i + 4] >> shift) & 0xFFu,
    );
    let r1 = sort5(
        (tile_key[r1i] >> shift) & 0xFFu,
        (tile_key[r1i + 1] >> shift) & 0xFFu,
        (tile_key[r1i + 2] >> shift) & 0xFFu,
        (tile_key[r1i + 3] >> shift) & 0xFFu,
        (tile_key[r1i + 4] >> shift) & 0xFFu,
    );
    let r2 = sort5(
        (tile_key[r2i] >> shift) & 0xFFu,
        (tile_key[r2i + 1] >> shift) & 0xFFu,
        (tile_key[r2i + 2] >> shift) & 0xFFu,
        (tile_key[r2i + 3] >> shift) & 0xFFu,
        (tile_key[r2i + 4] >> shift) & 0xFFu,
    );
    let r3 = sort5(
        (tile_key[r3i] >> shift) & 0xFFu,
        (tile_key[r3i + 1] >> shift) & 0xFFu,
        (tile_key[r3i + 2] >> shift) & 0xFFu,
        (tile_key[r3i + 3] >> shift) & 0xFFu,
        (tile_key[r3i + 4] >> shift) & 0xFFu,
    );
    let r4 = sort5(
        (tile_key[r4i] >> shift) & 0xFFu,
        (tile_key[r4i + 1] >> shift) & 0xFFu,
        (tile_key[r4i + 2] >> shift) & 0xFFu,
        (tile_key[r4i + 3] >> shift) & 0xFFu,
        (tile_key[r4i + 4] >> shift) & 0xFFu,
    );

    let c0 = sort5(r0.a, r1.a, r2.a, r3.a, r4.a);
    let c1 = sort5(r0.b, r1.b, r2.b, r3.b, r4.b);
    let c2 = sort5(r0.c, r1.c, r2.c, r3.c, r4.c);
    let c3 = sort5(r0.d, r1.d, r2.d, r3.d, r4.d);
    let c4 = sort5(r0.e, r1.e, r2.e, r3.e, r4.e);

    let d3 = sort4(vec4u(c3.a, c2.b, c1.c, c0.d));
    let d5 = sort4(vec4u(c4.b, c3.c, c2.d, c1.e));
    let d4 = sort5(c4.a, c3.b, c2.c, c1.d, c0.e);

    var x0 = min(d3.x, d5.w); var x4 = max(d3.x, d5.w);
    var x1 = min(d3.y, d5.z); var x5 = max(d3.y, d5.z);
    var x2 = min(d3.z, d5.y); var x6 = max(d3.z, d5.y);
    var x3 = min(d3.w, d5.x); var x7 = max(d3.w, d5.x);

    let t0 = min(x0, x2); x2 = max(x0, x2); x0 = t0;
    let t1 = min(x1, x3); x3 = max(x1, x3); x1 = t1;
    let t4 = min(x4, x6); x6 = max(x4, x6); x4 = t4;
    let t5 = min(x5, x7); x7 = max(x5, x7); x5 = t5;

    let u0 = min(x0, x1); x1 = max(x0, x1); x0 = u0;
    let u2 = min(x2, x3); x3 = max(x2, x3); x2 = u2;
    let u4 = min(x4, x5); x5 = max(x4, x5); x4 = u4;

    let m0 = max(x0, min(x5, d4.a));
    let m1 = max(min(x4, d4.b), min(x3, d4.c));
    let m2 = max(min(x2, d4.d), min(x1, d4.e));
    return max(m0, max(m1, m2));
}

// Exact k_(11) (0-indexed 11th smallest, matching floor(25 * 0.5) = 12th 1-based rank)
// of a 5x5 neighborhood loaded from `tile_key` at `(lx, ly)` with stride `tile_w`.
fn select25_k11(lx: i32, ly: i32, tile_w: i32) -> u32 {
    let r0i = ly * tile_w + lx;
    let r1i = r0i + tile_w;
    let r2i = r1i + tile_w;
    let r3i = r2i + tile_w;
    let r4i = r3i + tile_w;

    // Sort all 5 rows (45 compare-swaps).
    let r0 = sort5(tile_key[r0i], tile_key[r0i + 1], tile_key[r0i + 2], tile_key[r0i + 3], tile_key[r0i + 4]);
    let r1 = sort5(tile_key[r1i], tile_key[r1i + 1], tile_key[r1i + 2], tile_key[r1i + 3], tile_key[r1i + 4]);
    let r2 = sort5(tile_key[r2i], tile_key[r2i + 1], tile_key[r2i + 2], tile_key[r2i + 3], tile_key[r2i + 4]);
    let r3 = sort5(tile_key[r3i], tile_key[r3i + 1], tile_key[r3i + 2], tile_key[r3i + 3], tile_key[r3i + 4]);
    let r4 = sort5(tile_key[r4i], tile_key[r4i + 1], tile_key[r4i + 2], tile_key[r4i + 3], tile_key[r4i + 4]);

    // Sort all 5 columns (45 compare-swaps).
    let c0 = sort5(r0.a, r1.a, r2.a, r3.a, r4.a);
    let c1 = sort5(r0.b, r1.b, r2.b, r3.b, r4.b);
    let c2 = sort5(r0.c, r1.c, r2.c, r3.c, r4.c);
    let c3 = sort5(r0.d, r1.d, r2.d, r3.d, r4.d);
    let c4 = sort5(r0.e, r1.e, r2.e, r3.e, r4.e);

    // 6 upper-left cells are guaranteed <= k_(11) and 6 lower-right cells >= k_(11).
    // k_(11) of the 25 elements equals k_(5) of the remaining 13 diagonal cells:
    //   d3 = [c3.a, c2.b, c1.c, c0.d], d5 = [c4.b, c3.c, c2.d, c1.e], d4 = [c4.a, c3.b, c2.c, c1.d, c0.e].
    let d3 = sort4(vec4u(c3.a, c2.b, c1.c, c0.d));
    let d5 = sort4(vec4u(c4.b, c3.c, c2.d, c1.e));
    let d4 = sort5(c4.a, c3.b, c2.c, c1.d, c0.e);

    // Bitonic merge of sorted d3 and reversed d5 -> sorted x0..x7 (12 compare-swaps).
    var x0 = min(d3.x, d5.w); var x4 = max(d3.x, d5.w);
    var x1 = min(d3.y, d5.z); var x5 = max(d3.y, d5.z);
    var x2 = min(d3.z, d5.y); var x6 = max(d3.z, d5.y);
    var x3 = min(d3.w, d5.x); var x7 = max(d3.w, d5.x);

    let t0 = min(x0, x2); x2 = max(x0, x2); x0 = t0;
    let t1 = min(x1, x3); x3 = max(x1, x3); x1 = t1;
    let t4 = min(x4, x6); x6 = max(x4, x6); x4 = t4;
    let t5 = min(x5, x7); x7 = max(x5, x7); x5 = t5;

    let u0 = min(x0, x1); x1 = max(x0, x1); x0 = u0;
    let u2 = min(x2, x3); x3 = max(x2, x3); x2 = u2;
    let u4 = min(x4, x5); x5 = max(x4, x5); x4 = u4;

    // Exact k_(5) of sorted x[0..5] and sorted d4[0..4].
    let m0 = max(x0, min(x5, d4.a));
    let m1 = max(min(x4, d4.b), min(x3, d4.c));
    let m2 = max(min(x2, d4.d), min(x1, d4.e));
    return max(m0, max(m1, m2));
}

fn finish_pixel(out_val: vec4f, orig: vec4f, gid: vec2u) {
    var out_straight = out_val;
    if u.preserve_alpha != 0u {
        out_straight.a = orig.a;
    }
    if u.mix_orig > 0.0 {
        out_straight = mix(out_straight, orig, u.mix_orig);
    }
    let premul = vec4f(out_straight.rgb * out_straight.a, out_straight.a);
    textureStore(dst_tex, vec2i(gid), fx_stored(premul, u.store));
}

@compute @workgroup_size(16, 8, 1)
fn median_by_channel(
    @builtin(global_invocation_id) gid: vec3u,
    @builtin(local_invocation_id) lid: vec3u,
    @builtin(workgroup_id) wid: vec3u,
) {
    let tile_w = 16 + u.wid_x - 1;
    let tile_h = 8 + u.len_y - 1;
    let tile_n = tile_w * tile_h;
    let tile_x0 = u.dst_rect.x + i32(wid.x) * 16 + u.ox0;
    let tile_y0 = u.dst_rect.y + i32(wid.y) * 8 + u.oy0;

    let tid = i32(lid.y * 16u + lid.x);
    for (var idx = tid; idx < tile_n; idx += 128) {
        let ty = idx / tile_w;
        let tx = idx - ty * tile_w;
        let gx = tile_x0 + tx;
        let gy = tile_y0 + ty;
        if gx >= u.src_rect.x && gx < u.src_rect.z && gy >= u.src_rect.y && gy < u.src_rect.w {
            let sx = i32(u.src_origin.x) + (gx - u.src_rect.x);
            let sy = i32(u.src_origin.y) + (gy - u.src_rect.y);
            let straight = load_straight(sx, sy);
            tile_rgba[idx] = straight;
            tile_key[idx] = compute_channel_bin(straight);
        } else {
            tile_rgba[idx] = vec4f(0.0);
            tile_key[idx] = 0u;
        }
    }
    workgroupBarrier();

    if i32(gid.x) >= u.dst_rect.z || i32(gid.y) >= u.dst_rect.w {
        return;
    }

    let px = u.dst_rect.x + i32(gid.x);
    let py = u.dst_rect.y + i32(gid.y);
    let lx = i32(lid.x);
    let ly = i32(lid.y);
    let dx_min = max(0, u.src_rect.x - (px + u.ox0));
    let dx_max = min(u.wid_x, u.src_rect.z - (px + u.ox0));
    let dy_min = max(0, u.src_rect.y - (py + u.oy0));
    let dy_max = min(u.len_y, u.src_rect.w - (py + u.oy0));
    let n_valid = u32(max(0, dx_max - dx_min) * max(0, dy_max - dy_min));

    let center_idx = (ly - u.oy0) * tile_w + (lx - u.ox0);
    let orig = tile_rgba[center_idx];
    if n_valid == 0u {
        textureStore(dst_tex, vec2i(gid.xy), vec4f(0.0));
        return;
    }

    let rank_goal = clamp(u32(floor(f32(n_valid) * u.level_frac + 1e-5)), 1u, n_valid);
    let win = find_bin_direct(lx, ly, dx_min, dx_max, dy_min, dy_max, tile_w, rank_goal);

    var sum = vec4f(0.0);
    var cnt = 0u;
    for (var dy = dy_min; dy < dy_max; dy += 1) {
        let row = (ly + dy) * tile_w + lx;
        for (var dx = dx_min; dx < dx_max; dx += 1) {
            let idx = row + dx;
            if tile_key[idx] == win {
                sum += tile_rgba[idx];
                cnt += 1u;
            }
        }
    }
    finish_pixel(sum / max(f32(cnt), 1.0), orig, gid.xy);
}

@compute @workgroup_size(16, 8, 1)
fn median_by_channel_5x5(
    @builtin(global_invocation_id) gid: vec3u,
    @builtin(local_invocation_id) lid: vec3u,
    @builtin(workgroup_id) wid: vec3u,
) {
    // Fixed 5x5 tile: (16 + 4) x (8 + 4) = 20 x 12 = 240 texels (< 2 loads/thread).
    const TILE_W: i32 = 20;
    const TILE_N: i32 = 240;
    let tile_x0 = u.dst_rect.x + i32(wid.x) * 16 - 2;
    let tile_y0 = u.dst_rect.y + i32(wid.y) * 8 - 2;

    let tid = i32(lid.y * 16u + lid.x);
    for (var idx = tid; idx < TILE_N; idx += 128) {
        let ty = idx / TILE_W;
        let tx = idx - ty * TILE_W;
        let gx = tile_x0 + tx;
        let gy = tile_y0 + ty;
        if gx >= u.src_rect.x && gx < u.src_rect.z && gy >= u.src_rect.y && gy < u.src_rect.w {
            let sx = i32(u.src_origin.x) + (gx - u.src_rect.x);
            let sy = i32(u.src_origin.y) + (gy - u.src_rect.y);
            let straight = load_straight(sx, sy);
            tile_rgba[idx] = straight;
            tile_key[idx] = compute_channel_bin(straight);
        } else {
            tile_rgba[idx] = vec4f(0.0);
            tile_key[idx] = 0u;
        }
    }
    workgroupBarrier();

    if i32(gid.x) >= u.dst_rect.z || i32(gid.y) >= u.dst_rect.w {
        return;
    }

    let px = u.dst_rect.x + i32(gid.x);
    let py = u.dst_rect.y + i32(gid.y);
    let lx = i32(lid.x);
    let ly = i32(lid.y);
    let orig = tile_rgba[(ly + 2) * TILE_W + (lx + 2)];

    let interior = px - 2 >= u.src_rect.x
        && px + 3 <= u.src_rect.z
        && py - 2 >= u.src_rect.y
        && py + 3 <= u.src_rect.w;

    if interior {
        let win = select25_k11(lx, ly, TILE_W);
        var sum = vec4f(0.0);
        var cnt = 0.0;
        for (var dy = 0; dy < 5; dy += 1) {
            let row = (ly + dy) * TILE_W + lx;
            if tile_key[row] == win { sum += tile_rgba[row]; cnt += 1.0; }
            if tile_key[row + 1] == win { sum += tile_rgba[row + 1]; cnt += 1.0; }
            if tile_key[row + 2] == win { sum += tile_rgba[row + 2]; cnt += 1.0; }
            if tile_key[row + 3] == win { sum += tile_rgba[row + 3]; cnt += 1.0; }
            if tile_key[row + 4] == win { sum += tile_rgba[row + 4]; cnt += 1.0; }
        }
        finish_pixel(sum / max(cnt, 1.0), orig, gid.xy);
        return;
    }

    let dx_min = max(0, u.src_rect.x - (px - 2));
    let dx_max = min(5, u.src_rect.z - (px - 2));
    let dy_min = max(0, u.src_rect.y - (py - 2));
    let dy_max = min(5, u.src_rect.w - (py - 2));
    let n_valid = u32(max(0, dx_max - dx_min) * max(0, dy_max - dy_min));
    if n_valid == 0u {
        textureStore(dst_tex, vec2i(gid.xy), vec4f(0.0));
        return;
    }
    let rank_goal = clamp(u32(floor(f32(n_valid) * 0.5 + 1e-5)), 1u, n_valid);
    let win = find_bin_direct(lx, ly, dx_min, dx_max, dy_min, dy_max, TILE_W, rank_goal);
    var sum = vec4f(0.0);
    var cnt = 0.0;
    for (var dy = dy_min; dy < dy_max; dy += 1) {
        let row = (ly + dy) * TILE_W + lx;
        for (var dx = dx_min; dx < dx_max; dx += 1) {
            let idx = row + dx;
            if tile_key[idx] == win {
                sum += tile_rgba[idx];
                cnt += 1.0;
            }
        }
    }
    finish_pixel(sum / max(cnt, 1.0), orig, gid.xy);
}

@compute @workgroup_size(16, 8, 1)
fn median_by_channel_2x2(
    @builtin(global_invocation_id) gid: vec3u,
    @builtin(local_invocation_id) lid: vec3u,
    @builtin(workgroup_id) wid: vec3u,
) {
    // Fixed 2x2 tile: (16 + 1) x (8 + 1) = 17 x 9 = 153 texels.
    const TILE_W: i32 = 17;
    const TILE_N: i32 = 153;
    let tile_x0 = u.dst_rect.x + i32(wid.x) * 16 - 1;
    let tile_y0 = u.dst_rect.y + i32(wid.y) * 8 - 1;

    let tid = i32(lid.y * 16u + lid.x);
    for (var idx = tid; idx < TILE_N; idx += 128) {
        let ty = idx / TILE_W;
        let tx = idx - ty * TILE_W;
        let gx = tile_x0 + tx;
        let gy = tile_y0 + ty;
        if gx >= u.src_rect.x && gx < u.src_rect.z && gy >= u.src_rect.y && gy < u.src_rect.w {
            let sx = i32(u.src_origin.x) + (gx - u.src_rect.x);
            let sy = i32(u.src_origin.y) + (gy - u.src_rect.y);
            let straight = load_straight(sx, sy);
            tile_rgba[idx] = straight;
            tile_key[idx] = compute_channel_bin(straight);
        } else {
            tile_rgba[idx] = vec4f(0.0);
            tile_key[idx] = 0u;
        }
    }
    workgroupBarrier();

    if i32(gid.x) >= u.dst_rect.z || i32(gid.y) >= u.dst_rect.w {
        return;
    }

    let px = u.dst_rect.x + i32(gid.x);
    let py = u.dst_rect.y + i32(gid.y);
    let lx = i32(lid.x);
    let ly = i32(lid.y);
    let orig = tile_rgba[(ly + 1) * TILE_W + (lx + 1)];

    let interior = px - 1 >= u.src_rect.x
        && px + 1 <= u.src_rect.z
        && py - 1 >= u.src_rect.y
        && py + 1 <= u.src_rect.w;

    if interior {
        let i0 = ly * TILE_W + lx;
        let i1 = i0 + 1;
        let i2 = i0 + TILE_W;
        let i3 = i2 + 1;
        let k0 = tile_key[i0];
        let k1 = tile_key[i1];
        let k2 = tile_key[i2];
        let k3 = tile_key[i3];
        // Exact k_(1) (2nd smallest) of 4 keys.
        let lo0 = min(k0, k1); let hi0 = max(k0, k1);
        let lo1 = min(k2, k3); let hi1 = max(k2, k3);
        let win = min(max(lo0, lo1), min(hi0, hi1));
        var sum = vec4f(0.0);
        var cnt = 0.0;
        if k0 == win { sum += tile_rgba[i0]; cnt += 1.0; }
        if k1 == win { sum += tile_rgba[i1]; cnt += 1.0; }
        if k2 == win { sum += tile_rgba[i2]; cnt += 1.0; }
        if k3 == win { sum += tile_rgba[i3]; cnt += 1.0; }
        finish_pixel(sum / max(cnt, 1.0), orig, gid.xy);
        return;
    }

    let dx_min = max(0, u.src_rect.x - (px - 1));
    let dx_max = min(2, u.src_rect.z - (px - 1));
    let dy_min = max(0, u.src_rect.y - (py - 1));
    let dy_max = min(2, u.src_rect.w - (py - 1));
    let n_valid = u32(max(0, dx_max - dx_min) * max(0, dy_max - dy_min));
    if n_valid == 0u {
        textureStore(dst_tex, vec2i(gid.xy), vec4f(0.0));
        return;
    }
    let rank_goal = clamp(u32(floor(f32(n_valid) * 0.5 + 1e-5)), 1u, n_valid);
    let win = find_bin_direct(lx, ly, dx_min, dx_max, dy_min, dy_max, TILE_W, rank_goal);
    var sum = vec4f(0.0);
    var cnt = 0.0;
    for (var dy = dy_min; dy < dy_max; dy += 1) {
        let row = (ly + dy) * TILE_W + lx;
        for (var dx = dx_min; dx < dx_max; dx += 1) {
            let idx = row + dx;
            if tile_key[idx] == win {
                sum += tile_rgba[idx];
                cnt += 1.0;
            }
        }
    }
    finish_pixel(sum / max(cnt, 1.0), orig, gid.xy);
}

@compute @workgroup_size(16, 8, 1)
fn median_by_channel_3x3(
    @builtin(global_invocation_id) gid: vec3u,
    @builtin(local_invocation_id) lid: vec3u,
    @builtin(workgroup_id) wid: vec3u,
) {
    // Fixed 3x3 tile: (16 + 2) x (8 + 2) = 18 x 10 = 180 texels.
    const TILE_W: i32 = 18;
    const TILE_N: i32 = 180;
    let tile_x0 = u.dst_rect.x + i32(wid.x) * 16 - 1;
    let tile_y0 = u.dst_rect.y + i32(wid.y) * 8 - 1;

    let tid = i32(lid.y * 16u + lid.x);
    for (var idx = tid; idx < TILE_N; idx += 128) {
        let ty = idx / TILE_W;
        let tx = idx - ty * TILE_W;
        let gx = tile_x0 + tx;
        let gy = tile_y0 + ty;
        if gx >= u.src_rect.x && gx < u.src_rect.z && gy >= u.src_rect.y && gy < u.src_rect.w {
            let sx = i32(u.src_origin.x) + (gx - u.src_rect.x);
            let sy = i32(u.src_origin.y) + (gy - u.src_rect.y);
            let straight = load_straight(sx, sy);
            tile_rgba[idx] = straight;
            tile_key[idx] = compute_channel_bin(straight);
        } else {
            tile_rgba[idx] = vec4f(0.0);
            tile_key[idx] = 0u;
        }
    }
    workgroupBarrier();

    if i32(gid.x) >= u.dst_rect.z || i32(gid.y) >= u.dst_rect.w {
        return;
    }

    let px = u.dst_rect.x + i32(gid.x);
    let py = u.dst_rect.y + i32(gid.y);
    let lx = i32(lid.x);
    let ly = i32(lid.y);
    let orig = tile_rgba[(ly + 1) * TILE_W + (lx + 1)];

    let interior = px - 1 >= u.src_rect.x
        && px + 2 <= u.src_rect.z
        && py - 1 >= u.src_rect.y
        && py + 2 <= u.src_rect.w;

    if interior {
        let win = select9_k3(lx, ly, TILE_W);
        var sum = vec4f(0.0);
        var cnt = 0.0;
        for (var dy = 0; dy < 3; dy += 1) {
            let row = (ly + dy) * TILE_W + lx;
            if tile_key[row] == win { sum += tile_rgba[row]; cnt += 1.0; }
            if tile_key[row + 1] == win { sum += tile_rgba[row + 1]; cnt += 1.0; }
            if tile_key[row + 2] == win { sum += tile_rgba[row + 2]; cnt += 1.0; }
        }
        finish_pixel(sum / max(cnt, 1.0), orig, gid.xy);
        return;
    }

    let dx_min = max(0, u.src_rect.x - (px - 1));
    let dx_max = min(3, u.src_rect.z - (px - 1));
    let dy_min = max(0, u.src_rect.y - (py - 1));
    let dy_max = min(3, u.src_rect.w - (py - 1));
    let n_valid = u32(max(0, dx_max - dx_min) * max(0, dy_max - dy_min));
    if n_valid == 0u {
        textureStore(dst_tex, vec2i(gid.xy), vec4f(0.0));
        return;
    }
    let rank_goal = clamp(u32(floor(f32(n_valid) * 0.5 + 1e-5)), 1u, n_valid);
    let win = find_bin_direct(lx, ly, dx_min, dx_max, dy_min, dy_max, TILE_W, rank_goal);
    var sum = vec4f(0.0);
    var cnt = 0.0;
    for (var dy = dy_min; dy < dy_max; dy += 1) {
        let row = (ly + dy) * TILE_W + lx;
        for (var dx = dx_min; dx < dx_max; dx += 1) {
            let idx = row + dx;
            if tile_key[idx] == win {
                sum += tile_rgba[idx];
                cnt += 1.0;
            }
        }
    }
    finish_pixel(sum / max(cnt, 1.0), orig, gid.xy);
}

@compute @workgroup_size(16, 8, 1)
fn median_argb_sep_5x5(
    @builtin(global_invocation_id) gid: vec3u,
    @builtin(local_invocation_id) lid: vec3u,
    @builtin(workgroup_id) wid: vec3u,
) {
    const TILE_W: i32 = 20;
    const TILE_N: i32 = 240;
    let tile_x0 = u.dst_rect.x + i32(wid.x) * 16 - 2;
    let tile_y0 = u.dst_rect.y + i32(wid.y) * 8 - 2;

    let tid = i32(lid.y * 16u + lid.x);
    for (var idx = tid; idx < TILE_N; idx += 128) {
        let ty = idx / TILE_W;
        let tx = idx - ty * TILE_W;
        let gx = tile_x0 + tx;
        let gy = tile_y0 + ty;
        if gx >= u.src_rect.x && gx < u.src_rect.z && gy >= u.src_rect.y && gy < u.src_rect.w {
            let sx = i32(u.src_origin.x) + (gx - u.src_rect.x);
            let sy = i32(u.src_origin.y) + (gy - u.src_rect.y);
            tile_key[idx] = pack_argb_bins(load_straight(sx, sy));
        } else {
            tile_key[idx] = 0u;
        }
    }
    workgroupBarrier();

    if i32(gid.x) >= u.dst_rect.z || i32(gid.y) >= u.dst_rect.w {
        return;
    }

    let px = u.dst_rect.x + i32(gid.x);
    let py = u.dst_rect.y + i32(gid.y);
    let lx = i32(lid.x);
    let ly = i32(lid.y);

    var orig = vec4f(0.0);
    if u.preserve_alpha != 0u || u.mix_orig > 0.0 {
        let sx = i32(u.src_origin.x) + (px - u.src_rect.x);
        let sy = i32(u.src_origin.y) + (py - u.src_rect.y);
        orig = load_straight(sx, sy);
    }

    let interior = px - 2 >= u.src_rect.x
        && px + 3 <= u.src_rect.z
        && py - 2 >= u.src_rect.y
        && py + 3 <= u.src_rect.w;

    var r_bin: u32;
    var g_bin: u32;
    var b_bin: u32;
    var out_a: f32;
    if interior {
        r_bin = select25_k11_shifted(lx, ly, TILE_W, 0u);
        g_bin = select25_k11_shifted(lx, ly, TILE_W, 8u);
        b_bin = select25_k11_shifted(lx, ly, TILE_W, 16u);
        if u.preserve_alpha != 0u {
            out_a = orig.a;
        } else {
            out_a = f32(select25_k11_shifted(lx, ly, TILE_W, 24u)) / 255.0;
        }
    } else {
        let dx_min = max(0, u.src_rect.x - (px - 2));
        let dx_max = min(5, u.src_rect.z - (px - 2));
        let dy_min = max(0, u.src_rect.y - (py - 2));
        let dy_max = min(5, u.src_rect.w - (py - 2));
        let n_valid = u32(max(0, dx_max - dx_min) * max(0, dy_max - dy_min));
        if n_valid == 0u {
            textureStore(dst_tex, vec2i(gid.xy), vec4f(0.0));
            return;
        }
        let rank_goal = clamp(u32(floor(f32(n_valid) * 0.5 + 1e-5)), 1u, n_valid);
        r_bin = find_bin_shifted(lx, ly, dx_min, dx_max, dy_min, dy_max, TILE_W, rank_goal, 0u);
        g_bin = find_bin_shifted(lx, ly, dx_min, dx_max, dy_min, dy_max, TILE_W, rank_goal, 8u);
        b_bin = find_bin_shifted(lx, ly, dx_min, dx_max, dy_min, dy_max, TILE_W, rank_goal, 16u);
        if u.preserve_alpha != 0u {
            out_a = orig.a;
        } else {
            out_a = f32(find_bin_shifted(lx, ly, dx_min, dx_max, dy_min, dy_max, TILE_W, rank_goal, 24u)) / 255.0;
        }
    }
    var out_straight = vec4f(
        f32(r_bin) / 255.0,
        f32(g_bin) / 255.0,
        f32(b_bin) / 255.0,
        out_a,
    );
    if u.mix_orig > 0.0 {
        out_straight = mix(out_straight, orig, u.mix_orig);
    }
    let premul = vec4f(out_straight.rgb * out_straight.a, out_straight.a);
    textureStore(dst_tex, vec2i(gid.xy), fx_stored(premul, u.store));
}

@compute @workgroup_size(16, 8, 1)
fn median_argb_sep(
    @builtin(global_invocation_id) gid: vec3u,
    @builtin(local_invocation_id) lid: vec3u,
    @builtin(workgroup_id) wid: vec3u,
) {
    let tile_w = 16 + u.wid_x - 1;
    let tile_h = 8 + u.len_y - 1;
    let tile_n = tile_w * tile_h;
    let tile_x0 = u.dst_rect.x + i32(wid.x) * 16 + u.ox0;
    let tile_y0 = u.dst_rect.y + i32(wid.y) * 8 + u.oy0;

    let tid = i32(lid.y * 16u + lid.x);
    for (var idx = tid; idx < tile_n; idx += 128) {
        let ty = idx / tile_w;
        let tx = idx - ty * tile_w;
        let gx = tile_x0 + tx;
        let gy = tile_y0 + ty;
        if gx >= u.src_rect.x && gx < u.src_rect.z && gy >= u.src_rect.y && gy < u.src_rect.w {
            let sx = i32(u.src_origin.x) + (gx - u.src_rect.x);
            let sy = i32(u.src_origin.y) + (gy - u.src_rect.y);
            tile_key[idx] = pack_argb_bins(load_straight(sx, sy));
        } else {
            tile_key[idx] = 0u;
        }
    }
    workgroupBarrier();

    if i32(gid.x) >= u.dst_rect.z || i32(gid.y) >= u.dst_rect.w {
        return;
    }

    let px = u.dst_rect.x + i32(gid.x);
    let py = u.dst_rect.y + i32(gid.y);
    let lx = i32(lid.x);
    let ly = i32(lid.y);
    let dx_min = max(0, u.src_rect.x - (px + u.ox0));
    let dx_max = min(u.wid_x, u.src_rect.z - (px + u.ox0));
    let dy_min = max(0, u.src_rect.y - (py + u.oy0));
    let dy_max = min(u.len_y, u.src_rect.w - (py + u.oy0));
    let n_valid = u32(max(0, dx_max - dx_min) * max(0, dy_max - dy_min));

    if n_valid == 0u {
        textureStore(dst_tex, vec2i(gid.xy), vec4f(0.0));
        return;
    }

    let rank_goal = clamp(u32(floor(f32(n_valid) * u.level_frac + 1e-5)), 1u, n_valid);
    let r_bin = find_bin_shifted(lx, ly, dx_min, dx_max, dy_min, dy_max, tile_w, rank_goal, 0u);
    let g_bin = find_bin_shifted(lx, ly, dx_min, dx_max, dy_min, dy_max, tile_w, rank_goal, 8u);
    let b_bin = find_bin_shifted(lx, ly, dx_min, dx_max, dy_min, dy_max, tile_w, rank_goal, 16u);

    var orig = vec4f(0.0);
    if u.preserve_alpha != 0u || u.mix_orig > 0.0 {
        let sx = i32(u.src_origin.x) + (px - u.src_rect.x);
        let sy = i32(u.src_origin.y) + (py - u.src_rect.y);
        orig = load_straight(sx, sy);
    }

    var out_a: f32;
    if u.preserve_alpha != 0u {
        out_a = orig.a;
    } else {
        let a_bin = find_bin_shifted(lx, ly, dx_min, dx_max, dy_min, dy_max, tile_w, rank_goal, 24u);
        out_a = f32(a_bin) / 255.0;
    }
    var out_straight = vec4f(
        f32(r_bin) / 255.0,
        f32(g_bin) / 255.0,
        f32(b_bin) / 255.0,
        out_a,
    );
    if u.mix_orig > 0.0 {
        out_straight = mix(out_straight, orig, u.mix_orig);
    }
    let premul = vec4f(out_straight.rgb * out_straight.a, out_straight.a);
    textureStore(dst_tex, vec2i(gid.xy), fx_stored(premul, u.store));
}
