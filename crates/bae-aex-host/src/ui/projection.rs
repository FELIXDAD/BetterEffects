//! Shared projective transforms for native overlays.

/// A point is a row before it, as everywhere in AE: `[x, y, 1]` times this is
/// `[x' w, y' w, w]`.
pub type Matrix = [[f64; 3]; 3];

/// Expand a six-component affine transform to a homogeneous matrix.
pub fn affine([a, b, c, d, e, f]: [f64; 6]) -> Matrix {
    [[a, b, 0.0], [c, d, 0.0], [e, f, 1.0]]
}

/// First `a`, then `b`.
pub fn then(a: &Matrix, b: &Matrix) -> Matrix {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum::<f64>()))
}

/// Map viewport positions back to the source, using identity for singular transforms.
pub fn inverse(m: &Matrix) -> Matrix {
    // The cofactors: rows and columns go round.
    let part = |i: usize, j: usize| {
        let at = |i: usize, j: usize| m[i % 3][j % 3];
        at(i + 1, j + 1) * at(i + 2, j + 2) - at(i + 1, j + 2) * at(i + 2, j + 1)
    };
    let det: f64 = (0..3).map(|j| m[0][j] * part(0, j)).sum();
    if det.abs() < 1e-12 {
        return affine([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    }
    std::array::from_fn(|i| std::array::from_fn(|j| part(j, i) / det))
}

/// Transform a point before division by its homogeneous coordinate.
pub fn times([x, y]: [f64; 2], m: &Matrix) -> [f64; 3] {
    [0, 1, 2].map(|i| x * m[0][i] + y * m[1][i] + m[2][i])
}

/// Where `m` puts the point `at`.
pub fn place(at: [f64; 2], m: &Matrix) -> [f64; 2] {
    let [x, y, w] = times(at, m);
    [x / w, y / w]
}
