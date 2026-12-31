//! Use the shipping updater against a local test feed with the production verification keys.
use bae_update::{Go, Product, Then, Version, install_now, newest, ready};
use std::path::PathBuf;

fn main() {
    assert_eq!(std::env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
    let exe = PathBuf::from(std::env::args_os().nth(1).unwrap());
    assert!(exe.starts_with(std::env::current_dir().unwrap()));
    let old = std::env::args().nth(2).unwrap();
    assert!(matches!(old.as_str(), "0.2.13" | "0.2.14" | "0.2.15"));
    let mut product = Product::bae(&old);
    product.releases = vec!["http://127.0.0.1:8123/releases".into()];
    let version = Version::parse("0.2.16").unwrap();
    assert_eq!(newest(&product, &exe).unwrap(), Some(version));
    let dir = std::env::current_dir().unwrap().join("download");
    let from = ready(&product, &exe, &dir, version, false, &Go::default(), &|_| {}).unwrap();
    assert!(from.is_some());
    println!("Verified and staged {version} from the test feed");
    install_now(&product, &exe, &Then::Try).unwrap();
}
