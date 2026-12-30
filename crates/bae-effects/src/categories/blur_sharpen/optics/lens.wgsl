// The steps of Camera Lens Blur around the iris (iris.wgsl).
fn light(c: vec4f) -> vec3f {
    var rgb = c.rgb;
    if enabled(22) { rgb = sign(rgb) * pow(abs(rgb), vec3f(2.2)); }
    let luma = fx_luma(rgb);
    let gain = max(0., luma - value(18)) * value(17) * 0.05;
    return (rgb + gain * mix(vec3f(1.), rgb / max(luma, 0.001), value(19) * 0.01)) * c.a;
}
fn finish(c: vec4f) -> vec4f {
    var rgb = c.rgb / max(c.a, 1e-6);
    if enabled(22) { rgb = sign(rgb) * pow(abs(rgb), vec3f(1./2.2)); }
    return output(rgb, c.a);
}
// How far out of focus a pixel is, of the farthest that Blur Focal Distance leaves: 0 to 1.
fn distance_at(p: vec2f) -> f32 {
    let layer_size = vec2f(u.layer.zw - u.layer.xy);
    let size = vec2f(u.images[1].size) / u.images[1].scale;
    let xy = p - vec2f(u.layer.xy);
    let uv = select(xy - 0.5 * (layer_size - size), xy * size / max(layer_size, vec2f(1.)), value(12) == 2.);
    let map = aux_a(u.images[1].origin + uv);
    var depth = fx_luma(map.rgb);
    if value(11) > 1. { depth = map[u32(value(11)) - 2u]; }
    let far = abs(saturate(depth) - value(13)) / max(value(13), 1. - value(13));
    return select(far, 1. - far, enabled(14));
}
fn aperture_offset(v: vec2f) -> vec2f {
    let a = radians(value(6));
    let point = v * vec2f(value(5), 1.) * (value(1) * u.scale);
    return vec2f(cos(a)*point.x - sin(a)*point.y, sin(a)*point.x + cos(a)*point.y);
}
fn border(p: vec2f) -> vec2f {
    if enabled(21) { return clamp(p, vec2f(u.layer.xy) + 0.5, vec2f(u.layer.zw) - 0.5); }
    return p;
}
fn packed(p: vec2f) -> vec4f { return fx_bilinear(input_tex, u.images[0], border(p), false); }
fn axis(id: u32) -> vec2f {
    let angle = 0.5235988 + f32(id) * 2.0943951;
    return aperture_offset(vec2f(cos(angle), sin(angle)));
}
fn rhombi(p: vec2f, first: bool) -> vec4f {
    let along = axis(u.index);
    let b = axis(1u);
    let c = axis(2u);
    // One sample per pixel of line length (the planner keeps it within 256).
    let count = clamp(i32(ceil(value(1)*u.scale*max(value(5),1.))), 2, 256);
    var sum = vec4f(0.);
    var norm = 0.;
    for (var i=0; i<count; i++) {
        let t = (f32(i)+0.5)/f32(count);
        let w = 1. + 0.125*t*t*value(7)*0.01;
        if first {
            sum += packed(p + along*t)*w;
        } else {
            sum += w * (fx_bilinear(map_a,u.images[1],p+b*t,false)
                + fx_bilinear(map_a,u.images[1],p+c*t,false)
                + fx_bilinear(map_b,u.images[2],p+c*t,false))/3.;
        }
        norm += w;
    }
    return sum/norm;
}
fn evaluate(p: vec2f) -> vec4f {
    switch u.stage {
        case 0u: { let c = src(p); return vec4f(light(c), c.a); }
        case 1u: { return vec4f(distance_at(p), 0., 0., 1.); }
        case 3u: { return rhombi(p, true); }
        case 4u: { return finish(rhombi(p, false)); }
        default: { return fx_bilinear(map_a, u.images[1], p, false); }
    }
}
