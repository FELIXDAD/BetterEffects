// Clean-room procedural 2D Voronoi / Worley cellular texture for Sapphire
// `S_TextureCells` (`bae.effects/texture-cells`).
//
// Algorithm:
//   1. Pixel centers are normalized by full layer width around `Shift XY` and
//      scaled by `(Frequency * Frequency Rel X, Frequency)` into cell lattice space
//      so half/quarter resolution renders stay spatially invariant.
//   2. Each integer lattice node `(cx, cy)` hosts one deterministic jittered site
//      drawn uniformly from `[-JITTER_HALF, +JITTER_HALF]^2` and orbited around its
//      node by `Rotate Centers + Rotate Speed * time` (degrees, clockwise on screen).
//   3. A 5x5 neighborhood search around `round(p)` finds exact nearest (`d1`) and
//      second-nearest (`d2`) Euclidean site distances with zero grid-clipping seams,
//      mapping to the normalized Voronoi ramp `v = 2 * d1 / (d1 + d2)` (0 at cell
//      centers, 1 along every Voronoi ridge), optionally inverted via `1 - v`.
//   4. Linear color interpolation `mix(Color0 + Offset0, Color1 * Brightness1, v)`
//      preserves HDR/negative values in 32-bit float (`Store::All`), followed by
//      straight-RGB Combine (`Texture Only`, `Mult`, `Add`, `Screen`, `Difference`,
//      `Overlay`) and `Output Opacity` (`All Opaque` or `Copy From Input`, with an
//      alpha == 0 early-out).

struct CellsUniform {
    // Output ROI: x0, y0, width, height (render texels).
    dst: vec4<i32>,
    // Input image rect: x0, y0, width, height (render texels).
    src: vec4<i32>,
    // Input texture origin (xy); input alpha mode (0 premul, 1 straight, 2 opaque) (z);
    // output Store mode (0 Cut, 1 All/32f, 2 Whole8, 3 Whole16) (w).
    origin: vec4<u32>,
    // combine (1 TextureOnly, 2 Mult, 3 Add, 4 Screen, 5 Diff, 6 Overlay) (x),
    // output_opacity (1 AllOpaque, 2 CopyFromInput) (y),
    // invert (0 false, 1 true) (z),
    // pad (w).
    modes: vec4<u32>,
    // seed_x (x), seed_y (y), pad (zw).
    seeds: vec4<u32>,
    // shift_texels (xy), inv_layer_w_texels (z), pixel_aspect (w).
    geom: vec4<f32>,
    // cell_scale (freq * freq_rel_x, freq) (xy), rot_cos (z), rot_sin (w).
    cell: vec4<f32>,
    // effective color0 = Color0 + Offset0 (rgb), jitter_half (w).
    c0: vec4<f32>,
    // effective color1 = Color1 * Brightness1 (rgb), pad (w).
    c1: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: CellsUniform;
@group(0) @binding(1) var picture: texture_2d<f32>;
@group(0) @binding(2) var out: texture_storage_2d<WORKING_FORMAT, write>;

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
    var h: u32 = bitcast<u32>(ix) * 374761393u
        + bitcast<u32>(iy) * 668265263u
        + seed * 1442695041u;
    h = (h ^ (h >> 13u)) * 1274126177u;
    h = h ^ (h >> 16u);
    return f32(h >> 8u) * (1.0 / 8388607.5) - 1.0;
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
    let p = norm * u.cell.xy;

    let base_f = floor(p + 0.5);
    let bx = i32(base_f.x);
    let by = i32(base_f.y);
    let frac = p - base_f;

    let rot_cos = u.cell.z;
    let rot_sin = u.cell.w;
    let jitter_half = u.c0.w;
    let seed_x = u.seeds.x;
    let seed_y = u.seeds.y;

    var d1_sq = 1e20;
    var d2_sq = 1e20;

    for (var dy = -2; dy <= 2; dy = dy + 1) {
        let cy = by + dy;
        let fy = f32(dy) - frac.y;
        for (var dx = -2; dx <= 2; dx = dx + 1) {
            let cx = bx + dx;
            let ox = hash2(cx, cy, seed_x) * jitter_half;
            let oy = hash2(cx, cy, seed_y) * jitter_half;
            let rx = ox * rot_cos - oy * rot_sin;
            let ry = ox * rot_sin + oy * rot_cos;
            let vx = (f32(dx) - frac.x) + rx;
            let vy = fy + ry;
            let d_sq = vx * vx + vy * vy;
            if d_sq < d1_sq {
                d2_sq = d1_sq;
                d1_sq = d_sq;
            } else if d_sq < d2_sq {
                d2_sq = d_sq;
            }
        }
    }

    let d1 = sqrt(d1_sq);
    let d2 = sqrt(d2_sq);
    let denom = d1 + d2;
    var v = select(1.0, (2.0 * d1) / denom, denom > 1e-12);
    if u.modes.z != 0u {
        v = 1.0 - v;
    }

    let tex_rgb = mix(u.c0.rgb, u.c1.rgb, v);

    let src_rgb = select(vec3<f32>(0.0), src_p.rgb / max(src_a, 1e-6), src_a > 1e-6);
    let res_rgb = combine_rgb(src_rgb, tex_rgb, u.modes.x);
    let out_a = select(src_a, 1.0, u.modes.y == 1u);
    let out_premul = vec4<f32>(res_rgb * out_a, out_a);

    textureStore(out, vec2<u32>(pixel), fx_stored(out_premul, u.origin.w));
}
