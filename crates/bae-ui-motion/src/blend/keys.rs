//! Modal grab / rotate / scale, including axis locks. Shared with the unit test.

/// `dx` / `dy` are pointer movement in points since the modal started.
pub fn apply_delta(attr: &str, base: [f64; 3], dx: f64, dy: f64, axis: Option<usize>) -> [f64; 3] {
    let by = dx - dy;
    let mut value = base;
    match attr {
        "transform:position" => {
            if let Some(axis) = axis {
                value[axis] += by;
            } else {
                value[0] += dx;
                value[1] += dy;
            }
        }
        "transform:scale" => {
            let factor = (1.0 + by / 180.0).max(0.001);
            for (n, v) in value.iter_mut().enumerate() {
                if axis.is_none_or(|a| n == a) {
                    *v *= factor;
                }
            }
        }
        _ => value[axis.unwrap_or(2)] += by * 0.5,
    }
    value
}

/// A typed number replaces the pointer delta. Position and rotation add it on
/// the locked axis (X, or Z for rotation, when none is locked). Scale multiplies.
pub fn apply_typed(
    attr: &str,
    base: [f64; 3],
    axis: Option<usize>,
    typed: &str,
) -> Option<[f64; 3]> {
    let n: f64 = typed.parse().ok()?;
    let mut value = base;
    match attr {
        "transform:position" => {
            let axis = axis.unwrap_or(0);
            value[axis] = base[axis] + n;
        }
        "transform:scale" => {
            let factor = n.max(0.001);
            for (i, v) in value.iter_mut().enumerate() {
                if axis.is_none_or(|a| i == a) {
                    *v = base[i] * factor;
                }
            }
        }
        _ => {
            let axis = axis.unwrap_or(2);
            value[axis] = base[axis] + n;
        }
    }
    Some(value)
}
