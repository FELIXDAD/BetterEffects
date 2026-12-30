fn main() {
    let data = "0.5 0.1 0.3 rg 2 3 6 8 re f\n".repeat(2000);
    let bytes = pdf([1920,1080],&data);
    let start=std::time::Instant::now();
    for _ in 0..15 {
        let doc = bae_interop_ai::read_bytes("drawing.ai",std::hint::black_box(&bytes)).unwrap();
        assert_eq!(doc.artboards.len(),1);
    }
    println!("ai-30000 {}",start.elapsed().as_micros());
}
