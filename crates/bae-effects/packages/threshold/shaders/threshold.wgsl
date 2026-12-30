fn threshold_at(c: vec4<f32>, level: f32) -> vec4<f32> {
    var rgb = bae_unpremultiply(c).rgb;
    // Recover the source bytes before computing luma. A half-float
    // truncation can otherwise flip a pixel across the half-level boundary.
    if (frame.flags & (BAE_FRAME_INPUT_WHOLE8 | BAE_FRAME_FLOAT | BAE_FRAME_16_BPC)) == BAE_FRAME_INPUT_WHOLE8 {
        rgb = round(rgb * 255.) / 255.;
    }
    let luma = dot(rgb, vec3<f32>(0.299, 0.587, 0.114));
    return vec4f(vec3f(c.a * threshold_step(luma, level)), c.a);
}

fn threshold(c: vec4<f32>, px: BaePixel) -> vec4<f32> {
    return threshold_at(c, params.level);
}

fn threshold_legacy(c: vec4<f32>, px: BaePixel) -> vec4<f32> {
    return threshold_at(c, params.level / 255.0);
}
