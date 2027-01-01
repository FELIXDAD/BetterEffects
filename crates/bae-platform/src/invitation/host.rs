//! Persistent desktop server identity. The OS credential store owns the
//! only durable copy of this private key. Never write PEM or PKCS#8 to disk.
use crate::connections::Error;
use native_tls::{TlsAcceptor, TlsStream};
use std::net::TcpStream;

#[cfg(target_os = "macos")]
#[path = "host/mac.rs"]
mod platform;
#[cfg(windows)]
#[path = "host/windows.rs"]
mod platform;

// DER X.501 distinguished name with a single common name, BAE.
const NAME: &[u8] = b"\x30\x0e\x31\x0c\x30\x0a\x06\x03\x55\x04\x03\x0c\x03BAE";

fn pem(label: &str, data: &[u8]) -> Vec<u8> {
    let mut bytes = format!("-----BEGIN {label}-----\n").into_bytes();
    for line in data_encoding::BASE64.encode(data).as_bytes().chunks(64) {
        bytes.extend_from_slice(line);
        bytes.push(b'\n');
    }
    bytes.extend_from_slice(format!("-----END {label}-----\n").as_bytes());
    bytes
}

pub type Connection = TlsStream<TcpStream>;

pub struct Identity {
    acceptor: TlsAcceptor,
    pub fingerprint: String,
}

impl Identity {
    /// Called only on the serialized team worker after an explicit share.
    pub fn local() -> Result<Self, Error> {
        Self::open("desktop-v1")
    }

    pub(super) fn open(name: &str) -> Result<Self, Error> {
        let saved = crate::connections::identity(name, || {
            let (cert, key) = platform::generate()?;
            let mut packed = u16::try_from(cert.len()).ok()?.to_be_bytes().to_vec();
            packed.extend(cert);
            packed.extend(key);
            (packed.len() <= 2560).then_some(packed)
        })?;
        let (size, data) = saved.split_at_checked(2).ok_or(Error::Keychain)?;
        let len = u16::from_be_bytes([size[0], size[1]]);
        let (cert, key) = data
            .split_at_checked(usize::from(len))
            .ok_or(Error::Keychain)?;
        let fingerprint = super::tls::fingerprint(cert).ok_or(Error::Keychain)?;
        let identity =
            native_tls::Identity::from_pkcs8(&pem("CERTIFICATE", cert), &pem("PRIVATE KEY", key))
                .map_err(|_| Error::Keychain)?;
        let acceptor = TlsAcceptor::new(identity).map_err(|_| Error::Keychain)?;
        Ok(Self {
            acceptor,
            fingerprint,
        })
    }

    pub fn accept(&self, stream: TcpStream) -> Option<Connection> {
        self.acceptor.accept(stream).ok()
    }
}
