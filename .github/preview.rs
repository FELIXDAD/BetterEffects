#[test]
fn preview_modulator_first_block() {
    // Exercise the same source, live reader and block size as the playback producer.
    let scene = Scene::new(RATE, &["ADBE Aud Modulator"]);
    let mut mix = scene.mix();
    mix.prepare(RATE);
    let mut live = vec![[0.; 2]; 48000];
    let begin = std::time::Instant::now();
    mix.render(0, RATE, &mut live[..512]).unwrap();
    let first = begin.elapsed().as_secs_f64() * 1000.;
    let onset = live.iter().position(|v| v[0].abs() > 1e-6).unwrap();
    for (i, buf) in live[512..].chunks_mut(512).enumerate() {
        mix.render(((i + 1) * 512) as i64, RATE, buf).unwrap();
    }
    let elapsed = begin.elapsed().as_secs_f64() * 1000.;
    let mut offline = scene.mix();
    let mut exported = vec![[0.; 2]; 48000];
    for (i, buf) in exported.chunks_mut(4096).enumerate() {
        offline.render((i * 4096) as i64, RATE, buf).unwrap();
    }
    assert!(
        live.as_flattened()
            .iter()
            .zip(exported.as_flattened())
            .all(|(a, b)| a.to_bits() == b.to_bits())
    );
    println!("PREVIEW {first} {elapsed} {onset}");
    std::fs::write(
        format!("{}/preview.txt", std::env::var("OUTPUT").unwrap()),
        format!("{first} {elapsed} {onset}\n"),
    )
    .unwrap();
}
