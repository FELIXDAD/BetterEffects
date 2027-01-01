// The invoking job prepends the exact mode predicates from the two readers.
use std::hint::black_box;
use std::time::Instant;

fn measure(label: &str, data: &[(f64, f64)], check: impl Fn(f64, f64) -> bool) {
    let mut samples = [0.; 21];
    for sample in &mut samples {
        let start = Instant::now();
        for _ in 0..512 {
            let count = black_box(data)
                .iter()
                .filter(|(m, r)| check(*m, *r))
                .count();
            black_box(count);
        }
        *sample = start.elapsed().as_secs_f64() * 1.0e6 / 512.;
    }
    samples.sort_by(f64::total_cmp);
    println!(
        "{label}: {} segment checks, median {:.3} us, p95 {:.3} us",
        data.len(),
        samples[10],
        samples[19]
    );
}
fn main() {
    let mut old = Vec::new();
    let mut new = Vec::new();
    for i in 0..4096 {
        let (m, n) = [(0., 0.), (1., 1.), (2., 2.), (3., 3.), (4., 2.), (5., 1.)][i % 6];
        old.push((m, -6.5));
        new.push((n, if m > 3. { stroke_radius(n, -6.5) } else { -6.5 }));
    }
    for (a, b) in old.iter().zip(&new) {
        assert_eq!(before(a.0, a.1), carries_correction(b.0, b.1));
    }
    measure("before", &old, before);
    measure("after", &new, carries_correction);
}
