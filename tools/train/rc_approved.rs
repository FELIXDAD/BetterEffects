//! Use the shipping updater against a local test feed with the production verification keys.
use bae_update::{Go, Product, Then, Version, install_now, newest, ready};
use std::path::PathBuf;

fn main() {
    if std::env::var("GITHUB_ACTIONS").as_deref() != Ok("true") {
        let root = PathBuf::from(std::env::var_os("BAE_ACCEPTANCE_ROOT").unwrap());
        assert!(root.is_absolute() && root.join("trial-017.marker").is_file());
        assert!(std::env::current_dir().unwrap().starts_with(root));
    }
    let exe = PathBuf::from(std::env::args_os().nth(1).unwrap());
    assert!(exe.starts_with(std::env::current_dir().unwrap()));
    let old = std::env::args().nth(2).unwrap();
    assert!(old == "0.2.16");
    let mut product = Product::bae(&old);
    product.releases = vec!["http://127.0.0.1:8123/releases".into()];
    let version = Version::parse("0.2.17").unwrap();
    assert_eq!(newest(&product, &exe).unwrap(), Some(version));
    let dir = std::env::current_dir().unwrap().join("download");
    let from = ready(
        &product,
        &exe,
        &dir,
        version,
        false,
        &Go::default(),
        &|_| {},
    )
    .unwrap();
    assert!(from.is_some());
    println!("Verified and staged {version} from the test feed");
    install_now(&product, &exe, &Then::Try).unwrap();
}
