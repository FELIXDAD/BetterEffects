//! CI-only check of the JSON path using the application's dependency graph.
#[test]
fn radius_json_roundtrip() {
    let mut state = 1u64;
    let mut input = Vec::new();
    for _ in 0..10_000 {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        let r = f64::from_bits(((1022 + state % 12) << 52) | (state >> 12));
        for v in [r, -r] {
            input.extend([
                v,
                bae_vision::stroke_radius(1., v),
                bae_vision::stroke_radius(2., v),
            ]);
        }
    }
    let bytes = serde_json::to_vec(&bae_model::Value::FloatList(input.clone())).unwrap();
    let bae_model::Value::FloatList(output) = serde_json::from_slice(&bytes).unwrap() else {
        panic!()
    };
    assert_eq!(input.len(), output.len());
    for (a, b) in input.iter().zip(&output) {
        assert_eq!(a.to_bits(), b.to_bits());
    }
    println!(
        "{} old and tagged signed radii preserved in JSON",
        output.len()
    );
}
