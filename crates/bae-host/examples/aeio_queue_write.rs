//! Use the regular BAE host to produce private files for the AE comparison.
//! Input and output never leave the measurement machine.
use std::{env, fs, path::PathBuf};
use bae_host::aep::{load_ae, save_ae};
use bae_motion::query::{comps, display_name_of};

fn main() -> anyhow::Result<()> {
    let source = PathBuf::from(env::args_os().nth(1).unwrap());
    let folder = PathBuf::from(env::args_os().nth(2).unwrap());
    fs::create_dir(&folder)?;
    let bytes = fs::read(&source)?;
    for unknown in [false, true] {
        let path = folder.join(if unknown { "empty.aep" } else { "kept.aep" });
        let mut copy = bytes.clone();
        if unknown {
            let at = copy.windows(4).position(|w| w == b"LRdr").unwrap();
            let header = at + copy[at..].windows(4).position(|w| w == b"lhd3").unwrap();
            let stride = &mut copy[header + 24..header + 28];
            assert_eq!(stride, &2246u32.to_be_bytes());
            stride.copy_from_slice(&2247u32.to_be_bytes());
        }
        fs::write(&path, copy)?;
        let defs = |m: &str| bae_effects::get(m).map(|b| b.registered_def());
        let (mut opened, (before, _)) = load_ae(&path, &defs)?;
        let stage = &mut opened.project.stage;
        let comp = comps(stage).into_iter().find(|p| display_name_of(stage, p) == "Queue-3").unwrap();
        bae_model::CommandRegistry::with_builtins().execute(
            stage,
            &bae_model::AuthorId::system(),
            "prim.delete",
            serde_json::json!({"path":comp}),
        ).unwrap();
        let notes = save_ae(&opened.project, &mut Some(before), &path)?;
        println!("{} {notes:?}", path.display());
    }
    Ok(())
}
