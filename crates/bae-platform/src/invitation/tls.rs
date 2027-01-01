//! OS TLS for explicitly approved team destinations.
use native_tls::{TlsConnector, TlsStream};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Unreachable,
    Fingerprint,
    Malformed,
    Expired,
    Locked,
    Forbidden,
    Unavailable,
}
fn establish(
    _: TcpStream,
    _: &str,
    _: Option<&str>,
) -> Result<(TlsStream<TcpStream>, String), Error> {
    Err(Error::Unreachable)
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    // CI creates a one-run self-signed identity. No certificates, keys or
    // external addresses are checked into the repository.
    #[test]
    #[ignore = "requires an ephemeral identity from the isolated runner"]
    fn only_a_pinned_peer_receives_application_bytes() {
        let dir = std::path::PathBuf::from(std::env::var_os("BAE_TLS_TEST_DIR").unwrap());
        let identity = native_tls::Identity::from_pkcs12(
            &std::fs::read(dir.join("server.p12")).unwrap(),
            "test-only",
        )
        .unwrap();
        let correct = std::fs::read_to_string(dir.join("pin.txt")).unwrap();
        let acceptor = native_tls::TlsAcceptor::new(identity).unwrap();
        for matches in [false, true] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let acceptor = acceptor.clone();
            let server = std::thread::spawn(move || {
                let stream = listener.accept().unwrap().0;
                stream
                    .set_read_timeout(Some(Duration::from_secs(8)))
                    .unwrap();
                let mut stream = acceptor.accept(stream).unwrap();
                let mut bytes = [0; 5];
                stream.read_exact(&mut bytes).is_ok() && &bytes == b"hello"
            });
            let expected = if matches {
                correct.trim()
            } else {
                &"0".repeat(64)
            };
            let link = establish(
                TcpStream::connect(addr).unwrap(),
                "localhost",
                Some(expected),
            );
            if matches {
                let mut socket = link.unwrap().0;
                socket.write_all(b"hello").unwrap();
                socket.flush().unwrap();
            } else {
                assert!(matches!(link, Err(Error::Fingerprint)));
            }
            assert_eq!(server.join().unwrap(), matches);
        }
    }
}
