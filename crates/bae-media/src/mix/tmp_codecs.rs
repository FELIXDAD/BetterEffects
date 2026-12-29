//! (Only for a trial.) The sounds of `snd/` with the optional decoder and without it, as they
//! are written into a file and as they play.
use super::AudioMix;
use bae_model::{AuthorId, CommandRegistry, PrimPath, Stage, Time, Value};
use serde_json::json;

const RATE: u32 = 48_000;

fn scene(file: &str) -> Stage {
    let (mut stage, commands) = (Stage::new(), CommandRegistry::with_builtins());
    let mut run = |id: &str, params: serde_json::Value| {
        let user = AuthorId::new("user:test").unwrap();
        commands.execute(&mut stage, &user, id, params).unwrap();
    };
    for (path, kind) in [("/main", "Comp"), ("/main/layers", "Folder"), ("/items", "Folder"), ("/items/a", "Asset"), ("/main/layers/a", "Layer")] {
        run("prim.create", json!({"path": path, "prim_type": kind}));
    }
    let length = Value::Time(Time::from_seconds(4.0));
    for (path, attr, value) in [
        ("/main", "duration", length.clone()),
        ("/items/a", "kind", Value::Enum("footage".into())),
        ("/items/a", "has_audio", Value::Bool(true)),
        ("/items/a", "file:original", Value::String(file.into())),
        ("/items/a", "duration", length),
        ("/main/layers/a", "kind", Value::Enum("footage".into())),
        ("/main/layers/a", "source", Value::PrimRef(PrimPath::new("/items/a").unwrap())),
    ] {
        run("attr.set", json!({"path": path, "attr": attr, "value": value}));
    }
    stage
}

fn level(path: &std::path::Path, plays: bool) -> String {
    let stage = scene(&path.to_string_lossy());
    let place = path.to_owned();
    let main = PrimPath::new("/main").unwrap();
    let mut mix = AudioMix::with_files(&stage, &main, &move |_: &bae_model::PrimView<'_>| Some(place.clone()));
    if plays {
        mix.prepare(RATE);
    }
    let mut all = Vec::new();
    for block in 0..200 {
        let mut out = vec![[0.0; 2]; 480];
        if let Err(e) = mix.render(i64::from(RATE) + block * 480, RATE, &mut out) {
            return format!("NOT READ: {}", e.to_string().split(": ").last().unwrap_or_default());
        }
        all.extend(out);
    }
    let loud = all.iter().map(|s| s[0] * s[0]).sum::<f32>() / all.len() as f32;
    format!("{:.4}", loud.sqrt())
}

#[test]
fn sounds_with_and_without() {
    let with = std::env::var_os("TMP_WITH").is_some();
    #[cfg(all(windows, target_arch = "x86_64"))]
    if with && !crate::component::installed() {
        println!("SOUND install: {:?}", crate::component::install(&crate::component::Progress::default()).map_err(|e| e.to_string()));
    }
    println!("SOUND component: {}", crate::component::installed());
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../snd");
    let mut files: Vec<_> = std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().path()).collect();
    files.sort();
    for path in files {
        println!("SOUND {} with={with}: written {}, played {}", path.file_name().unwrap().to_string_lossy(), level(&path, false), level(&path, true));
    }
}
