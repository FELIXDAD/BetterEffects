//! Isolated timers for the real model, restore and import entry points.
use bae_app::Registry;
use bae_model::{AuthorId, CommandRegistry, PrimPath, Project, Stage, Sublayer, SublayerId};
use bae_motion::extension_data;
use bae_plugin::{AppEffectRegistries, Notices, project_effects::ProjectEffects};
use serde_json::json;
use std::hint::black_box;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

#[cfg(windows)]
mod handshake;

fn measure(label: &str, count: usize, mut f: impl FnMut()) {
    let start = Instant::now();
    for _ in 0..count {
        f();
    }
    println!("{label} {}", start.elapsed().as_nanos() / count as u128);
}

fn commands(extended: bool) {
    let mut registry = CommandRegistry::with_builtins();
    registry.register(bae_motion::comp::SetWorkArea).unwrap();
    registry
        .register(bae_motion::comp::SetCompSettings)
        .unwrap();
    registry.register(bae_motion::comp::CreateFolder).unwrap();
    black_box(&registry);
    let mut stage = Stage::new();
    let author = AuthorId::new("user:speed").unwrap();
    let create = json!({"path":"/a","prim_type":"Layer"});
    registry
        .execute(&mut stage, &author, "prim.create", create)
        .unwrap();
    let input = |i: usize| json!({"path":"/a","attr":"opacity","value":{"type":"float","value":(i%97) as f64 + 0.25}});
    let mut batch = (0..10000).map(input).collect::<Vec<_>>();
    measure("attr10000", 1, || {
        for p in batch.drain(..) {
            registry
                .execute(&mut stage, &author, "attr.set", p)
                .unwrap();
        }
    });
    let opacity = |s: &Stage| {
        s.prim(&PrimPath::new("/a").unwrap())
            .unwrap()
            .value("opacity")
            .unwrap()
            .as_f64()
            .unwrap()
    };
    assert_eq!(opacity(&stage), (9999 % 97) as f64 + 0.25);
    if !extended {
        return;
    }
    let root = SublayerId::root();
    let snapshot = stage.sublayer(&root).unwrap().export_snapshot().unwrap();
    let peer = || {
        Stage::from_sublayers(vec![
            Sublayer::from_snapshot(root.clone(), &snapshot).unwrap(),
        ])
        .unwrap()
    };
    let mut origin = peer();
    let mut receiver = peer();
    let mut edits = Vec::new();
    for i in 0..128 {
        let version = origin.sublayer(&root).unwrap().version();
        registry
            .execute(&mut origin, &author, "attr.set", input(i))
            .unwrap();
        edits.push(
            origin
                .sublayer(&root)
                .unwrap()
                .export_updates(&version)
                .unwrap(),
        );
    }
    measure("merge128", 1, || {
        receiver.import_updates_batch(&root, &edits).unwrap();
    });
    assert_eq!(opacity(&receiver), opacity(&origin));
    measure("undo_redo128", 1, || {
        for _ in 0..128 {
            origin.undo(&author).unwrap();
        }
        for _ in 0..128 {
            origin.redo(&author).unwrap();
        }
    });
    assert_eq!(opacity(&receiver), opacity(&origin));
    measure("drag600", 1, || {
        for i in 0..600 {
            let mut p = input(i);
            p[bae_model::PREVIEW] = json!(true);
            registry
                .execute(&mut stage, &author, "attr.set", p)
                .unwrap();
        }
        registry
            .execute(&mut stage, &author, "attr.set", input(600))
            .unwrap();
    });
    assert_eq!(opacity(&stage), (600 % 97) as f64 + 0.25);
    measure("open_largest_bae", 3, || {
        black_box(Project::open(std::env::var_os("BIG_BAE").unwrap()).unwrap());
    });
}

fn registries() -> (AppEffectRegistries, ProjectEffects) {
    let regs = AppEffectRegistries {
        definitions: Arc::new(Registry::new()),
        effects: Arc::new(Registry::new()),
    };
    (regs.clone(), ProjectEffects::new(regs, Notices::default()))
}

fn install(stage: &mut Stage, effects: &ProjectEffects, i: usize) -> String {
    let spec = json!({"name":format!("Gain {i}"),"id":format!("gain{i}"),
      "param":[{"id":1,"key":"amount","name":"Amount","type":"float","default":1.0,"range":[0.0,2.0]}],
      "wgsl":"fn pixel(c: vec4<f32>, px: BaePixel) -> vec4<f32> { return vec4<f32>(c.rgb * params.amount, c.a); }"});
    let d = effects.prepare(stage, "com.example.panel", spec).unwrap();
    stage
        .transact(&AuthorId::new("user:speed").unwrap(), "Define", |tx| {
            extension_data::define_effect(tx, d.previous.as_deref(), &d.def, d.encoded)
        })
        .unwrap();
    d.def.match_name
}

fn effects() {
    let (_, owner) = registries();
    let mut project = Project::new();
    let names: Vec<_> = (0..32)
        .map(|i| install(&mut project.stage, &owner, i))
        .collect();
    let file = std::env::temp_dir().join(format!("effects-{}.bae", std::process::id()));
    project.save_as(&file).unwrap();
    let opened = Project::open(&file).unwrap();
    std::fs::remove_file(&file).unwrap();
    let restore = || {
        let (regs, reader) = registries();
        reader.sync(&opened.stage);
        assert!(names.iter().all(|n| regs.effects.get(n).is_some()));
        black_box(regs);
    };
    restore();
    measure("restore32", 8, restore);
    let defs: std::collections::BTreeMap<_, _> = bae_effects::builtins()
        .iter()
        .map(|builtin| {
            let def = builtin.registered_def();
            (def.match_name.clone(), def)
        })
        .collect();
    let file = std::env::var_os("MANY_AEP").unwrap();
    let open = || {
        let (doc, _) = bae_host::aep::load_ae(Path::new(&file), &|n| defs.get(n).cloned()).unwrap();
        assert!(
            !doc.project
                .stage
                .prims_of(&bae_model::PrimType::COMP)
                .is_empty()
        );
        black_box(doc);
    };
    open();
    measure("open_aep", 3, open);
}

fn main() {
    match std::env::args().nth(1).unwrap().as_str() {
        "attr" => commands(false),
        "loro" => commands(true),
        "effects" => effects(),
        "imports" => imports(),
        #[cfg(windows)]
        "tls" => handshake::bench(),
        _ => panic!(),
    }
}

fn imports() {
    let mut registry = CommandRegistry::with_builtins();
    bae_motion::register_commands(&mut registry);
    let psd = Path::new("crates/bae-interop-psd/tests/fixtures/art.psd")
        .canonicalize()
        .unwrap();
    let ai = Path::new("crates/bae-interop-ai/tests/data/illustrator/paint.ai")
        .canonicalize()
        .unwrap();
    let psd_import = || {
        let mut stage = Stage::new();
        let data = std::fs::read(&psd).unwrap();
        let file = bae_interop_psd::format::PsdFile::from_bytes(&data).unwrap();
        let document = bae_interop_psd::import::describe(&file).unwrap();
        let params = json!({"file":psd,"document":document,"kind":"retain_size","editable":false,"ignore_styles":false,"fps":30.0});
        registry
            .execute(
                &mut stage,
                &AuthorId::system(),
                "item.import_photoshop",
                params,
            )
            .unwrap();
        assert!(!stage.prims_of(&bae_model::PrimType::COMP).is_empty());
        black_box(stage);
    };
    let ai_import = || {
        let mut stage = Stage::new();
        let doc = bae_interop_ai::read_document(&ai).unwrap();
        let plan = bae_interop_ai::plan_import(&doc, &stage, &Default::default()).unwrap();
        assert!(!plan.batch.is_empty());
        plan.batch
            .execute(&registry, &mut stage, &AuthorId::system())
            .unwrap();
        assert!(!stage.prims_of(&bae_model::PrimType::COMP).is_empty());
        black_box(stage);
    };
    psd_import();
    ai_import();
    measure("psd_import", 1, psd_import);
    measure("ai_import", 1, ai_import);
}
