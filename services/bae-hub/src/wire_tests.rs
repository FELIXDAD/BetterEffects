use crate::wire::Wire;
use rustls::ServerConfig;
#[cfg(test)]
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use std::io::{self, Read, Write};
use std::net::TcpListener;
#[cfg(test)]
use std::net::TcpStream;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Fill both send queues before either side reads. Throttle each reader
/// separately, so a writer always has encrypted bytes pending.
pub fn duplex(mut link: impl Read + Write, outgoing: u8, incoming: u8) {
    const TOTAL: usize = 20 << 20;
    let limit = Instant::now() + Duration::from_secs(40);
    let mut sent = 0;
    let mut received = 0;
    let mut blocked = false;
    let mut flushed = false;
    let mut buf = [0; 8192];
    while received < TOTAL || !flushed {
        assert!(Instant::now() < limit, "stalled at {sent}/{received}");
        if sent < TOTAL {
            match link.write(&[outgoing; 16384][..(TOTAL - sent).min(16384)]) {
                Ok(n) => sent += n,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => blocked = true,
                Err(e) => panic!("{e}"),
            }
        }
        match link.flush() {
            Ok(()) => flushed = sent == TOTAL,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => blocked = true,
            Err(e) => panic!("{e}"),
        }
        if !blocked && sent < TOTAL {
            continue;
        }
        if received < TOTAL {
            match link.read(&mut buf) {
                Ok(0) => panic!("closed at {received}"),
                Ok(n) => {
                    assert!(buf[..n].iter().all(|b| *b == incoming));
                    received += n;
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                Err(e) => panic!("{e}"),
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!((received, sent), (TOTAL, TOTAL));
}

#[test]
fn simultaneous_twenty_mib_transfers_make_progress() {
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
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let tcp = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let server = std::thread::spawn(move || {
        let (socket, _) = listener.accept().unwrap();
        let mut wire = Wire::new(socket, Some(Arc::new(tls))).unwrap();
        wire.deadline = Some(Instant::now() + Duration::from_secs(5));
        wire.read_exact(&mut [0]).unwrap();
        wire.deadline = None;
        wire.write_all(&[1]).unwrap();
        wire.flush().unwrap();
        wire.socket.set_nonblocking(true).unwrap();
        duplex(wire, 47, 56);
    });
    let config =
        ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
    let session = ClientConnection::new(Arc::new(config), "localhost".try_into().unwrap()).unwrap();
    let mut peer = StreamOwned::new(session, tcp);
    peer.write_all(&[1]).unwrap();
    peer.read_exact(&mut [0]).unwrap();
    peer.sock.set_nonblocking(true).unwrap();
    duplex(peer, 56, 47);
    server.join().unwrap();
}

#[test]
fn the_header_deadline_is_not_renewed_by_each_byte() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut tcp = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (socket, _) = listener.accept().unwrap();
    let mut wire = Wire::new(socket, None).unwrap();
    wire.deadline = Some(Instant::now() + Duration::from_secs(1));
    tcp.write_all(b"G").unwrap();
    wire.read_exact(&mut [0]).unwrap();
    wire.deadline = Some(Instant::now() - Duration::from_millis(1));
    tcp.write_all(b"E").unwrap();
    assert_eq!(
        wire.read(&mut [0]).unwrap_err().kind(),
        io::ErrorKind::TimedOut
    );
}

/// Real, generated TLS peer for the desktop backend. Discard credential-free
/// probes until a verified client starts its bidirectional transfer.
#[cfg(feature = "test-tls")]
pub fn desktop_peer() -> (std::net::SocketAddr, String, std::thread::JoinHandle<()>) {
    use sha2::{Digest, Sha256};
    let pair = rcgen::generate_simple_self_signed(vec!["localhost".to_owned()]).unwrap();
    let cert = pair.cert.der().clone();
    let fingerprint = format!("{:X}", Sha256::digest(cert.as_ref()));
    let key = rustls::pki_types::PrivatePkcs8KeyDer::from(pair.signing_key.serialize_der());
    let tls = Arc::new(
        ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![cert], key.into())
            .unwrap(),
    );
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let task = std::thread::spawn(move || {
        for socket in listener.incoming().take(6) {
            let mut wire = Wire::new(socket.unwrap(), Some(tls.clone())).unwrap();
            wire.deadline = Some(Instant::now() + Duration::from_secs(8));
            if wire.read_exact(&mut [0]).is_err() {
                continue;
            }
            wire.deadline = None;
            wire.write_all(&[1]).unwrap();
            wire.flush().unwrap();
            wire.socket.set_nonblocking(true).unwrap();
            duplex(wire, 47, 56);
            return;
        }
        panic!("no verified peer");
    });
    (addr, fingerprint, task)
}
