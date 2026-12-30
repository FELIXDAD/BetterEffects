// Clean-room single-pass color adjustment shader for Sapphire `S_HueSatBright`
// (`bae.effects/s-huesatbright`).
//
// Per-pixel pipeline in straight RGB (alpha preserved; alpha == 0 outputs 0):
//   1. Hexcone (HSV) hue rotation by `Hue Shift` turns (preserving min/max
//      even on HDR > 1.0 and negative inputs).
//   2. Optional `Preserve Luma`: scales rotated RGB by
//      `luma(max(rgb_in, 0)) / luma(max(rgb_rot, 0))` using the exact luma
//      weights `[5/16, 8/16, 3/16] = [0.3125, 0.5, 0.1875]`.
//   3. `Saturation`: linear chroma scale around unclamped luma
//      `L + (rgb - L) * sat` (supports negative saturation / chroma inversion).
//   4. `Brightness`, `Scale Colors`, and `Offset Darks` affine tone map:
//      `offset + rgb * (brightness * scale_colors - offset)`.
//   5. Re-premultiply by input alpha and apply `fx_stored` (32f retains full
//      HDR / negative range; 8/16 bpc clamp and quantize to whole levels).

struct HueSatBrightUniform {
    // Output ROI: x0, y0, width, height (render texels).
    dst: vec4<i32>,
    // Input image rect: x0, y0, width, height (render texels).
    src: vec4<i32>,
    // Input texture origin (xy); input alpha mode (0 premul, 1 straight, 2 opaque) (z);
    // output Store mode (0 Cut, 1 All/32f, 2 Whole8, 3 Whole16) (w).
    origin: vec4<u32>,
    // preserve_luma (0/1) (x), has_hue_shift (0/1) (y), pad (zw).
    flags: vec4<u32>,
    // hue_shift_turns (x), saturation (y), offset_darks (z), pad (w).
    params: vec4<f32>,
    // gain = brightness * scale_colors - offset_darks (rgb), pad (w).
    gain: vec4<f32>,
}

const LUMA_W: vec3<f32> = vec3<f32>(0.3125, 0.5, 0.1875);

@group(0) @binding(0) var<uniform> u: HueSatBrightUniform;
@group(0) @binding(1) var picture: texture_2d<f32>;
@group(0) @binding(2) var out: texture_storage_2d<WORKING_FORMAT, write>;

// Loads straight RGB in .rgb and saturated alpha in .a; returns 0 outside src or at alpha <= 0.
fn load_straight(q: vec2<i32>) -> vec4<f32> {
    if q.x < 0 || q.y < 0 || q.x >= u.src.z || q.y >= u.src.w {
        return vec4<f32>(0.0);
    }
    let c = textureLoad(picture, vec2<u32>(q) + u.origin.xy, 0);
    if u.origin.z == 2u {
        return vec4<f32>(c.rgb, 1.0);
    }
    let a = saturate(c.a);
    if a <= 0.0 {
        return vec4<f32>(0.0);
    }
    if u.origin.z == 1u {
        return vec4<f32>(c.rgb, a);
    }
    return vec4<f32>(c.rgb / a, a);
}

fn shift_hue(rgb: vec3<f32>, turns: f32) -> vec3<f32> {
    let mx = max(rgb.r, max(rgb.g, rgb.b));
    let mn = min(rgb.r, min(rgb.g, rgb.b));
    let d = mx - mn;
    if d <= 1e-12 {
        return rgb;
    }
    var h: f32;
    if mx == rgb.r {
        h = (rgb.g - rgb.b) / d;
        if h < 0.0 {
            h = h + 6.0;
        }
    } else if mx == rgb.g {
        h = (rgb.b - rgb.r) / d + 2.0;
    } else {
        h = (rgb.r - rgb.g) / d + 4.0;
    }
    let h_shifted = h + turns * 6.0;
    var h_wrap = h_shifted - 6.0 * floor(h_shifted / 6.0);
    if h_wrap >= 6.0 || h_wrap < 0.0 {
        h_wrap = 0.0;
    }
    let seg = i32(floor(h_wrap));
    let f = h_wrap - f32(seg);
    let up = mn + f * d;
    let dn = mx - f * d;
    switch seg {
        case 0: { return vec3<f32>(mx, up, mn); }
        case 1: { return vec3<f32>(dn, mx, mn); }
        case 2: { return vec3<f32>(mn, mx, up); }
        case 3: { return vec3<f32>(mn, dn, mx); }
        case 4: { return vec3<f32>(up, mn, mx); }
        default: { return vec3<f32>(mx, mn, dn); }
    }
}

@compute @workgroup_size(16, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let pixel = vec2<i32>(id.xy);
    if any(pixel >= u.dst.zw) {
        return;
    }
    let layer_px = u.dst.xy + pixel;
    let s = load_straight(layer_px - u.src.xy);
    if s.a <= 0.0 {
        textureStore(out, vec2<u32>(pixel), vec4<f32>(0.0));
        return;
    }

    var rgb = s.rgb;
    if u.flags.y != 0u {
        let l0 = dot(max(rgb, vec3<f32>(0.0)), LUMA_W);
        rgb = shift_hue(rgb, u.params.x);
        if u.flags.x != 0u {
            let l1 = dot(max(rgb, vec3<f32>(0.0)), LUMA_W);
            if l1 > 1e-7 {
                rgb = rgb * (l0 / l1);
            }
        }
    }

    let l2 = dot(rgb, LUMA_W);
    rgb = vec3<f32>(l2) + (rgb - vec3<f32>(l2)) * u.params.y;
    rgb = vec3<f32>(u.params.z) + rgb * u.gain.rgb;

    let out_premul = vec4<f32>(rgb * s.a, s.a);
    textureStore(out, vec2<u32>(pixel), fx_stored(out_premul, u.origin.w));
}
