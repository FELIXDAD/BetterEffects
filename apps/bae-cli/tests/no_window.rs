//! No interface library may come into this program, by any way.

use std::process::Command;

/// Windows, menus, dialogs, widgets, web views and BAE's own interface.
const INTERFACE: &[&str] = &[
    "accesskit",
    "eframe",
    "egui",
    "epaint",
    "muda",
    "rfd",
    "tao",
    "winit",
    "wry",
    "bae-ui",
];

#[test]
fn nothing_of_the_interface_is_linked() {
    for target in ["aarch64-apple-darwin", "x86_64-pc-windows-msvc"] {
        let tree = Command::new(env!("CARGO"))
            .args(["tree", "--offline", "--locked", "-p", "bae-cli"])
            .args(["-e", "normal", "--prefix", "none", "--target", target])
            .output()
            .unwrap();
        let text = String::from_utf8(tree.stdout).unwrap();
        assert!(tree.status.success() && text.lines().count() > 100);
        let found: Vec<&str> = text
            .lines()
            .filter(|line| {
                let name = line.split(' ').next().unwrap_or_default();
                let of = |i: &&str| name == *i || name.starts_with(&format!("{i}-"));
                INTERFACE.iter().any(|i| of(&i))
            })
            .collect();
        assert!(found.is_empty(), "{target}: {found:?}");
    }
}
