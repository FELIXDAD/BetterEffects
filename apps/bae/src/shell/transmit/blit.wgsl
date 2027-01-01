@group(0) @binding(0) var frame: texture_2d<f32>;
@group(0) @binding(1) var bilinear: sampler;
// Source and destination (0 sRGB, 1 linear, 2 P3), white, hardware sRGB encoding.
@group(0) @binding(2) var<uniform> settings: vec4<f32>;

struct Vertex {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs(@builtin(vertex_index) i: u32) -> Vertex {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return Vertex(vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0), uv);
}

@fragment
fn fs(v: Vertex) -> @location(0) vec4<f32> {
    let c = textureSample(frame, bilinear, v.uv);
    if (c.a <= 0.0) { return vec4<f32>(0.0, 0.0, 0.0, 1.0); }
    var rgb = c.rgb;
    if (settings.x != settings.y) {
        rgb /= c.a;
        if (settings.x == 0.0) { rgb = decode(rgb); }
        if (settings.x == 2.0) { rgb = from_p3(rgb); }
        if (settings.y == 0.0) { rgb = to_sdr(rgb); }
        if (settings.y == 2.0) { rgb = to_p3(rgb); }
        rgb *= c.a;
    }
    if (settings.w > 0.0) { rgb = decode(rgb); }
    return vec4<f32>(rgb * settings.z, 1.0);
}
