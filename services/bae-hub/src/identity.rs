//! Persistent server identity. Never silently replace a broken or changed key.
use rustls::{
    ServerConfig,
    pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
};
use sha2::{Digest, Sha256};
use std::fs;
use std::net::{SocketAddr, UdpSocket};
use std::sync::Arc;

fn address(listen: SocketAddr) -> String {
    if !listen.ip().is_unspecified() {
        return listen.ip().to_string();
    }
    // Ask the routing table for the outgoing interface. No packets are sent.
    UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| {
            s.connect("192.0.2.1:9")?;
            Ok(s.local_addr()?.ip().to_string())
        })
        .unwrap_or_else(|_| "localhost".to_owned())
}

pub(super) fn load(
    args: &super::ServeArgs,
    listen: SocketAddr,
) -> anyhow::Result<(Arc<ServerConfig>, String, String)> {
    let name = args
        .name
        .clone()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| address(listen));
    rustls::pki_types::ServerName::try_from(name.as_str())?;
    let local = args.data.join("identity.pem");
    let (cert, key) = if let (Some(cert), Some(key)) = (&args.cert, &args.key) {
        (cert, key)
    } else {
        fs::create_dir_all(&args.data)?;
        if !local.try_exists()? {
            let names = [name.as_str(), "localhost", "127.0.0.1", "::1"].map(str::to_owned);
            let pair = rcgen::generate_simple_self_signed(names)?;
            let pem = pair.cert.pem() + &pair.signing_key.serialize_pem();
            bae_hub::private::write(&local, pem.as_bytes())?;
        }
        (&local, &local)
    };
    let chain = CertificateDer::pem_file_iter(cert)?.collect::<Result<Vec<_>, _>>()?;
    let leaf = chain
        .first()
        .ok_or_else(|| anyhow::anyhow!("missing certificate"))?;
    let fingerprint = format!("{:X}", Sha256::digest(leaf.as_ref()));
    let key = PrivateKeyDer::from_pem_file(key)?;
    let server =
        ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()?
            .with_no_client_auth()
            .with_single_cert(chain, key)?;
    let name = if name.contains(':') {
        format!("[{name}]")
    } else {
        name
    };
    Ok((Arc::new(server), name, fingerprint))
}
