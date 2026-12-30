extern crate yaml;
fn main() {
    let source = [
        include_str!("crates/bae-color/configs/aces-1.2.ocio"),
        include_str!("crates/bae-color/configs/aces-1.3-cg-v1.0.ocio"),
        include_str!("crates/bae-color/configs/aces-1.3-studio-v1.0.ocio"),
    ];
    let start = std::time::Instant::now();
    for _ in 0..60 {
        for text in source {
            std::hint::black_box(yaml::parse(std::hint::black_box(text)).unwrap());
        }
    }
    println!("180 OCIO parses, us {}", start.elapsed().as_micros());
}
