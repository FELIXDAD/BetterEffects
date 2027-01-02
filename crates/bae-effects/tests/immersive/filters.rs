use crate::common::*;
use bae_model::Value;
use bae_render::IRect;

#[test]
fn blur_and_glow_cross_the_seam_without_leaking_to_the_other_eye() {
    let Some(gpu) = context() else { return };
    let rect = IRect::from_size(64, 64);
    let input = Pixels::new(rect, |x, y| {
        let v = if x < 4 && y < 32 { 1.0 } else { 0.0 };
        [v, v, v, 1.0]
    });
    for (name, params) in [
        (
            "Mettle SkyBox Blur",
            vec![(3, Value::Int(2)), (2, Value::Float(7.))],
        ),
        (
            "Mettle SkyBox Glow",
            vec![(8, Value::Int(2)), (3, Value::Float(7.))],
        ),
    ] {
        let out = run(&gpu, F32, builtin(name), params, &input, rect, 1.);
        assert!(out.get(63, 16)[0] > 0.05, "{name}");
        assert_eq!(out.get(63, 48)[0], 0.0, "{name}");
    }
}

#[test]
fn vr_blur_keeps_odd_eyes_separate_at_poles_and_partial_views() {
    let Some(gpu) = context() else { return };
    for (layout, w, h, horizontal, vertical) in [
        (2, 99, 103, 360., 180.),
        (3, 199, 51, 360., 180.),
        (3, 199, 51, 170., 95.),
    ] {
        let rect = IRect::from_size(w, h);
        let right = |x: i32, y: i32| match layout {
            2 => y >= h as i32 / 2,
            _ => x >= w as i32 / 2,
        };
        let input = Pixels::new(rect, |x, y| {
            let a = ((x * 17 + y * 23) % 31) as f32 / 30.;
            let mut c = [0., 0., a * ((x + y) % 5) as f32, a];
            c[usize::from(right(x, y))] = a;
            c
        });
        let result = run(
            &gpu,
            F32,
            builtin("Mettle SkyBox Blur"),
            vec![
                (2, Value::Float(16.)),
                (3, Value::Int(layout)),
                (5, Value::Float(horizontal)),
                (6, Value::Float(vertical)),
            ],
            &input,
            rect,
            1.,
        );
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                let c = result.get(x, y);
                assert_eq!(c[usize::from(!right(x, y))], 0.);
                assert_eq!(c[usize::from(right(x, y))], c[3]);
                assert!(c[3] > 0.);
            }
        }
    }
}

#[test]
fn vr_glow_skips_only_dark_tiles_even_next_to_translucent_highlights() {
    let Some(gpu) = context() else { return };
    let rect = IRect::from_size(321, 161);
    let input = Pixels::new(rect, |x, y| {
        let a = [0., 0.25, 0.5, 1.][((x + y) % 4) as usize];
        let bright = (x - 154).abs() <= 2 && (y - 79).abs() <= 2 || x < 3 || y < 3;
        let v = a * if bright { 0.75 } else { 0.575 };
        [v, v, v, a]
    });
    let render = |float| {
        run_depth(
            &gpu,
            F16,
            builtin("Mettle SkyBox Glow"),
            vec![(2, Value::Float(0.6)), (3, Value::Float(30.))],
            &input,
            rect,
            1.,
            float,
        )
    };
    // Float mode integrates every tap. Use the same half storage in both
    // renders and apply the non-HDR output clamp to the reference.
    let reference = render(true);
    let result = render(false);
    assert!(result.get(160, 80)[3] > 0.);
    for (got, expected) in result.data.iter().zip(reference.data) {
        let a = expected[3];
        assert_eq!(*got, expected.map(|v| v.min(a)));
    }
}

/// #619: a small highlight under a wide radius spreads into a smooth falloff,
/// not a scatter of copies at the taps (sparse wide taps used to miss it).
#[test]
fn wide_blur_and_glow_spread_a_small_highlight_smoothly() {
    let Some(gpu) = context() else { return };
    let rect = IRect::from_size(256, 128);
    let input = Pixels::new(rect, |x, y| {
        let v = if (125..131).contains(&x) && (61..67).contains(&y) {
            1.0
        } else {
            0.0
        };
        [v, v, v, 1.0]
    });
    for (name, params) in [
        ("Mettle SkyBox Blur", vec![(2, Value::Float(60.))]),
        (
            "Mettle SkyBox Glow",
            vec![(3, Value::Float(60.)), (4, Value::Float(20.))],
        ),
    ] {
        let out = run(&gpu, F32, builtin(name), params, &input, rect, 1.);
        let ring: Vec<f32> = (0..32)
            .map(|i| {
                let a = i as f32 / 32. * std::f32::consts::TAU;
                let (x, y) = (128. + 20. * a.cos(), 64. + 20. * a.sin());
                out.get(x as i32, y as i32)[0]
            })
            .collect();
        let (lo, hi) = ring
            .iter()
            .fold((f32::MAX, 0f32), |(l, h), v| (l.min(*v), h.max(*v)));
        assert!(lo > 0. && lo > 0.5 * hi, "{name}: {ring:?}");
    }
}

#[test]
fn denoise_removes_impulses_and_sharpen_increases_edge_contrast() {
    let Some(gpu) = context() else { return };
    let rect = IRect::from_size(64, 32);
    let input = Pixels::new(rect, |x, y| {
        let v = if (x, y) == (16, 16) {
            1.0
        } else if x < 32 {
            0.25
        } else {
            0.75
        };
        [v, v, v, 1.0]
    });
    let clean = run(
        &gpu,
        F32,
        builtin("Mettle SkyBox Denoise"),
        vec![(2, Value::Int(2)), (3, Value::Float(1.))],
        &input,
        rect,
        1.,
    );
    assert!((clean.get(16, 16)[0] - 0.25).abs() < 0.01);
    assert!((clean.get(31, 16)[0] - 0.25).abs() < 0.01);
    let sharp = run(
        &gpu,
        F32,
        builtin("Mettle SkyBox Sharpen"),
        vec![(2, Value::Float(50.))],
        &input,
        rect,
        1.,
    );
    assert!(sharp.get(31, 16)[0] < 0.24 && sharp.get(32, 16)[0] > 0.76);
}
