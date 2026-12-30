fn main() {
    use std::time::Instant;
    let mut fx = Fx::new();
    let comp = fx.comp();
    let layer = fx.layer(&comp, "solid", json!({}));
    let copied: Vec<_> = (0..1000).map(|i|json!({
        "offset": i * SEC/30, "keyframe": {"value": {"type":"float","value": i as f64}}
    })).collect();
    let params = json!({"path":layer,"attr":"transform:rotation","time":0,"keys":copied});
    let start = Instant::now();
    fx.run("key.paste",params);
    println!("paste-1000 {}",start.elapsed().as_micros());
    assert_eq!(fx.keys(&layer, "transform:rotation").len(), 1000);
    let other = fx.layer(&comp,"solid",json!({}));
    let start = Instant::now();
    for _ in 0..500 {
        fx.run("layer.shift_time",json!({"layers":[other],"delta":SEC/30}));
    }
    println!("drag-500 {}",start.elapsed().as_micros());
}
