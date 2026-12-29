// Layer masks (src/mask.rs, AE-CMP-038..045).
//
// vs_edge/fs_edge: exact-area coverage accumulation. Each instance is one path
// edge; its quad spans the edge's rows from the edge to the texel containing the
// right bound of the path (right of it all windings cancel). A texel receives the signed area of the texel that lies to the right of
// the edge (within the edge's rows), so after additive blending every texel holds
// its winding number, fractional along edges (anti-aliasing). R: path.
// G: the expansion outline's coverage, drawn by tile instances (chan 2) that
// do not overlap: 1 for a tile wholly within the distance, else per texel from
// the distance to the tile's path segments (src/mask.rs, Outline). While the shutter is
// open the expansion can change (chan 4: the mean over all), and the path can move (chan 5: what
// each time has more or less than the path alone, added to its coverage).
//
// vs_full/fs_pass: resolve (fill rule, expansion), separable
// feather, and the combine pass (bilinear upsample, inversion and
// opacity, mode via fixed-function blending; a difference reads what it is
// from).
//
// Every mask of a frame shares atlas pages: each raster is a region with a zero
// gutter, draws are scissored to it, and reads stay inside it (src_rect).
// Everything is computed in region-local texels (and bilinear reads are done
// here from them, not by the sampler from page uv), so a region's texels do
// not depend on where the atlas put it: a raster kept from the frame before
// can be copied to its next place unchanged.

// chan 0: a path edge. chan 2: an outline tile, p0..p1 its texels, xmax the
// distance (layer px), weight the index of its first segment, pad how many
// (0: wholly within the distance). chan 3: a segment (never drawn), p0 and p1
// in layer px from the raster's origin, origin the layer px per texel; or eight numbers of a
// list, p0 to size, xmax how many it has. chan 4 and 5: an outline tile of several distances,
// xmax the index of their list; in 5 the list's weight is what the tile counts, and pad -1 is a
// tile inside the path that is taken off.
struct Edge {
    // Ends in region texels.
    p0: vec2<f32>,
    p1: vec2<f32>,
    // The region's origin in its page, and the page (target) size.
    origin: vec2<f32>,
    size: vec2<f32>,
    // Right end of the quad (region texels), channel.
    xmax: f32,
    chan: u32,
    // Winding contribution: 1, or 1/N for variable-width feather contours.
    weight: f32,
    pad: f32,
}

struct Pass {
    // Target texel (in its region) -> source texel (in its region):
    // s = t * map.xy + map.zw.
    map: vec4<f32>,
    // The target region's origin in its page (x, y).
    origin: vec4<f32>,
    // First texel of the target's window (x, y) and of the source's (z, w):
    // regions hold windows of whole rasters, and texels are computed in the
    // whole raster's coordinates (the same as for a layer shown whole).
    window: vec4<f32>,
    // Blur direction (x, y), sigma (source texels), radius (taps each side).
    blur: vec4<f32>,
    // Output = a + b * coverage (x, y); kernel normalisation (z), or the list of the kernel's
    // weights (w, 1 more than its index; 0: none).
    value: vec4<f32>,
    // Source kind (0 winding, 1 coverage texels, 2 coverage bilinear, 3 the
    // same, its difference from t_under), fill rule (0 nonzero, 1 even-odd),
    // expansion (0 none, 1 grow, 2 shrink, 3 add).
    mode: vec4<u32>,
    // The source region in its atlas page: origin (x, y), size (w, h) in texels.
    src_rect: vec4<f32>,
}

@group(0) @binding(0) var<storage, read> edges: array<Edge>;
@group(0) @binding(1) var<storage, read> passes: array<Pass>;
@group(0) @binding(2) var t_in: texture_2d<f32>;
@group(0) @binding(3) var s_linear: sampler;
// The masks merged before a difference: a copy, in the target's texels.
@group(0) @binding(4) var t_under: texture_2d<f32>;

struct EdgeOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) @interpolate(flat) edge: u32,
}

@vertex
fn vs_edge(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> EdgeOut {
    let e = edges[ii];
    var x0 = floor(min(e.p0.x, e.p1.x));
    var x1 = max(floor(e.xmax) + 1.0, x0 + 1.0);
    var y0 = floor(min(e.p0.y, e.p1.y));
    var y1 = max(ceil(max(e.p0.y, e.p1.y)), y0 + 1.0);
    if e.chan >= 2u {
        x0 = e.p0.x;
        y0 = e.p0.y;
        x1 = e.p1.x;
        y1 = e.p1.y;
    }
    let cx = vi == 1u || vi == 4u || vi == 5u;
    let cy = vi == 2u || vi == 3u || vi == 5u;
    let p = vec2<f32>(select(x0, x1, cx), select(y0, y1, cy)) + e.origin;
    var out: EdgeOut;
    out.pos = vec4<f32>(p.x / e.size.x * 2.0 - 1.0, 1.0 - p.y / e.size.y * 2.0, 0.0, 1.0);
    out.edge = ii;
    return out;
}

// Antiderivative of g(t) = clamp(1 - t, 0, 1): the covered fraction of a texel
// row [0, 1] to the right of x = t.
fn area_g(t: f32) -> f32 {
    if t <= 0.0 {
        return t;
    }
    if t >= 1.0 {
        return 0.5;
    }
    return t - 0.5 * t * t;
}

// Number `i` of the list that begins at `first`.
fn listed(first: u32, i: u32) -> f32 {
    let e = edges[first + i / 8u];
    let four = select(vec4<f32>(e.p0, e.p1), vec4<f32>(e.origin, e.size), (i & 4u) != 0u);
    return four[i & 3u];
}

struct Near {
    // How far the path is, and the side: positive inside.
    d: f32,
    side: f32,
    // Layer px per texel across the boundary, and which way that is.
    step: f32,
    n: vec2<f32>,
}

// The path as texel `cell` of the outline tile `e` sees it.
fn nearest(e: Edge, cell: vec2<f32>) -> Near {
    let first = u32(e.weight);
    let ps = edges[first].origin;
    let q = (cell + 0.5) * ps;
    var best = 3.0e38;
    var dir = vec2<f32>(0.0);
    var side = 0.0;
    for (var i = 0u; i < u32(e.pad); i++) {
        let s = edges[first + i];
        let ab = s.p1 - s.p0;
        let t = clamp(dot(q - s.p0, ab) / max(dot(ab, ab), 1e-20), 0.0, 1.0);
        let v = q - (s.p0 + ab * t);
        let d2 = dot(v, v);
        // (At a corner of the path both of its segments count for the side.)
        let same = 1e-4 * best + 1e-6;
        if d2 <= best + same {
            if d2 < best - same {
                side = 0.0;
            }
            side += (ab.y * v.x - ab.x * v.y) / max(length(ab), 1e-10);
        }
        if d2 < best {
            best = d2;
            dir = v;
        }
    }
    let d = sqrt(best);
    var step = max(ps.x, ps.y);
    var n = vec2<f32>(0.0);
    if d > 1e-6 {
        step = length(ps * dir) / d;
        n = abs(dir) / d;
    }
    return Near(d, side, step, n);
}

// Coverage of a texel whose middle is `within` the boundary (layer px): ramping over one texel
// across it, counted in the 16 x 16 cells of it the mask touches (src/mask.rs, `touched`): the
// `grown` mask's, or what is left of a shrunk one's.
fn ramp(within: f32, near: Near, grown: bool) -> f32 {
    var c = clamp(within / near.step + 0.5, 0.0, 1.0);
    if min(near.n.x, near.n.y) < 1e-4 {
        // Along the texels: on a line between cells.
        return select(floor(c * 16.0 + 1e-3), ceil(c * 16.0 - 1e-3), grown) / 16.0;
    }
    if c > 0.0 && c < 1.0 {
        c += select(-1.0, 1.0, grown) * (near.n.x + near.n.y) / 32.0;
    }
    return clamp(c, 0.0, 1.0);
}

// Coverage of texel `cell` by the outline tile `e`: the texels within the distance of the path.
fn outline_cov(e: Edge, cell: vec2<f32>) -> f32 {
    if e.pad == 0.0 {
        return 1.0;
    }
    let near = nearest(e, cell);
    return ramp(abs(e.xmax) - near.d, near, e.xmax > 0.0);
}

// The same while the distance changes: the mean over the list.
fn outlines_cov(e: Edge, cell: vec2<f32>) -> f32 {
    if e.pad == 0.0 {
        return 1.0;
    }
    let near = nearest(e, cell);
    let at = u32(e.xmax);
    let count = u32(edges[at].xmax);
    // (Not less than the path's own, which these are joined with.)
    let own = ramp(select(-near.d, near.d, near.side > 0.0), near, true);
    var sum = 0.0;
    for (var i = 0u; i < count; i++) {
        let distance = listed(at, i);
        if distance > 0.0 {
            sum += max(ramp(distance - near.d, near, true), own);
        } else if distance < 0.0 {
            sum += ramp(-distance - near.d, near, false);
        }
    }
    return sum / f32(count);
}

// What texel `cell` has more or less than the path covers of it: the mean over the list.
fn outlines_added(e: Edge, cell: vec2<f32>) -> f32 {
    let at = u32(e.xmax);
    let share = edges[at].weight;
    if e.pad <= 0.0 {
        return select(share, -share, e.pad < 0.0);
    }
    let near = nearest(e, cell);
    let within = select(-near.d, near.d, near.side > 0.0);
    let count = u32(edges[at].xmax);
    var sum = 0.0;
    for (var i = 0u; i < count; i++) {
        sum += ramp(listed(at, i) + within, near, true);
    }
    return share * (sum / f32(count) - ramp(within, near, true));
}

@fragment
fn fs_edge(in: EdgeOut) -> @location(0) vec4<f32> {
    let e = edges[in.edge];
    let cell = floor(in.pos.xy) - e.origin;
    if e.chan >= 2u {
        var c = 0.0;
        if e.chan == 2u {
            c = outline_cov(e, cell);
        } else if e.chan == 4u {
            c = outlines_cov(e, cell);
        } else {
            c = outlines_added(e, cell);
        }
        return vec4<f32>(0.0, c, 0.0, 0.0);
    }
    let ya = max(min(e.p0.y, e.p1.y), cell.y);
    let yb = min(max(e.p0.y, e.p1.y), cell.y + 1.0);
    if yb <= ya {
        discard;
    }
    let dy = e.p1.y - e.p0.y;
    let slope = (e.p1.x - e.p0.x) / dy;
    let ta = e.p0.x + (ya - e.p0.y) * slope - cell.x;
    let tb = e.p0.x + (yb - e.p0.y) * slope - cell.x;
    var avg: f32;
    if max(ta, tb) <= 0.0 {
        avg = 1.0;
    } else if min(ta, tb) >= 1.0 {
        discard;
    } else if abs(tb - ta) < 1e-4 {
        avg = clamp(1.0 - 0.5 * (ta + tb), 0.0, 1.0);
    } else {
        avg = (area_g(tb) - area_g(ta)) / (tb - ta);
    }
    return vec4<f32>(sign(dy) * (yb - ya) * avg * e.weight, 0.0, 0.0, 0.0);
}

struct FullOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) @interpolate(flat) pass_index: u32,
}

@vertex
fn vs_full(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> FullOut {
    let uv = vec2<f32>(f32((vi << 1u) & 2u), f32(vi & 2u));
    var out: FullOut;
    out.pos = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    out.pass_index = ii;
    return out;
}

fn fill(w: f32, even_odd: bool) -> f32 {
    if even_odd {
        return abs(w - 2.0 * round(0.5 * w));
    }
    return min(abs(w), 1.0);
}

// Coverage of texel `cell` of the whole source raster (0 outside its window).
fn load_cov(pd: Pass, cell: vec2<i32>) -> f32 {
    let local = cell - vec2<i32>(pd.window.zw);
    if any(local < vec2<i32>(0)) || any(local >= vec2<i32>(pd.src_rect.zw)) {
        return 0.0;
    }
    let t = textureLoad(t_in, local + vec2<i32>(pd.src_rect.xy), 0);
    if pd.mode.x != 0u {
        return t.x;
    }
    var c = fill(t.x, pd.mode.y == 1u);
    if pd.mode.z == 1u {
        c = max(c, min(abs(t.y), 1.0));
    } else if pd.mode.z == 2u {
        c = c * (1.0 - min(abs(t.y), 1.0));
    } else if pd.mode.z == 3u {
        c = clamp(c + t.y, 0.0, 1.0);
    }
    return c;
}

// Texel `cell` of the source region (0 in the gutter around it).
fn load_region(pd: Pass, cell: vec2<i32>) -> f32 {
    if any(cell < vec2<i32>(0)) || any(cell >= vec2<i32>(pd.src_rect.zw)) {
        return 0.0;
    }
    return textureLoad(t_in, cell + vec2<i32>(pd.src_rect.xy), 0).x;
}

// Three boxes in a row (src/mask.rs, `bell`).
fn bell(x: f32) -> f32 {
    let t = abs(x);
    let s = max(1.5 - t, 0.0);
    return select(0.5 * s * s, 0.75 - t * t, t < 0.5);
}

@fragment
fn fs_pass(in: FullOut) -> @location(0) vec4<f32> {
    let pd = passes[in.pass_index];
    // Target and source texels in their whole rasters' coordinates.
    let t = (in.pos.xy - pd.origin.xy) + pd.window.xy;
    let s = t * pd.map.xy + pd.map.zw;
    var c: f32;
    if pd.mode.x >= 2u {
        // Bilinear, half a texel into the region's zero gutter, no further.
        let p = clamp(s - pd.window.zw, vec2<f32>(-0.5), pd.src_rect.zw + 0.5) - 0.5;
        let i = floor(p);
        let f = p - i;
        let a = vec2<i32>(i);
        let top = mix(load_region(pd, a), load_region(pd, a + vec2<i32>(1, 0)), f.x);
        let bottom = mix(
            load_region(pd, a + vec2<i32>(0, 1)),
            load_region(pd, a + vec2<i32>(1, 1)),
            f.x,
        );
        c = mix(top, bottom, f.y);
    } else {
        let base = vec2<i32>(floor(s));
        let r = i32(pd.blur.w);
        if r == 0 {
            c = load_cov(pd, base);
        } else {
            let dir = vec2<i32>(pd.blur.xy);
            var acc = 0.0;
            if pd.value.w > 0.0 {
                let weights = u32(pd.value.w) - 1u;
                for (var i = -r; i <= r; i++) {
                    acc += listed(weights, u32(abs(i))) * load_cov(pd, base + dir * i);
                }
                c = acc;
            } else {
                let k = 0.5 / pd.blur.z;
                for (var i = -r; i <= r; i++) {
                    acc += bell(f32(i) * k) * load_cov(pd, base + dir * i);
                }
                c = acc * pd.value.z;
            }
        }
    }
    var v = clamp(pd.value.x + pd.value.y * c, 0.0, 1.0);
    if pd.mode.x == 3u {
        v = abs(textureLoad(t_under, vec2<i32>(floor(in.pos.xy)), 0).x - v);
    }
    return vec4<f32>(v, 0.0, 0.0, 1.0);
}
