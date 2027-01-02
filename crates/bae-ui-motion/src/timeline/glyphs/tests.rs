use super::*;

#[test]
fn classic_marks_at_both_display_scales() {
    let gray = Color32::from_gray(176);
    let dim = Color32::from_gray(106);
    let blue = color::ACCENT;
    for scale in [1, 2] {
        let n = 15 * scale;
        let image = atlas(n, gray, dim, blue);
        for (col, shape) in SHAPES.into_iter().enumerate() {
            for row in 0..4 {
                let pixel = |x, y| image[(col * n + x, row * n + y)];
                let face = if row % 2 == 1 { gray } else { dim };
                assert_eq!(pixel(n / 2, n / 2), face);
                let size = match (shape, row >= 2) {
                    (Profile::Dot, true) => {
                        if scale == 1 {
                            13
                        } else {
                            24
                        }
                    }
                    (Profile::Dot, false) => 5 * scale,
                    (_, true) => 15 * scale,
                    (_, false) => 9 * scale,
                };
                let inset = (n - size) / 2;
                let occupied = |i| (0..n).any(|j| pixel(i, j).a() > 0);
                assert_eq!((0..n).filter(|i| occupied(*i)).count(), size);
                assert_eq!((0..n).find(|i| occupied(*i)), Some(inset));
                for i in 0..n {
                    assert_eq!((0..n).any(|j| pixel(j, i).a() > 0), occupied(i));
                }
                if row >= 2 {
                    let top = pixel(n / 2, inset);
                    assert!(top.b() > top.r(), "blue contour");
                }
            }
        }
    }
}
