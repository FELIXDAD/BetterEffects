fn main() {
    let _guard = bae_platform::logging::init(&bae_platform::logging::LogOptions {
        stderr:false, filter:Some("info".into()), ..Default::default()
    }).unwrap();
    let start = std::time::Instant::now();
    for i in 0..10_000_000 {
        let n=std::hint::black_box(i);
        tracing::trace!(frame=n, "redraw");
    }
    println!("10M trace us {}",start.elapsed().as_micros());
}
