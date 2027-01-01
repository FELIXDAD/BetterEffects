use bae_model::{AuthorId, CommandRegistry, PrimPath, Stage};
use std::time::Instant;
fn main() {
    let mut commands = CommandRegistry::with_builtins();
    commands.register(bae_motion::comp::SetWorkArea).unwrap();
    commands
        .register(bae_motion::comp::SetCompSettings)
        .unwrap();
    commands.register(bae_motion::comp::CreateFolder).unwrap();
    std::hint::black_box(&commands);
    let mut stage = Stage::new();
    let author = AuthorId::new("user:speed").unwrap();
    commands
        .execute(
            &mut stage,
            &author,
            "prim.create",
            serde_json::json!({"path":"/a","prim_type":"Layer"}),
        )
        .unwrap();
    let inputs: Vec<_> = (0..10000).map(|i|
        serde_json::json!({"path":"/a", "attr":"opacity", "value":{"type":"float", "value":(i%97) as f64 + 0.25}})).collect();
    let start = Instant::now();
    for input in inputs {
        commands
            .execute(&mut stage, &author, "attr.set", input)
            .unwrap();
    }
    let elapsed = start.elapsed();
    assert_eq!(
        stage
            .prim(&PrimPath::new("/a").unwrap())
            .unwrap()
            .value("opacity")
            .unwrap()
            .as_f64(),
        Some((9999 % 97) as f64 + 0.25)
    );
    println!("commands count=10000 batch_us={}", elapsed.as_micros());
}
