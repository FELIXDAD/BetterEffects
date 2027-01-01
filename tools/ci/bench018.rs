//! Measure only the actual plug-in scan, selection and load portion of startup.
use bae_plugin::{EffectRegistries, PluginDir, PluginHost, Scope};
use std::time::Instant;

fn main() {
    let path = std::env::args_os().nth(1).unwrap();
    let expected: usize = std::env::args().nth(2).unwrap().parse().unwrap();
    let dirs = [PluginDir::new(std::path::PathBuf::from(path), Scope::User)];
    let mut host = PluginHost::new();
    let mut regs = EffectRegistries::default();
    let start = Instant::now();
    let (loaded, problems) = host.load_dirs(&dirs, &mut regs);
    let elapsed = start.elapsed().as_nanos();
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(loaded.len(), expected, "{loaded:?}");
    assert_eq!(host.plugins().len(), expected);
    println!("{elapsed}");
}
