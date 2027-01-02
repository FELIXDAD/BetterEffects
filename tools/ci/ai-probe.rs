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

    let fixtures = Path::new("crates/bae-interop-ai/tests/data");
    let native = ["effects.txt", "effects_together.txt"].map(|name| {
        std::fs::read_to_string(fixtures.join(name))
            .unwrap()
            .replace("\r\n", "\n")
    });
    let paste = |text: &str| {
        let doc = bae_interop_ai::read_native(black_box(text.as_bytes())).unwrap();
        black_box(
            bae_interop_ai::artwork_layers(&doc, [2000.0, 1000.0], &Default::default()).unwrap(),
        );
    };
    let page = |path: &Path| {
        black_box(bae_interop_ai::draw_page(black_box(path)).unwrap());
        black_box(bae_interop_ai::draw_layers(black_box(path), 0).unwrap());
    };
    for text in &native {
        paste(text);
    }
    for path in &documents {
        page(path);
    }
    let count = if cfg!(debug_assertions) { 1 } else { 30 };
    let t = Instant::now();
    for _ in 0..count {
        for text in &native {
            paste(text);
        }
    }
    println!("native_paste {}", t.elapsed().as_nanos() / (2 * count));
    let t = Instant::now();
    for _ in 0..count {
        for path in &documents {
            page(path);
        }
    }
    println!("first_page {}", t.elapsed().as_nanos() / (5 * count));
}
