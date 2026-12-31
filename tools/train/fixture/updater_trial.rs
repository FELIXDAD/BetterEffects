//! Use the shipping updater against a local test feed with the production verification keys.
use bae_update::{Go, Product, Then, Version, install_now, newest, ready};
use std::path::PathBuf;

fn main() {
    let trial = std::env::current_dir().unwrap().canonicalize().unwrap();
    let root = trial.parent().unwrap();
    assert!(root.join("trial-015.marker").is_file());
    assert!(trial.file_name().unwrap().to_string_lossy().starts_with("update-"));
    let home = PathBuf::from(std::env::var_os("BAE_HOME").unwrap());
    assert_eq!(home.canonicalize().unwrap(), trial.join("user"));
    let exe = PathBuf::from(std::env::args_os().nth(1).unwrap());
    assert_eq!(exe.canonicalize().unwrap(), trial.join("old").join("bae.exe"));
    let old = std::env::args().nth(2).unwrap();
    assert!(matches!(old.as_str(), "0.2.12" | "0.2.13" | "0.2.14"));
    assert_eq!(old, env!("CARGO_PKG_VERSION"));
    let mut product = Product::bae(&old);
    product.releases = vec!["http://127.0.0.1:8123/releases".into()];
    let version = Version::parse("0.2.15").unwrap();
    assert_eq!(newest(&product, &exe).unwrap(), Some(version));
    let dir = std::env::current_dir().unwrap().join("download");
    let from = ready(&product, &exe, &dir, version, false, &Go::default(), &|_| {}).unwrap();
    assert!(from.is_some());
    println!("Verified and staged {version} from the test feed");
    install_now(&product, &exe, &Then::Try).unwrap();
}
