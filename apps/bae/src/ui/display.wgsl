// Straight RGB in linear BT.709 between the viewer and the window.
// SDR is encoded sRGB. Extended windows are linear scRGB or encoded Display P3.
fn decode(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}

fn encode(c: vec3<f32>) -> vec3<f32> {
    let a = abs(c);
    return sign(c) * select(1.055 * pow(a, vec3<f32>(1.0 / 2.4)) - 0.055, a * 12.92, a <= vec3<f32>(0.0031308));
}

fn from_p3(e: vec3<f32>) -> vec3<f32> {
    let matrix = mat3x3<f32>(
        vec3<f32>(1.2249, -0.0420, -0.0197),
        vec3<f32>(-0.2247, 1.0419, -0.0786),
        vec3<f32>(0.0, 0.0, 1.0979),
    );
    return matrix * decode(clamp(e, vec3<f32>(0.0), vec3<f32>(8.0)));
}

fn to_p3(linear: vec3<f32>) -> vec3<f32> {
    let matrix = mat3x3<f32>(
        vec3<f32>(0.8225, 0.0332, 0.0171),
        vec3<f32>(0.1774, 0.9669, 0.0724),
        vec3<f32>(0.0, 0.0, 0.9108),
    );
    return encode(matrix * linear);
}

fn to_sdr(linear: vec3<f32>) -> vec3<f32> {
    return encode(clamp(linear, vec3<f32>(0.0), vec3<f32>(1.0)));
}
