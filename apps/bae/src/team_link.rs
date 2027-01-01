//! The sync worker owns retries. Every attempt begins on an authenticated
//! channel and never passes the OS socket to the old plaintext connector.
use bae_platform::connections::Peer;
use bae_sync::{HubDialer, SyncError};
use std::sync::Arc;

#[cfg(any(windows, target_os = "macos"))]
struct Channel {
    link: bae_platform::invitation::tls::Verified,
    start: std::time::Instant,
    downloaded: u64,
    rate: Arc<std::sync::atomic::AtomicU64>,
}

#[cfg(any(windows, target_os = "macos"))]
impl std::io::Read for Channel {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.link.stream.read(buf)?;
        // Use the initial sync itself as the sample. Ignore the upgrade and
        // small heartbeats, and stop sampling once editing has begun.
        if self.downloaded < 8 * 1024 * 1024 && n > 0 {
            self.downloaded += n as u64;
            let ms = self.start.elapsed().as_millis() as u64;
            if self.downloaded >= 64 * 1024 && (1..=15000).contains(&ms) {
                self.rate.store(
                    self.downloaded * 1000 / ms,
                    std::sync::atomic::Ordering::Relaxed,
                );
            }
        }
        Ok(n)
    }
}

#[cfg(any(windows, target_os = "macos"))]
impl std::io::Write for Channel {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.link.stream.write(buf)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.link.stream.flush()
    }
}

#[cfg(any(windows, target_os = "macos"))]
impl bae_sync::HubStream for Channel {
    fn socket(&self) -> &std::net::TcpStream {
        self.link.stream.get_ref()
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
                Channel {
                    link: verified,
                    start: std::time::Instant::now(),
                    downloaded: 0,
                    rate: peer.bytes_per_second.clone(),
                },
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
