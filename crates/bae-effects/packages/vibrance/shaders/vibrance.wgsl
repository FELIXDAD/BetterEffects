// Both controls work in linear light. Vibrance changes the endpoints of
// the RGB interval, preserving the middle channel's position between them.
fn vibrance_range(rgb: vec3f, light: vec3f, amount: f32) -> vec3f {
    let high = max(light.r, max(light.g, light.b));
    let low = min(light.r, min(light.g, light.b));
    if high == low { return light; }

    let s = (high - low) / high;
    let z = s * (1. - s);
    // The value change vanishes at both ends of the saturation ramp.
    // Shadows reach the full curve at 1/16 of linear white.
    let shadow = max(0., 1. - 16. * high);
    let weight = 1. - shadow * shadow;
    let change = weight * z * (2. - z) * high * (1. - high);
    if amount < 0. {
        let v = high + amount * change;
        let scale = (1. + 0.25 * amount) * mix(1., 0.5 * s * (1. + s) * weight, -amount);
        return vec3f(v) - (high - light) * (scale * v / high);
    }

    let hi = max(rgb.r, max(rgb.g, rgb.b));
    let lo = min(rgb.r, min(rgb.g, rgb.b));
    let range = hi - lo;
    // The protected sector straddles red. Negative red-sector hues
    // are already on its near side. Blue maxima are outside the sector,
    // where the green-sector expression also gives zero protection.
    let hue = select(2. + (rgb.b - rgb.r) / range, (rgb.g - rgb.b) / range, hi == rgb.r);
    let skin = 1. - smoothstep(0.04, 0.16, abs(hue / 6. - 0.07));
    let strength = amount * (1. - skin * (1. - amount) * (1. - s * s));
    let v = high + 0.25 * strength * change;
    // Keep the existing approximation of the lower endpoint for boosts.
    let distance = range / hi;
    let floor_rgb = lo * (1. - 0.8 * amount * (1. - 0.09 * skin) * distance * distance);
    let base = select(bae_srgb_to_linear(floor_rgb), floor_rgb, (frame.flags & BAE_FRAME_LINEAR) != 0u);
    return vec3f(base) + (light - low) * ((v - base) / (high - low));
}

fn vibrance(c: vec4f, px: BaePixel) -> vec4f {
    let straight = saturate(bae_input_straight(c));
    if params.vibrance == 0. && params.saturation == 0. {
        return bae_premultiply(straight);
    }
    // Saturated inputs are nonnegative. Evaluate the sRGB transfer in
    // parallel across RGB without a sign check or a branch per channel.
    let linear = (frame.flags & BAE_FRAME_LINEAR) != 0u;
    var light = straight.rgb;
    if !linear {
        light = select(pow((light + 0.055) / 1.055, vec3f(2.4)),
                       light / 12.92, light <= vec3f(0.04045));
    }
    if params.vibrance != 0. {
        light = vibrance_range(straight.rgb, light, 0.01 * params.vibrance);
    }
    if params.saturation != 0. {
        // Y from the ROMM RGB primaries and D50 white (utility/profiles.rs).
        let gray = dot(light, vec3f(0.28807113, 0.71184322, 0.00008565));
        light = saturate(vec3f(gray) + (light - gray) * (1. + 0.01 * params.saturation));
    }
    if !linear {
        light = select(1.055 * pow(light, vec3f(1. / 2.4)) - 0.055,
                       light * 12.92, light <= vec3f(0.0031308));
    }
    return bae_premultiply(vec4f(light, straight.a));
}
