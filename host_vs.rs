fn main() {
    let start = std::time::Instant::now();
    for _ in 0..30 {
        let mut fx = Fx::new();
        let value=fx.ok("app.project.items.addComp('one', 1920, 1080, 1, 10, 25); app.project.numItems;");
        assert_eq!(value, json!(1.0));
    }
    println!("30 script sessions us {}",start.elapsed().as_micros());
}
