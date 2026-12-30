fn unmult(c: vec4f, px: BaePixel) -> vec4f {
    let src = bae_input_straight(c);
    let white = params.background_color == 2u;
    // The saved level is the actual matte colour (one for a white
    // background). Measure departure from it in the selected direction.
    let level = params.black_level;
    let signal = select(src.rgb - level, level - src.rgb, white);
    let peak = max(signal.r, max(signal.g, signal.b));
    let coverage = saturate(peak / max(params.softness, 0.00001));
    var rgb = src.rgb;
    if params.remove_color_matting != 0u {
        rgb = (src.rgb - level * (1.0 - coverage)) / max(coverage, 0.00001);
    }
    if params.clip_hdr_result != 0u { rgb = saturate(rgb); }
    return bae_premultiply(vec4f(rgb, src.a * coverage));
}
