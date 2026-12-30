    // Near a crest the displacement can land within a few ulps of
    // the next sample. Evaluate the distance from the extremum with
    // 1 - cos(a) = 2 sin²(a/2) before the integer sample selection.
    let from_peak = (step & 1023) - 512;
    if abs(from_peak) <= 256 {
        let half_angle = f32(from_peak) * (TAU / 4096.);
        let s = sin(half_angle);
        let magnitude = 1. - 2. * s * s;
        return select(-magnitude, magnitude, (step & 1024) != 0);
    }
