//! Starts the BAE program ([`bae::main`], `src/main.rs`).

// Release builds on Windows are GUI-subsystem executables (no console window on
// double-click); `bae_platform::console` re-attaches to a parent terminal.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(test)]
compile_error!("the program's tests are in its library: `cargo test -p bae --lib`");

fn main() -> std::process::ExitCode {
    bae::main()
}
