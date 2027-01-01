//! The sync worker owns retries. Every attempt begins on an authenticated
//! channel and never passes the OS socket to the old plaintext connector.
use bae_platform::connections::Peer;
use bae_sync::{HubDialer, SyncError};
use std::sync::Arc;

#[cfg(any(windows, target_os = "macos"))]
struct Channel(bae_platform::invitation::tls::Verified);

#[cfg(any(windows, target_os = "macos"))]
impl std::io::Read for Channel {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.0.stream.read(buf)
    }
}

#[cfg(any(windows, target_os = "macos"))]
impl std::io::Write for Channel {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.stream.write(buf)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.0.stream.flush()
    }
}

#[cfg(any(windows, target_os = "macos"))]
impl bae_sync::HubStream for Channel {
    fn socket(&self) -> &std::net::TcpStream {
        self.0.stream.get_ref()
    }
}

pub(crate) fn dialer(peer: Peer, project: String) -> HubDialer {
    #[cfg(any(windows, target_os = "macos"))]
    {
        let server = crate::team_host::Server::default();
        Arc::new(move |token, limits| {
            use bae_platform::invitation::tls;
            server.ensure(&peer, &project, token)?;
            let verified =
                tls::race(&peer.addresses, &peer.fingerprint).map_err(|error| match error {
                    tls::Error::Fingerprint => SyncError::Hub("server key mismatch".into()),
                    _ => SyncError::Hub("no verified route".into()),
                })?;
            let address = verified.address.clone();
            let hub = bae_sync::HubTransport::connect_over(
                Channel(verified),
                &address,
                &project,
                token,
                limits,
            )?;
            peer.connected(&address);
            Ok(hub)
        })
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (peer, project);
        Arc::new(|_, _| Err(SyncError::Hub("system TLS unavailable".into())))
    }
}
