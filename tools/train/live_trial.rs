//! Exercise the release updater against production servers, with the old installation's version.
use bae_update::{Go, Product, Status, Then, Version, install_now, newest, ready};
use std::cell::Cell;
use std::path::PathBuf;
fn main() {
    assert_eq!(std::env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
    let exe = PathBuf::from(std::env::args_os().nth(1).unwrap());
    assert!(exe.starts_with(std::env::current_dir().unwrap()));
    let product = Product::bae("0.2.16");
    assert_eq!(
        product.releases,
        [
            "https://github.com/FELIXDAD/BetterEffects/releases",
            "https://rimlight.studio/bae/releases"
        ]
    );
    let version = Version::parse("0.2.17").unwrap();
    assert_eq!(newest(&product, &exe).unwrap(), Some(version));
    let bytes = Cell::new(0);
    let from = ready(
        &product,
        &exe,
        &std::env::current_dir().unwrap().join("download"),
        version,
        false,
        &Go::default(),
        &|event| {
            if let Status::Downloading { size, .. } = event {
                bytes.set(size)
            }
        },
    )
    .unwrap()
    .unwrap();
    assert_eq!(from, "rimlight.studio");
    assert_eq!(
        bytes.get(),
        if cfg!(windows) { 5_374_346 } else { 4_545_926 }
    );
    println!("SIGNED UPDATE {version} {from} {}", bytes.get());
    install_now(&product, &exe, &Then::Try).unwrap();
}
