fn main() {
    let source = r#"(function () {
        var c = app.project.items.addComp("Many", 1280, 720, 1, 10, 30);
        for (var i = 0; i < 250; i++) {
            var layer = c.layers.addSolid([0.3,0.2,0.5], "S"+i, 40,40,1,10);
            var p = layer.property("ADBE Transform Group").property("ADBE Position");
            for (var k = 0; k < 6; k++) p.setValueAtTime(k * 1.5, [20+i, 30+k]);
        }
        return c.numLayers;
    })()"#;
    let mut fx = Fx::new();
    let start = std::time::Instant::now();
    let result = fx.ok(source);
    println!("script-250 {}",start.elapsed().as_micros());
    assert_eq!(result, json!(250.0));
}
