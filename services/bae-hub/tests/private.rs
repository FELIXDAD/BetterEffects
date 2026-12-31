//! Exercise the shipped entry point with a fresh private data directory.
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[test]
fn the_hub_protects_its_identity_and_never_prints_the_token() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("hub.toml");
    let identity = dir.path().join("identity.pem");
    let mut previous = None;
    for _ in 0..2 {
        let mut server = Command::new(env!("CARGO_BIN_EXE_bae-hub"))
            .args(["serve", "--listen", "127.0.0.1:0", "--data"])
            .arg(dir.path())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let start = Instant::now();
        while !dir.path().join("hub.lock").is_file() && start.elapsed() < Duration::from_secs(5) {
            if server.try_wait().unwrap().is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(200));
        let _ = server.kill();
        let output = server.wait_with_output().unwrap();
        let text = String::from_utf8_lossy(&output.stderr).to_string()
            + &String::from_utf8_lossy(&output.stdout);
        let token = &bae_hub::config::FileConfig::parse(&std::fs::read_to_string(&config).unwrap())
            .unwrap()
            .tokens[0]
            .token;
        assert!(!text.contains(token), "token printed");
        assert!(!text.contains("PRIVATE KEY"));
        assert!(text.contains("wss://") && text.contains("SHA-256"));
        let pem = std::fs::read(&identity).unwrap();
        if let Some(first) = previous.replace(pem.clone()) {
            assert!(first == pem);
        }
        #[cfg(unix)]
        for file in [&identity, &config] {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(file.metadata().unwrap().permissions().mode() & 0o077, 0);
        }
    }
}
