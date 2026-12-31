//! Desktop TLS and credentials. All operations run on a connection thread.
mod vault;
use native_tls::{Certificate, TlsConnector, TlsStream};
use sha2::{Digest, Sha256};
use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const TIMEOUT: Duration = Duration::from_secs(8);
struct Channel(TlsStream<TcpStream>);

impl bae_sync::HubStream for Channel {
    fn socket(&self) -> &TcpStream {
        self.0.get_ref()
    }
}
impl Read for Channel {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}
impl Write for Channel {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

/// Canonical authority. No URL paths, embedded credentials or query tokens.
pub fn authority(typed: &str) -> io::Result<String> {
    let text = typed.trim();
    let bare = text
        .strip_prefix("wss://")
        .unwrap_or(text)
        .trim_end_matches('/');
    if bare.is_empty()
        || bare.contains(['/', '@', '?', '#', '\\'])
        || !bare.is_ascii()
        || bare
            .bytes()
            .any(|b| b.is_ascii_control() || b.is_ascii_whitespace())
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let address = crate::document::hub_address(bare).to_ascii_lowercase();
    let (host, port) = address
        .rsplit_once(':')
        .ok_or(io::ErrorKind::InvalidInput)?;
    let port = port.parse::<u16>().map_err(io::Error::other)?;
    if port == 0
        || host.is_empty()
        || (host.contains([':', '[', ']'])
            && !host
                .strip_prefix('[')
                .and_then(|x| x.strip_suffix(']'))
                .is_some_and(|x| x.parse::<std::net::Ipv6Addr>().is_ok()))
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(format!("{host}:{port}"))
}

pub fn token(address: &str) -> io::Result<Option<String>> {
    vault::read(&format!("token/{address}"))?
        .map(String::from_utf8)
        .transpose()
        .map_err(io::Error::other)
}

pub fn remember_token(address: &str, value: &str) -> io::Result<()> {
    vault::write(&format!("token/{address}"), value.as_bytes())
}

fn pin(address: &str) -> io::Result<Option<String>> {
    vault::read(&format!("certificate/{address}"))?
        .map(String::from_utf8)
        .transpose()
        .map_err(io::Error::other)
}

pub fn confirm(address: &str, fingerprint: &str) -> io::Result<()> {
    if pin(address)?.is_some_and(|old| old != fingerprint) {
        return Err(io::Error::other("The server certificate changed."));
    }
    vault::write(&format!("certificate/{address}"), fingerprint.as_bytes())
}

fn connect(host: &str, socket: TcpStream, root: Option<Certificate>) -> io::Result<Channel> {
    let mut builder = TlsConnector::builder();
    if let Some(cert) = root {
        builder
            .disable_built_in_roots(true)
            .add_root_certificate(cert);
    }
    builder
        .build()
        .map_err(io::Error::other)?
        .connect(host, socket)
        .map(Channel)
        .map_err(|e| io::Error::other(e.to_string()))
}

fn peer(stream: &TlsStream<TcpStream>) -> io::Result<Vec<u8>> {
    stream
        .peer_certificate()
        .map_err(io::Error::other)?
        .ok_or(io::ErrorKind::InvalidData)?
        .to_der()
        .map_err(io::Error::other)
}

fn redial(addr: std::net::SocketAddr) -> io::Result<TcpStream> {
    let socket = TcpStream::connect_timeout(&addr, TIMEOUT)?;
    socket.set_nodelay(true)?;
    socket.set_read_timeout(Some(TIMEOUT))?;
    socket.set_write_timeout(Some(TIMEOUT))?;
    Ok(socket)
}

/// No application data is exchanged on this probe. Never return its stream.
/// Verify again on a fresh socket, including hostname, dates and exact leaf.
fn pinned(host: &str, socket: TcpStream, expected: Option<&str>) -> io::Result<(Channel, String)> {
    let address = socket.peer_addr()?;
    let probe = TlsConnector::builder()
        .danger_accept_invalid_certs(true)
        .build()
        .map_err(io::Error::other)?
        .connect(host, socket)
        .map_err(|e| io::Error::other(e.to_string()))?;
    let der = peer(&probe)?;
    drop(probe);
    let fingerprint = format!("{:X}", Sha256::digest(&der));
    if expected.is_some_and(|old| old != fingerprint) {
        return Err(io::Error::other("The server certificate changed."));
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_secs() as i64;
    if bae_cep::rsa::self_issued(&der) != Some(true)
        || !bae_cep::rsa::validity(&der).is_some_and(|(start, end)| (start..=end).contains(&now))
    {
        return Err(io::Error::other("Invalid server certificate."));
    }
    let cert = Certificate::from_der(&der).map_err(io::Error::other)?;
    let channel = connect(host, redial(address)?, Some(cert))?;
    if peer(&channel.0)? != der {
        return Err(io::Error::other("The server certificate changed."));
    }
    Ok((channel, fingerprint))
}

/// Returns a pending fingerprint only for an untrusted, self-issued certificate.
pub fn probe(address: &str) -> io::Result<Option<String>> {
    let (host, _) = address
        .rsplit_once(':')
        .ok_or(io::ErrorKind::InvalidInput)?;
    let host = host.trim_matches(['[', ']']);
    let socket = address
        .to_socket_addrs()?
        .find_map(|addr| redial(addr).ok())
        .ok_or(io::ErrorKind::NotConnected)?;
    if let Some(old) = pin(address)? {
        pinned(host, socket, Some(&old))?;
        return Ok(None);
    }
    let addr = socket.peer_addr()?;
    if connect(host, socket, None).is_ok() {
        return Ok(None);
    }
    pinned(host, redial(addr)?, None).map(|(_, fingerprint)| Some(fingerprint))
}

pub fn install() {
    bae_sync::install_hub_tls(|host, port, socket| {
        let address = if host.contains(':') {
            format!("[{host}]:{port}")
        } else {
            format!("{host}:{port}")
        };
        Ok(Box::new(match pin(&address)? {
            Some(expected) => pinned(host, socket, Some(&expected))?.0,
            None => connect(host, socket, None)?,
        }))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_server_authority_can_key_a_password() {
        for invalid in [
            "ws://localhost",
            "https://example.invalid",
            "host/other",
            "x:secret@host",
            "a?token=test",
            "example.invalid:0",
            "",
        ] {
            assert!(authority(invalid).is_err());
        }
        assert_eq!(authority("wss://Hub.Example/").unwrap(), "hub.example:7341");
        assert_eq!(authority("[::1]:9443").unwrap(), "[::1]:9443");
    }
    #[test]
    fn the_native_tls_peer_checks_names_and_pins_and_transfers_twenty_mib_each_way() {
        let (addr, pin, peer) = bae_hub::wire_tests::desktop_peer();
        assert!(pinned("localhost", redial(addr).unwrap(), Some("wrong")).is_err());
        assert!(pinned("wrong.invalid", redial(addr).unwrap(), None).is_err());
        let (mut link, actual) = pinned("localhost", redial(addr).unwrap(), Some(&pin)).unwrap();
        assert_eq!(actual, pin);
        link.write_all(&[1]).unwrap();
        link.flush().unwrap();
        link.read_exact(&mut [0]).unwrap();
        link.0.get_ref().set_nonblocking(true).unwrap();
        bae_hub::wire_tests::duplex(link, 56, 47);
        peer.join().unwrap();
    }
}
