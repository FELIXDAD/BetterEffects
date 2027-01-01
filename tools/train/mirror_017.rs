//! Run the production updater on a disposable runner against two local release trees.
use bae_update::{Go, Problem, Product, Version, newest, ready};
use std::path::PathBuf;
use std::time::Instant;

fn main() {
    assert_eq!(std::env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
    let exe = PathBuf::from(std::env::args_os().nth(1).unwrap());
    assert!(exe.starts_with(std::env::current_dir().unwrap()));
    let mut product = Product::bae("0.2.16");
    assert_eq!(
        product.releases,
        [
            "https://github.com/FELIXDAD/BetterEffects/releases",
            "https://rimlight.studio/bae/releases"
        ]
    );
    let ports: Vec<u16> = std::env::args()
        .skip(2)
        .take(2)
        .map(|p| p.parse().unwrap())
        .collect();
    for (place, port) in product.releases.iter_mut().zip(&ports) {
        let path = place.splitn(4, '/').nth(3).unwrap();
        *place = format!("http://127.0.0.1:{port}/{path}");
    }
    let case = std::env::args().nth(4).unwrap();
    let version = Version::parse("0.2.17").unwrap();
    let start = Instant::now();
    let latest = newest(&product, &exe);
    println!("CHECK_MS {}", start.elapsed().as_millis());
    if case == "offline" {
        let err = latest.unwrap_err();
        assert!(matches!(&err, Problem::NoConnection(_)));
        let text = err.sentence();
        println!("OFFLINE {text}");
        assert!(text.starts_with("BAE cannot reach GitHub, where its new versions are."));
        return;
    }
    assert_eq!(latest.unwrap(), Some(version));
    let dir = std::env::current_dir().unwrap().join("download");
    let result = ready(
        &product,
        &exe,
        &dir,
        version,
        false,
        &Go::default(),
        &|_| {},
    );
    if case == "bad-signature" {
        assert_eq!(result, Err(Problem::NotSigned));
        println!("UNTRUSTED rejected");
        return;
    }
    let from = result.unwrap().unwrap();
    assert_eq!(
        from,
        format!("127.0.0.1:{}", ports[usize::from(case != "normal")])
    );
    println!("VERIFIED {version} {from}");
}
