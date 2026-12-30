// All four texels inside one eye need neither longitude wrap nor pole
// reflection. Keep the fractional part in eye space to avoid losing
// precision when the second eye has a large integer offset.
struct BlurTap {
    pixel: vec2i,
    weight: vec2f,
    inside: bool,
    edge: bool,
}
fn blur_tap(n: Neighborhood, offset: vec2f) -> BlurTap {
    let at = bilinear_at(n,offset);
    let rect = n.eye.rect;
    let p = rect.min + vec2i(floor(at.xy));
    let edge = any(p < rect.min) || any(p + 1 >= rect.max);
    return BlurTap(p,fract(at.xy),at.z != 0.0,edge);
}
// Each pass can bind only its own source texture.
fn blur_sample(n: Neighborhood, offset: vec2f) -> vec4f {
    let tap = blur_tap(n,offset);
    if !tap.inside { return vec4f(0.0); }
    if tap.edge { return nearby(n,offset); }
    let p = tap.pixel;
    let f = tap.weight;
    return mix(mix(texel(p),texel(p+vec2i(1,0)),f.x),
               mix(texel(p+vec2i(0,1)),texel(p+1),f.x),f.y);
}
fn blur_sample_a(n: Neighborhood, offset: vec2f) -> vec4f {
    let tap = blur_tap(n,offset);
    if !tap.inside { return vec4f(0.0); }
    if tap.edge { return nearby_a(n,offset); }
    let p = tap.pixel;
    let f = tap.weight;
    return mix(mix(bae_load_a(p),bae_load_a(p+vec2i(1,0)),f.x),
               mix(bae_load_a(p+vec2i(0,1)),bae_load_a(p+1),f.x),f.y);
}
fn blur_sample_b(n: Neighborhood, offset: vec2f) -> vec4f {
    let tap = blur_tap(n,offset);
    if !tap.inside { return vec4f(0.0); }
    if tap.edge { return nearby_b(n,offset); }
    let p = tap.pixel;
    let f = tap.weight;
    return mix(mix(bae_load_b(p),bae_load_b(p+vec2i(1,0)),f.x),
               mix(bae_load_b(p+vec2i(0,1)),bae_load_b(p+1),f.x),f.y);
}

// Three widening disk passes (cascade.wgsl), seam- and pole-aware.
@compute @workgroup_size(8,8)
fn vr_blur_fine(@builtin(global_invocation_id) id: vec3u) {
    let p = bae_target_pixel(id);
    if !bae_in_target(p) { return; }
    let n = neighborhood(p);
    let radius = cascade_radius(bae_scale(params.blurriness),0u);
    let count = cascade_fine_taps(radius);
    let jitter = disk_jitter(p);
    var sum = texel(p);
    var weights = 1.0;
    for (var i=0u; i<count; i++) {
        let tap = disk_offset(i,count,radius,jitter);
        let w = exp(-2.5*tap.z);
        sum += w*blur_sample(n,tap.xy);
        weights += w;
    }
    bae_store(p,sum/weights);
}
@compute @workgroup_size(8,8)
fn vr_blur_mid(@builtin(global_invocation_id) id: vec3u) {
    let p = bae_target_pixel(id);
    if !bae_in_target(p) { return; }
    let n = neighborhood(p);
    let radius = cascade_radius(bae_scale(params.blurriness),1u);
    let jitter = disk_jitter(p);
    var sum = bae_load_a(p);
    var weights = 1.0;
    for (var i=0u; i<CASCADE_TAPS; i++) {
        let tap = disk_offset(i,CASCADE_TAPS,radius,jitter);
        let w = exp(-2.5*tap.z);
        sum += w*blur_sample_a(n,tap.xy);
        weights += w;
    }
    bae_store(p,sum/weights);
}
@compute @workgroup_size(8,8)
fn vr_blur(@builtin(global_invocation_id) id: vec3u) {
    let p = bae_target_pixel(id);
    if !bae_in_target(p) { return; }
    let n = neighborhood(p);
    let radius = cascade_radius(bae_scale(params.blurriness),2u);
    let jitter = disk_jitter(p);
    var sum = bae_load_b(p);
    var weights = 1.0;
    for (var i=0u; i<CASCADE_TAPS; i++) {
        let tap = disk_offset(i,CASCADE_TAPS,radius,jitter);
        let w = exp(-2.5*tap.z);
        sum += w*blur_sample_b(n,tap.xy);
        weights += w;
    }
    bae_store(p,bae_depth_clamp(sum/weights));
}
