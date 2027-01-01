//! Temporary same-driver before/after comparison. No golden pixels are shipped.
mod common;
use bae_model::Value;
use bae_render::IRect;
use common::*;
use std::io::Write;

#[test]
fn dump_cases() {
    let gpu = context().expect("GPU required");
    println!("{:?}", gpu.adapter_info());
    let dir = std::path::PathBuf::from(std::env::var_os("PIXEL_OUT").unwrap());
    std::fs::create_dir(&dir).unwrap();
    let r = IRect::new(-7, -13, 268, 132);
    let save = |label: String, image: Pixels| {
        eprintln!("saved {label}");
        let mut f = std::io::BufWriter::new(std::fs::File::create(dir.join(label)).unwrap());
        for v in image.data.into_iter().flatten() {
            assert!(v.is_finite());
            f.write_all(&v.to_le_bytes()).unwrap();
        }
        f.flush().unwrap();
    };
    for (name, fmt) in [("half", F16), ("float", F32)] {
        for kind in 0..4 {
            let input = Pixels::new(r, |x, y| {
                let v = (7 * x - y).rem_euclid(331) as f32 / 333.;
                let a = if kind == 0 {
                    1.
                } else {
                    (x + y).rem_euclid(31) as f32 / 30.
                };
                let tint = kind == 3 || (kind == 2 && x == 122 && y == 22);
                [a * v, if tint { a * 0.3 } else { a * v }, a * v, a]
            });
            for (k, (size, repeat, dims)) in [
                (2., false, 1),
                (12.125, true, 1),
                (15.25, false, 2),
                (9., false, 3),
                (55., true, 1),
            ]
            .into_iter()
            .enumerate()
            {
                let got = run_depth(
                    &gpu,
                    fmt,
                    builtin("ADBE Gaussian Blur 2"),
                    vec![
                        (1, Value::Float(size)),
                        (2, Value::Int(dims)),
                        (3, Value::Bool(repeat)),
                    ],
                    &input,
                    r,
                    1.,
                    fmt == F32,
                );
                save(format!("{name}-blur-{kind}-{k}"), got);
            }
        }
        let input = test_image(r);
        for (k, (size, detail, mode, cycle, quality, z)) in [
            (100., 1., 1, false, 1, 0.),
            (4., 1., 5, false, 1, -32.5),
            (7.5, 1., 1, false, 1, 81.57),
            (24., 1., 1, true, 1, 211.),
            (43., 1.5, 2, false, 1, 101.),
            (3., 1., 5, false, 1, 87.),
            (8., 1., 1, false, 2, -81.57),
            (12., 1., 1, false, 1, 1234.125),
        ]
        .into_iter()
        .enumerate()
        {
            let got = run_depth(
                &gpu,
                fmt,
                builtin("ADBE Turbulent Displace"),
                vec![
                    (1, Value::Int(mode)),
                    (3, Value::Float(size)),
                    (5, Value::Float(detail)),
                    (6, Value::Float(z)),
                    (8, Value::Bool(cycle)),
                    (10, Value::Int(123)),
                    (14, Value::Int(quality)),
                ],
                &input,
                r,
                1.,
                fmt == F32,
            );
            save(format!("{name}-warp-{k}"), got);
        }
    }
}
