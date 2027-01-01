//! Time exactly the native link on the same freshly generated Rust object files.
use std::env;
use std::io::Write;
use std::process::Command;
use std::time::Instant;

fn main() {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let mut log = std::fs::File::create(env::var_os("LINK_TIMES").unwrap()).unwrap();
    // Alternate the order between two warm pairs. The last output uses default settings.
    for mode in ["warm", "base", "icf", "icf", "base"] {
        let mut command = Command::new(env::var_os("ACTUAL_LINK").unwrap());
        command.args(&args);
        if mode == "icf" {
            command.arg("/OPT:ICF=10");
        }
        let start = Instant::now();
        let status = command.status().unwrap();
        let elapsed = start.elapsed().as_nanos();
        if !status.success() {
            std::process::exit(status.code().unwrap_or(1));
        }
        let bytes = std::fs::read_dir(env::var_os("BINARIES").unwrap())
            .unwrap()
            .flatten()
            .filter(|file| {
                let name = file.file_name();
                let name = name.to_string_lossy();
                name.starts_with("bae-") && name.ends_with(".exe")
            })
            .max_by_key(|file| file.metadata().unwrap().modified().unwrap())
            .map(|file| file.metadata().unwrap().len())
            .unwrap_or_default();
        writeln!(log, "{mode} {elapsed} {bytes}").unwrap();
    }
}
