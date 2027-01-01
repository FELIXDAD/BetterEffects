fn highlight(c: vec4f) -> vec4f {
    let straight = bae_unpremultiply(c);
    let luma = bae_luma(straight);
    let gate = smoothstep(params.luma_threshold-0.02,params.luma_threshold+0.02,luma);
    return c*gate;
}
// Skip the fine pass on dark tiles. A bilinear sample of premultiplied
// colors has a straight luma between the contributing straight lumas.
// Check every texel the 16 x 16 tile could reach, including the center.
var<workgroup> may_glow: atomic<u32>;

fn dark_tile(start: vec2i, local: vec2i, radius: f32) -> bool {
    if all(local == vec2i(0)) { atomicStore(&may_glow, 0u); }
    workgroupBarrier();

    let eye = vr_eye(vec2f(start) + 0.5);
    let span = rect_size(eye.rect);
    // A great circle step of length r changes latitude by at most r.
    // Longitude is stretched by at most 1/cos(furthest latitude).
    let pitch = eye.fov.y / span.y;
    let mid = vec2f(start - eye.rect.min) + 8.0 - 0.5 * span;
    let latitude = (abs(mid.y) + 8.0 + radius) * pitch;
    let dx = radius * pitch * span.x / (eye.fov.x * max(cos(latitude), 0.01));
    // Include bilinear support and angular roundoff, even on large frames.
    let pad = vec2i(min(span, ceil(vec2f(dx, radius) + 1.0 + span * (0.002 / eye.fov))));
    let lo = start - pad;
    let hi = start + 16 + pad;
    let limit = params.luma_threshold - 0.02 - 64.0 * 0.00000011920928955;
    // Keep the full integration around both poles, at a seam, in HDR
    // and when a patch would require more reads than the disk taps.
    let can_check = (frame.flags & BAE_FRAME_FLOAT) == 0u && limit > 0.0 &&
        latitude < 0.5 * PI - 0.02 && all(lo >= eye.rect.min) && all(hi <= eye.rect.max) &&
        (hi.x - lo.x) * (hi.y - lo.y) < 256 * 4 * i32(cascade_fine_taps(radius));
    if can_check {
        for (var y = lo.y + local.y; y < hi.y; y += 16) {
            for (var x = lo.x + local.x; x < hi.x; x += 16) {
                let c = texel(vec2i(x,y));
                if any(c.rgb < vec3f(0.0)) || c.a < 0.0 || bae_luma(c) > limit * c.a {
                    atomicStore(&may_glow, 1u);
                    break;
                }
            }
        }
    }
    workgroupBarrier();
    return can_check && atomicLoad(&may_glow) == 0u;
}

// The highlights spread by three widening disk passes (cascade.wgsl).
@compute @workgroup_size(16,16)
fn vr_glow_fine(@builtin(global_invocation_id) id: vec3u, @builtin(local_invocation_id) lid: vec3u) {
    let p = bae_target_pixel(id);
    let radius = cascade_radius(bae_scale(params.glow_radius),0u);
    let dark = dark_tile(p - vec2i(lid.xy), vec2i(lid.xy), radius);
    if !bae_in_target(p) { return; }
    if dark {
        bae_store(p,vec4f(0.0));
        return;
    }
    let n = neighborhood(p);
    let count = cascade_fine_taps(radius);
    let jitter = disk_jitter(p);
    var bloom = highlight(texel(p));
    var weights = 1.0;
    for (var i=0u; i<count; i++) {
        let tap = disk_offset(i,count,radius,jitter);
        let w = exp(-3.0*tap.z);
        bloom += w*highlight(blur_sample(n,tap.xy));
        weights += w;
    }
    bae_store(p,bloom/weights);
}
@compute @workgroup_size(8,8)
fn vr_glow_mid(@builtin(global_invocation_id) id: vec3u) {
    let p = bae_target_pixel(id);
    if !bae_in_target(p) { return; }
    let n = neighborhood(p);
    let radius = cascade_radius(bae_scale(params.glow_radius),1u);
    let jitter = disk_jitter(p);
    var bloom = bae_load_a(p);
    var weights = 1.0;
    for (var i=0u; i<CASCADE_TAPS; i++) {
        let tap = disk_offset(i,CASCADE_TAPS,radius,jitter);
        let w = exp(-3.0*tap.z);
        bloom += w*blur_sample_a(n,tap.xy);
        weights += w;
    }
    bae_store(p,bloom/weights);
}
@compute @workgroup_size(8,8)
fn vr_glow(@builtin(global_invocation_id) id: vec3u) {
    let p = bae_target_pixel(id);
    if !bae_in_target(p) { return; }
    let n = neighborhood(p);
    let center = texel(p);
    let radius = cascade_radius(bae_scale(params.glow_radius),2u);
    let jitter = disk_jitter(p);
    var bloom = bae_load_b(p);
    var weights = 1.0;
    for (var i=0u; i<CASCADE_TAPS; i++) {
        let tap = disk_offset(i,CASCADE_TAPS,radius,jitter);
        let w = exp(-3.0*tap.z);
        bloom += w*blur_sample_b(n,tap.xy);
        weights += w;
    }
    bloom *= params.glow_brightness/weights;
    var rgb = mix(vec3f(bae_luma(bloom)),bloom.rgb,params.glow_saturation);
    if params.use_tint_color != 0u { rgb = params.tint_color.rgb*bae_luma(bloom); }
    bae_store(p,bae_depth_clamp(vec4f(center.rgb+rgb,center.a+(1.0-center.a)*saturate(bloom.a))));
}
