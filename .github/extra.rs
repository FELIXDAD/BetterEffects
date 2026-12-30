use super::reference::{processor, render};
use super::*;
use bae_model::Keyframe;
use std::collections::BTreeMap;
use std::fs;

fn same(a: &[[f32; 2]], b: &[[f32; 2]]) -> bool {
    a.len() == b.len()
        && a.as_flattened()
            .iter()
            .zip(b.as_flattened())
            .all(|(u, v)| u.to_bits() == v.to_bits())
}

#[test]
fn blocks_and_automation() {
    let dir = std::env::var("OUTPUT").unwrap();
    let data = fs::read(std::env::var("INPUT").unwrap()).unwrap();
    let input: Vec<[f32; 2]> = data
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&[a, b, c, d]| {
            [
                i16::from_le_bytes([a, b]) as f32 / 32768.,
                i16::from_le_bytes([c, d]) as f32 / 32768.,
            ]
        })
        .collect();
    let effects: Vec<(String, Vec<Vec<f64>>)> =
        serde_json::from_slice(&fs::read(std::env::var("VALUES").unwrap()).unwrap()).unwrap();
    let mut result = String::new();
    for (name, cases) in &effects {
        for (j, p) in cases.iter().enumerate() {
            let a = render(processor(name, p), &input, 4096);
            for size in [64, 512] {
                let b = render(processor(name, p), &input, size);
                assert!(same(&a, &b), "block mismatch: {name} case {j}, size {size}");
            }
        }
        result.push_str(&format!("{name} {} cases 64=512=4096\n", cases.len()));
    }
    fs::write(format!("{dir}/blocks.txt"), result).unwrap();
    // Two seconds of a sine test signal, offset from the control tick phases.
    let signal: Vec<[f32; 2]> = (0..96000)
        .map(|i| {
            let v =
                ((std::f64::consts::TAU * 441. * f64::from(i) / 48000. + 0.7).sin() * 0.35) as f32;
            [v, -v]
        })
        .collect();
    for (label, name, params, index, lo, hi) in [
        (
            "delay",
            "ADBE Aud Delay",
            vec![125., 50., 25., 25., 75.],
            1,
            50.,
            100.,
        ),
        (
            "eq",
            "ADBE Param EQ",
            vec![0., 1., 200., 20., 50.],
            2,
            200.,
            4000.,
        ),
    ] {
        let keys = BTreeMap::from([
            (Time::from_seconds(0.25), Keyframe::linear(lo)),
            (Time::from_seconds(0.75), Keyframe::linear(hi)),
            (Time::from_seconds(1.25), Keyframe::linear(lo)),
            (Time::from_seconds(1.75), Keyframe::linear(hi)),
        ]);
        let stack = || {
            let mut s = processor(name, &params);
            s.rack.effects[0].animated = vec![(
                index,
                Curve::new(&keys, bae_anim::CurveKind::PerDimension).unwrap(),
            )];
            s
        };
        let actual = render(stack(), &signal, 512);
        for size in [64, 4096] {
            assert!(same(&actual, &render(stack(), &signal, size)));
        }
        // Reference for automation only: evaluate the same controls every sample.
        let mut smooth = stack();
        smooth.rack.begin(0, 96000, 48000, (0., 1.));
        let out: Vec<[f32; 2]> = signal
            .iter()
            .enumerate()
            .map(|(i, &s)| {
                smooth.rack.until_update = 0;
                let y = smooth
                    .rack
                    .process(s, 48000, || crate::audio::sample_to_time(i as i64, 48000));
                [actual[i][0], y[0]]
            })
            .collect();
        fs::write(
            format!("{dir}/{label}.raw"),
            bytemuck::cast_slice::<[f32; 2], u8>(&out),
        )
        .unwrap();
    }
}
