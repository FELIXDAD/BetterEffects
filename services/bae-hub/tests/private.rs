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

#[test]
fn encrypted_routing_checks_access_and_replays_the_upgrade() {
    use rustls::{ClientConfig, ClientConnection, RootCertStore, ServerConfig, StreamOwned};
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpStream;
    use std::sync::Arc;

    let dir = tempfile::tempdir().unwrap();
    let (mut config, report) = bae_hub::config::load(dir.path(), None, |_| None).unwrap();
    config.listen = "127.0.0.1:0".parse().unwrap();
    let token = report.generated_token.unwrap();
    let pair = rcgen::generate_simple_self_signed(vec!["localhost".to_owned()]).unwrap();
    let cert = pair.cert.der().clone();
    let key = rustls::pki_types::PrivatePkcs8KeyDer::from(pair.signing_key.serialize_der());
    let mut roots = RootCertStore::empty();
    roots.add(cert.clone()).unwrap();
    let tls =
        ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![cert], key.into())
            .unwrap();
    let server = bae_hub::start_with_tls(config, Some(Arc::new(tls))).unwrap();
    let addr = server.local_addr();
    let timeout = Duration::from_secs(5);
    assert_eq!(
        bae_hub::probe::get(addr, "/healthz", None, timeout)
            .unwrap()
            .status,
        200
    );
    assert!(bae_hub::probe::get(addr, "/v1/info", None, timeout).is_err());
    let client = Arc::new(
        ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth(),
    );
    let status = |path: &str, headers: &str| {
        let session =
            ClientConnection::new(client.clone(), "localhost".try_into().unwrap()).unwrap();
        let tcp = TcpStream::connect_timeout(&addr, timeout).unwrap();
        tcp.set_read_timeout(Some(timeout)).unwrap();
        let mut wire = StreamOwned::new(session, tcp);
        write!(
            wire,
            "GET {path} HTTP/1.1\r\nHost: localhost\r\n{headers}\r\n"
        )
        .unwrap();
        wire.flush().unwrap();
        let mut line = String::new();
        BufReader::new(wire).read_line(&mut line).unwrap();
        line.split_whitespace()
            .nth(1)
            .unwrap()
            .parse::<u16>()
            .unwrap()
    };
    let auth = format!("Authorization: Bearer {token}\r\n");
    assert_eq!(status("/v1/projects", ""), 401);
    assert_eq!(status("/v1/projects", &auth), 200);
    let upgrade = "Upgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n";
    assert_eq!(status("/projects/film", upgrade), 401);
    assert_eq!(status("/projects/film", &(auth + upgrade)), 101);
}

#[test]
fn publishing_a_new_secret_never_replaces_an_existing_one() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("token");
    bae_hub::private::write(&path, b"first").unwrap();
    assert!(bae_hub::private::write(&path, b"second").is_err());
    assert_eq!(std::fs::read(path).unwrap(), b"first");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}
