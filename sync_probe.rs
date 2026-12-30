fn main() {
    let (mut relay, mut a, mut b, t0) = online();
    let mut total = Duration::ZERO;
    for i in 1..=600 {
        let now = t0 + i*S;
        a.apply(now, set(&title(), "opacity", i as f64));
        b.apply(now, set(&title(), "angle", -(i as f64)));
        let start = Instant::now();
        settle(&mut relay, &mut [&mut a, &mut b], now);
        total += start.elapsed();
        assert_eq!(a.value(&title(),"angle"), Some(Value::Float(-(i as f64))));
        assert_eq!(b.value(&title(),"opacity"), Some(Value::Float(i as f64)));
    }
    println!("sync-merge-600 {}",total.as_micros());
    let mut history = bae_sync::History::new();
    let folder = tempfile::tempdir().unwrap();
    let start = Instant::now();
    for i in 0..200 {
        history.set_name(&a.who, Some(&format!("User {i}"))).unwrap();
        history.save(folder.path()).unwrap();
    }
    println!("sync-save-200 {}",start.elapsed().as_micros());
    assert_eq!(history.names(), bae_sync::History::load(folder.path()).unwrap().names());
}
