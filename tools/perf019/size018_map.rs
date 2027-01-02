use std::{env, path::PathBuf, process::Command};

fn main() {
    let mut args = env::args_os().skip(1);
    let mut cmd = Command::new(args.next().unwrap());
    let args: Vec<_> = args.collect();
    cmd.args(&args);
    if args
        .windows(2)
        .any(|p| p[0] == "--crate-name" && p[1] == "bae")
        && args
            .windows(2)
            .any(|p| p[0] == "--crate-type" && p[1] == "bin")
    {
        let map = PathBuf::from(env::var_os("GITHUB_WORKSPACE").unwrap()).join("bae.map");
        let flag = if cfg!(target_os = "macos") {
            "-Wl,-map,"
        } else {
            "/MAP:"
        };
        cmd.arg("-C")
            .arg(format!("link-arg={flag}{}", map.display()));
    }
    std::process::exit(cmd.status().unwrap().code().unwrap_or(1));
}
