// What the blurs of Premiere's that `blur.wgsl` has nothing for need: a picture that goes on
// mirrored, with its colours apart, or as light; and a blur along any line, in two steps: the
// average of a short piece, then a few of those pieces. Places are pixels.

struct Lines {
    // x0, y0, width, height.
    dst: vec4<i32>,
    src: vec4<i32>,
    // Where the first pixel is in its texture (xy).
    origin: vec4<u32>,
    // Its alpha: 0 premultiplied, 1 straight, 2 opaque (x); how the result is written (`Store`,
    // y); what is beyond the layer: 0 mirrored, 1 its edge, 2 nothing (z); bit 0: what is written
    // is light, bit 1: numbers from light (w).
    modes: vec4<u32>,
    // x0, y0, width, height.
    layer: vec4<f32>,
    // One step (xy), how many to each side (z), of how many the shape is wide (w).
    line: vec4<f32>,
    // How far red, green and blue are from where they were (xyz); the shape: 0 as much of all,
    // 1 four boxes over each other, 2 a Gaussian (w).
    apart: vec4<f32>,
    // How far from each edge it is let down there, sideways and up (xy).
    ends: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: Lines;
@group(0) @binding(1) var tex: texture_2d<f32>;
@group(0) @binding(2) var out: texture_storage_2d<WORKING_FORMAT, write>;

const VIDEO: f32 = 2.4;

fn light(c: vec4<f32>) -> vec4<f32> {
    if c.a <= 0.0 { return vec4(0.0); }
    return vec4(pow(max(c.rgb / c.a, vec3(0.0)), vec3(VIDEO)) * c.a, c.a);
}

fn numbers(c: vec4<f32>) -> vec4<f32> {
    if c.a <= 0.0 { return vec4(0.0); }
    return vec4(pow(max(c.rgb / c.a, vec3(0.0)), vec3(1.0 / VIDEO)) * c.a, c.a);
}

fn at(p: vec2<i32>) -> vec4<f32> {
    let corner = vec2<i32>(u.layer.xy);
    let size = vec2<i32>(u.layer.zw);
    var q = p - corner;
    if u.modes.z == 2u {
        if any(q < vec2(0)) || any(q >= size) { return vec4(0.0); }
    } else if u.modes.z == 1u {
        q = clamp(q, vec2(0), size - 1);
    } else {
        let twice = 2 * size;
        q = ((q % twice) + twice) % twice;
        q = min(q, twice - 1 - q);
    }
    let r = q + corner - u.src.xy;
    if any(r < vec2(0)) || any(r >= u.src.zw) { return vec4(0.0); }
    let c = textureLoad(tex, vec2<u32>(r) + u.origin.xy, 0);
    if u.modes.x == 2u { return vec4(c.rgb, 1.0); }
    if u.modes.x == 1u { return vec4(c.rgb * c.a, c.a); }
    return c;
}

fn between(p: vec2<f32>) -> vec4<f32> {
    let q = p - 0.5;
    let first = floor(q + 1e-4);
    let part = max(q - first, vec2(0.0));
    let i = vec2<i32>(first);
    var above = at(i);
    if part.x > 1e-3 { above = mix(above, at(i + vec2(1, 0)), part.x); }
    if part.y <= 1e-3 { return above; }
    var below = at(i + vec2(0, 1));
    if part.x > 1e-3 { below = mix(below, at(i + vec2(1, 1)), part.x); }
    return mix(above, below, part.y);
}

// How much something `x` steps away matters.
fn weight(x: f32) -> f32 {
    if u.apart.w == 1.0 {
        let t = abs(x) / u.line.w;
        if t >= 2.0 { return 0.0; }
        if t >= 1.0 { return pow(2.0 - t, 3.0) / 6.0; }
        return 2.0 / 3.0 - t * t + 0.5 * t * t * t;
    }
    if u.apart.w == 2.0 { return exp(-0.5 * x * x / (u.line.w * u.line.w)); }
    return 1.0;
}

@compute @workgroup_size(8, 8)
fn placed(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(vec2<i32>(id.xy) >= u.dst.zw) { return; }
    let p = vec2<f32>(vec2<i32>(id.xy) + u.dst.xy) + 0.5;
    var c = between(p);
    if any(u.apart.xyz != vec3(0.0)) {
        let r = between(p - vec2(u.apart.x, 0.0));
        let g = between(p - vec2(u.apart.y, 0.0));
        let b = between(p - vec2(u.apart.z, 0.0));
        c = vec4(r.r, g.g, b.b, max(r.a, max(g.a, b.a)));
    }
    if (u.modes.w & 1u) != 0u { c = light(c); }
    textureStore(out, id.xy, c);
}

@compute @workgroup_size(8, 8)
fn along(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(vec2<i32>(id.xy) >= u.dst.zw) { return; }
    let whole = vec2<i32>(id.xy) + u.dst.xy;
    let p = vec2<f32>(whole) + 0.5;
    var c = vec4(0.0);
    var sum = 0.0;
    // (An even number has none in the middle.)
    let from_ = -u.line.z;
    let count = i32(round(2.0 * u.line.z)) + 1;
    for (var i = 0; i < count; i++) {
        let x = from_ + f32(i);
        let w = weight(x);
        if w <= 0.0 { continue; }
        c += between(p + x * u.line.xy) * w;
        sum += w;
    }
    c /= max(sum, 1e-6);
    if (u.modes.w & 2u) != 0u {
        c = numbers(c);
        let q = p - u.layer.xy;
        let far = min(q, u.layer.zw - q);
        if u.ends.x > 0.0 { c *= 1.0 - 0.61 * exp(-max(far.x, 0.0) / u.ends.x); }
        if u.ends.y > 0.0 { c *= 1.0 - 0.61 * exp(-max(far.y, 0.0) / u.ends.y); }
        c = fx_stored(c, u.modes.y);
    }
    textureStore(out, id.xy, c);
}
