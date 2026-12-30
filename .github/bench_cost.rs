#[test]
fn sound_cost() {
    use super::bench_inputs::{processor, render};
    let jobs: Vec<(String, String, Vec<f64>)> =
        serde_json::from_slice(&std::fs::read(std::env::var("AUDIO").unwrap()).unwrap()).unwrap();
    let input: Vec<_> = (0..1920)
        .map(|i| {
            [
                ((i * 17 % 1024) as f32 - 512.) / 600.,
                ((i * 37 % 1024) as f32 - 512.) / 700.,
            ]
        })
        .collect();
    for (name, tier, params) in jobs {
        let stack = processor(&name, &params);
        let start = std::time::Instant::now();
        let data = render(stack, &input, 512);
        std::hint::black_box(&data);
        println!(
            "SOUND\t{name}\t{tier}\t{:.6}",
            start.elapsed().as_secs_f64() * 1000.
        );
    }
}
