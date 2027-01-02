use bae_model::{AuthorId, CommandRegistry, PrimType, Stage};
use std::hint::black_box;
use std::path::Path;
use std::time::Instant;

fn main() {
    let dir = Path::new("crates/bae-interop-ai/tests/data/illustrator")
        .canonicalize()
        .unwrap();
    let mut registry = CommandRegistry::with_builtins();
    bae_motion::register_commands(&mut registry);
    let import = |file: &Path| {
        let mut stage = Stage::new();
        let doc = bae_interop_ai::read_document(file).unwrap();
        let plan = bae_interop_ai::plan_import(&doc, &stage, &Default::default()).unwrap();
        assert!(!plan.batch.is_empty());
        plan.batch
            .execute(&registry, &mut stage, &AuthorId::system())
            .unwrap();
        assert!(!stage.prims_of(&PrimType::COMP).is_empty());
        black_box(stage);
    };
    let names = ["basic", "paint", "paths", "structure", "text"];
    let file = dir.join("paint.ai");
    let bridges = names.map(|name| dir.join(format!("{name}.bae-ai.json")));
    let documents = names.map(|name| dir.join(format!("{name}.ai")));
    if std::env::args().nth(1).is_some() {
        for file in documents.iter().chain(&bridges) {
            let doc = bae_interop_ai::read_document(file).unwrap();
            let plan =
                bae_interop_ai::plan_import(&doc, &Stage::new(), &Default::default()).unwrap();
            println!("{}", serde_json::to_string(&plan.batch).unwrap());
        }
        return;
    }
    for file in documents.iter().chain(&bridges) {
        import(file)
    }
    for (name, list) in [
        ("paint_ai", std::slice::from_ref(&file)),
        ("ai_five", documents.as_slice()),
        ("bridge_five", bridges.as_slice()),
    ] {
        let repeats = if cfg!(debug_assertions) {
            1
        } else {
            120 / list.len()
        };
        let t = Instant::now();
        for _ in 0..repeats {
            for file in list {
                import(file)
            }
        }
        println!(
            "{name} {}",
            t.elapsed().as_nanos() / (repeats * list.len()) as u128
        );
    }

    // Time each input separately. Memory-only reading isolates the bridge reader
    // from file I/O, planning, and application of the command batch.
    for (name, file) in names.iter().zip(&bridges) {
        let bytes = std::fs::read(file).unwrap();
        let loops: u128 = if cfg!(debug_assertions) { 1 } else { 80 };
        let t = Instant::now();
        for _ in 0..loops {
            import(black_box(file));
        }
        println!("import_{name} {}", t.elapsed().as_nanos() / loops);
        let reads: u128 = if cfg!(debug_assertions) {
            1
        } else if *name == "text" {
            50
        } else {
            400
        };
        let t = Instant::now();
        for _ in 0..reads {
            black_box(bae_interop_ai::read_bridge(name, black_box(&bytes)).unwrap());
        }
        println!("decode_{name} {}", t.elapsed().as_nanos() / reads);
    }
}
