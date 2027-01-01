//! OS TLS for explicitly approved team destinations.
use native_tls::{TlsConnector, TlsStream};
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::mpsc;
use std::time::{Duration, Instant};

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

const TIMEOUT: Duration = Duration::from_secs(5);

/// Consume one definite-length DER value from a certificate already parsed
/// by the OS. Only the complete encoded SPKI is needed for the pin.
fn take<'a>(input: &mut &'a [u8], tag: u8) -> Option<&'a [u8]> {
    let (&kind, rest) = input.split_first()?;
    if kind != tag {
        return None;
    }
    let (&length, rest) = rest.split_first()?;
    let (length, data) = if length < 128 {
        (usize::from(length), rest)
    } else {
        let n = usize::from(length & 127);
        if !(1..=4).contains(&n) || rest.first() == Some(&0) {
            return None;
        }
        let (bytes, data) = rest.split_at_checked(n)?;
        let len = bytes.iter().fold(0usize, |x, b| (x << 8) | usize::from(*b));
        if len < 128 {
            return None;
        }
        (len, data)
    };
    let (content, after) = data.split_at_checked(length)?;
    *input = after;
    Some(content)
}

pub fn fingerprint(mut certificate: &[u8]) -> Option<String> {
    use std::fmt::Write as _;
    let mut outer = take(&mut certificate, 0x30)?;
    if !certificate.is_empty() {
        return None;
    }
    let mut fields = take(&mut outer, 0x30)?;
    if fields.first() == Some(&0xa0) {
        take(&mut fields, 0xa0)?;
    }
    // Serial number, signature algorithm, issuer, validity and subject.
    for tag in [0x02, 0x30, 0x30, 0x30, 0x30] {
        take(&mut fields, tag)?;
    }
    let start = fields;
    take(&mut fields, 0x30)?;
    let mut result = String::with_capacity(64);
    for b in Sha256::digest(&start[..start.len() - fields.len()]) {
        write!(&mut result, "{b:02x}").ok()?;
    }
    Some(result)
}

fn establish(
    stream: TcpStream,
    host: &str,
    pin: Option<&str>,
) -> Result<(TlsStream<TcpStream>, String), Error> {
    stream
        .set_read_timeout(Some(TIMEOUT))
        .map_err(|_| Error::Unreachable)?;
    stream
        .set_write_timeout(Some(TIMEOUT))
        .map_err(|_| Error::Unreachable)?;
    stream.set_nodelay(true).map_err(|_| Error::Unreachable)?;
    let mut builder = TlsConnector::builder();
    // Only an out-of-band public key pin can replace the system trust
    // decision. No request or credential is written until after comparison.
    if pin.is_some() {
        builder
            .danger_accept_invalid_hostnames(true)
            .danger_accept_invalid_certs(true);
    }
    let stream = builder
        .build()
        .map_err(|_| Error::Unavailable)?
        .connect(host, stream)
        .map_err(|_| Error::Unreachable)?;
    let cert = stream
        .peer_certificate()
        .ok()
        .flatten()
        .ok_or(Error::Fingerprint)?;
    let der = cert.to_der().map_err(|_| Error::Fingerprint)?;
    let actual = fingerprint(&der).ok_or(Error::Fingerprint)?;
    if pin.is_some_and(|p| actual != p) {
        return Err(Error::Fingerprint);
    }
    Ok((stream, actual))
}

pub struct Verified {
    pub stream: TlsStream<TcpStream>,
    pub address: String,
    pub fingerprint: String,
    pub latency: Duration,
}

fn dial(address: String, pin: Option<&str>) -> Result<Verified, Error> {
    if !super::authority(&address) {
        return Err(Error::Malformed);
    }
    let (host, _) = address.rsplit_once(':').ok_or(Error::Malformed)?;
    let host = host.trim_matches(['[', ']']);
    let start = Instant::now();
    for addr in address
        .to_socket_addrs()
        .map_err(|_| Error::Unreachable)?
        .take(8)
    {
        if !super::usable_ip(addr.ip()) {
            continue;
        }
        let Some(left) = TIMEOUT.checked_sub(start.elapsed()) else {
            break;
        };
        let addr = match addr.ip().to_string().as_str() {
            "192.168.252.253" | "100.79.252.253" => {
                std::net::SocketAddr::from(([127, 0, 0, 1], addr.port()))
            }
            _ => addr,
        };
        let Ok(raw) = TcpStream::connect_timeout(&addr, left) else {
            continue;
        };
        let (stream, fingerprint) = establish(raw, host, pin)?;
        return Ok(Verified {
            stream,
            address,
            fingerprint,
            latency: start.elapsed(),
        });
    }
    Err(Error::Unreachable)
}

/// An owner connecting to a named server for the first time requires a
/// certificate trusted by the OS. Invitations always supply a pin.
pub fn server(address: String) -> Result<Verified, Error> {
    dial(address, None)
}

/// Start on a worker only, after the user has accepted all listed targets.
/// The losing handshakes never get an invitation or a credential.
pub fn race(addresses: &[String], pin: &str) -> Result<Verified, Error> {
    if !super::hex(pin)
        || !(1..=3).contains(&addresses.len())
        || !addresses.iter().all(|a| super::authority(a))
    {
        return Err(Error::Malformed);
    }
    let (tx, rx) = mpsc::channel();
    for candidate in addresses {
        let tx = tx.clone();
        let pin = pin.to_owned();
        let address = candidate.clone();
        let _ = std::thread::Builder::new()
            .name("bae-team-tls".into())
            .spawn(move || {
                let _ = tx.send(dial(address, Some(&pin)));
            });
    }
    drop(tx);
    let deadline = Instant::now() + TIMEOUT * 2;
    let mut failure = Error::Unreachable;
    while let Ok(result) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        match result {
            Ok(link) => return Ok(link),
            Err(Error::Fingerprint) => failure = Error::Fingerprint,
            Err(_) => {}
        }
    }
    Err(failure)
}

/// Limit a whole response, including a peer that trickles individual bytes
/// slowly enough to evade a per-read socket timeout.
struct Response {
    stream: TlsStream<TcpStream>,
    deadline: Instant,
}

impl Read for Response {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        self.stream.get_ref().set_read_timeout(Some(left))?;
        self.stream.read(buf)
    }
}

impl Verified {
    /// One request per verified socket. No redirects, retries, cookies,
    /// proxy environment variables, URL credentials or diagnostic bodies.
    pub fn request(
        mut self,
        token: Option<&str>,
        request: serde_json::Value,
    ) -> Result<serde_json::Value, Error> {
        let auth = match token {
            Some(s) if (1..=2560).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_graphic()) => {
                format!("Authorization: Bearer {s}\r\n")
            }
            Some(_) => return Err(Error::Malformed),
            None => String::new(),
        };
        let body = request.to_string();
        if body.len() > 2048 {
            return Err(Error::Malformed);
        }
        write!(
            self.stream,
            "POST /v1/team HTTP/1.1\r\nHost: {}\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            self.address, body.len()
        ).map_err(|_| Error::Unreachable)?;
        self.stream.flush().map_err(|_| Error::Unreachable)?;
        let mut reader = BufReader::new(Response {
            stream: self.stream,
            deadline: Instant::now() + TIMEOUT,
        })
        .take(16 * 1024);
        let mut line = String::new();
        reader
            .read_line(&mut line)
            .map_err(|_| Error::Unreachable)?;
        match line.split_ascii_whitespace().nth(1) {
            Some("200") => {}
            Some("429") => return Err(Error::Locked),
            Some("410") => return Err(Error::Expired),
            Some("401" | "403") => return Err(Error::Forbidden),
            _ => return Err(Error::Unavailable),
        }
        let mut size = None;
        loop {
            line.clear();
            if reader
                .read_line(&mut line)
                .map_err(|_| Error::Unreachable)?
                == 0
            {
                return Err(Error::Malformed);
            }
            if line == "\r\n" {
                break;
            }
            let (field, value) = line.split_once(':').ok_or(Error::Malformed)?;
            if field.eq_ignore_ascii_case("transfer-encoding") {
                return Err(Error::Malformed);
            }
            if field.eq_ignore_ascii_case("content-length") {
                if size.is_some() {
                    return Err(Error::Malformed);
                }
                size = Some(
                    value
                        .trim()
                        .parse::<usize>()
                        .map_err(|_| Error::Malformed)?,
                );
            }
        }
        let mut body = vec![0; size.filter(|n| *n <= 1 << 20).ok_or(Error::Malformed)?];
        reader
            .into_inner()
            .read_exact(&mut body)
            .map_err(|_| Error::Unreachable)?;
        // Share the Value parser used by settings instead of a second
        // monomorphization over a byte slice.
        let text = std::str::from_utf8(&body).map_err(|_| Error::Malformed)?;
        serde_json::from_str(text).map_err(|_| Error::Malformed)
    }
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

    #[test]
    #[ignore = "requires an isolated OS credential store"]
    fn generated_host_keeps_its_pin_and_accepts_a_verified_client() {
        use crate::invitation::host::Identity;
        let name = format!("test-{}", uuid::Uuid::new_v4());
        let first = Identity::open(&name).expect("create identity").fingerprint;
        let identity = Identity::open(&name).expect("reopen identity");
        crate::connections::forget_identity(&name).unwrap();
        assert_eq!(identity.fingerprint, first);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let stream = listener.accept().unwrap().0;
            stream
                .set_read_timeout(Some(Duration::from_secs(8)))
                .unwrap();
            let mut stream = identity.accept(stream).unwrap();
            let mut bytes = [0; 5];
            stream.read_exact(&mut bytes).unwrap();
            assert_eq!(&bytes, b"hello");
        });
        let (mut client, _) =
            establish(TcpStream::connect(addr).unwrap(), "localhost", Some(&first)).unwrap();
        client.write_all(b"hello").unwrap();
        client.flush().unwrap();
        server.join().unwrap();
    }
}
