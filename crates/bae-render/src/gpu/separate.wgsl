// Only sample rows from the requested field. At the two edges extend
// the last valid row of that field instead of mixing adjacent times.
fn pixel(in: Place) -> vec4<f32> {
    let p = vec2<i32>(floor(in.pos.xy));
    let size = vec2<i32>(i32(in.at & 0xffffu), i32(in.at >> 16u));
    if (p.y & 1) == parity || size.y < 2 {
        return textureLoad(t_in, p, 0);
    }
    let top = vec2<i32>(p.x, p.y - 1);
    let bottom = vec2<i32>(p.x, p.y + 1);
    if p.y == 0 { return textureLoad(t_in, bottom, 0); }
    if bottom.y >= size.y { return textureLoad(t_in, top, 0); }
    let a = textureLoad(t_in, top, 0);
    let b = textureLoad(t_in, bottom, 0);
    var result = (a + b) * 0.5;
    if fine {
        // Interpolate across the smallest gradient. Prefer the vertical
        // pair on ties; favour nearby rows over a distant accidental match.
        var best = dot(abs(a - b), vec4<f32>(1.0));
        for (var dx = -2; dx <= 2; dx++) {
            if dx == 0 || p.x < abs(dx) || p.x + abs(dx) >= size.x { continue; }
            let d = vec2<i32>(dx, 0);
            let above = textureLoad(t_in, top - d, 0);
            let below = textureLoad(t_in, bottom + d, 0);
            let score = dot(abs(above - below), vec4<f32>(1.0)) * (1.0 + 0.125 * f32(abs(dx)));
            if score < best {
                best = score;
                result = (above + below) * 0.5;
            }
        }
    }
    return result;
}
