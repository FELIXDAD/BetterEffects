//! bae-hub: the collaboration hub (ARCHITECTURE §7 "Hub 模式", workstream 10).
//!
//! A small server for a NAS or any always-on machine on the team's LAN:
//!
//! - **Real-time sync.** `GET /projects/<id>` with a WebSocket upgrade carries
//!   the `bae-sync` protocol, one message per binary frame. The handshake and
//!   framing are `bae_sync::HubTransport`, the same code the clients use; each
//!   project is one [`bae_sync::Relay`] and every connection a transport on it.
//! - **Project logs.** Each project's documents are kept in
//!   `<data>/projects/<id>/` in the shared-folder log format of `bae-sync`, so
//!   the hub survives restarts and crashes with nothing lost but the last
//!   unwritten moment (which clients upload again on reconnect).
//! - **Team tokens.** Read or write access, optionally limited to some projects
//!   (prototype of permissions; see [`auth`]).
//!
//! Plain threads, no async runtime: one per loaded project (plus one writing its
//! directory) and a short-lived one per incoming connection. The HTTP API and
//! data layout are described in `services/bae-hub/README.md`; deployment
//! (Docker, NAS) in `deploy/`.

pub mod auth;
pub mod config;
mod error;
mod link;
#[cfg(feature = "team")]
mod members;
#[cfg(feature = "standalone")]
pub mod probe;
mod project;
mod registry;
mod server;

use std::fs::{File, OpenOptions};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub use config::{Access, Anonymous, HubConfig, TokenConfig};
pub use error::HubError;
pub use project::{HUB_CLIENT, PeerStatus, ProjectId};
pub use registry::ProjectSummary;
pub use server::SYNC_PREFIX;

use crate::auth::Auth;
use crate::registry::Registry;
use crate::server::Shared;

/// Lock file in the data directory: one hub per data directory.
const LOCK_FILE: &str = "hub.lock";
/// How long shutdown waits for connections that are still being set up.
const PENDING_GRACE: Duration = Duration::from_secs(5);

/// A hub that is accepting connections. Dropping it shuts it down.
pub struct RunningHub {
    addr: SocketAddr,
    shared: Arc<Shared>,
    acceptors: Vec<JoinHandle<()>>,
    janitor: Option<(JoinHandle<()>, mpsc::Sender<()>)>,
    _lock: File,
}

impl std::fmt::Debug for RunningHub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunningHub").finish_non_exhaustive()
    }
}

impl RunningHub {
    /// The address it listens on (useful with port 0).
    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    /// Close every connection, save every project and stop. Blocks until done.
    pub fn shutdown(mut self) {
        self.stop();
    }

    /// Permanently revoke this desktop host before moving its open
    /// document. This operation is intentionally not an HTTP endpoint.
    #[cfg(feature = "team")]
    pub fn retire_local(&mut self) -> Result<(), HubError> {
        if self.shared.secure.is_none() {
            return Err(HubError::Config("a desktop host is required".into()));
        }
        self.shared
            .members
            .retire()
            .map_err(|_| HubError::Config("cannot revoke the previous share".into()))?;
        self.stop();
        Ok(())
    }

    fn stop(&mut self) {
        if self.shared.stopping.swap(true, Ordering::AcqRel) {
            return;
        }
        if self.shared.secure.is_none() {
            // The standalone listener uses blocking accept.
            let _ = TcpStream::connect_timeout(&wake_addr(self.addr), Duration::from_secs(1));
        }
        for thread in self.acceptors.drain(..) {
            thread.thread().unpark();
            let _ = thread.join();
        }
        if let Some((t, stop)) = self.janitor.take() {
            drop(stop);
            let _ = t.join();
        }
        let deadline = Instant::now() + PENDING_GRACE;
        while self.shared.pending.load(Ordering::Acquire) > 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        self.shared.registry.shutdown();
        tracing::info!("bae-hub stopped");
    }
}

impl Drop for RunningHub {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Where to connect to reach a listener bound to `addr`.
fn wake_addr(addr: SocketAddr) -> SocketAddr {
    let ip = match addr.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V6(ip) if ip.is_unspecified() => IpAddr::V6(Ipv6Addr::LOCALHOST),
        ip => ip,
    };
    SocketAddr::new(ip, addr.port())
}

/// Bind `config.listen` and start serving on background threads.
pub fn start(config: HubConfig) -> Result<RunningHub, HubError> {
    config.validate()?;
    let listener = TcpListener::bind(config.listen).map_err(HubError::Network)?;
    serve(config, vec![listener], None)
}

/// The platform finishes the TLS handshake before the service sees a byte.
/// A failed handshake closes the socket, including on the owner's own machine.
pub type Accept = dyn Fn(TcpStream) -> Option<Box<dyn bae_sync::HubStream>> + Send + Sync;

/// All pre-bound private interfaces share one registry and one invitation store.
/// No implicit listener is created, even if the interface list is empty.
pub fn start_secure(
    config: HubConfig,
    listeners: Vec<TcpListener>,
    accept: Arc<Accept>,
) -> Result<RunningHub, HubError> {
    config.validate()?;
    for socket in &listeners {
        let local = socket.local_addr().map_err(HubError::Network)?;
        if local.ip().is_unspecified() {
            return Err(HubError::Config("a specific interface is required".into()));
        }
        // The adapter can disappear before shutdown, so waking accept by
        // connecting to the adapter's old address is unreliable.
        socket.set_nonblocking(true).map_err(HubError::Network)?;
    }
    serve(config, listeners, Some(accept))
}

fn serve(
    mut config: HubConfig,
    listeners: Vec<TcpListener>,
    secure: Option<Arc<Accept>>,
) -> Result<RunningHub, HubError> {
    let addr = listeners
        .first()
        .ok_or_else(|| HubError::Config("no listening interfaces".into()))?
        .local_addr()
        .map_err(HubError::Network)?;
    std::fs::create_dir_all(&config.data_dir).map_err(HubError::io(&config.data_dir))?;
    let lock = lock_data_dir(&config)?;
    let tokens = config.tokens.len();
    let auth = Auth::new(&config.tokens, config.anonymous);
    // Keep only hashes in the running service's configuration.
    config.tokens.clear();
    let config = Arc::new(config);
    let shared = Arc::new(Shared {
        secure,
        auth,
        #[cfg(feature = "team")]
        members: members::Membership::load(&config.data_dir)?,
        registry: Registry::new(config.clone())?,
        stopping: AtomicBool::new(false),
        started: Instant::now(),
        pending: AtomicUsize::new(0),
        config: config.clone(),
    });
    tracing::info!(
        tokens,
        anonymous = ?config.anonymous,
        "bae-hub {} listening",
        env!("CARGO_PKG_VERSION")
    );
    // Construct the guard before starting threads. A partial failure must
    // also stop all listeners and release the data directory.
    let mut hub = RunningHub {
        addr,
        shared: shared.clone(),
        acceptors: Vec::new(),
        janitor: None,
        _lock: lock,
    };
    for listener in listeners {
        let shared = shared.clone();
        let thread = std::thread::Builder::new()
            .name("hub-accept".into())
            .spawn(move || server::accept_loop(listener, shared))
            .map_err(HubError::Network)?;
        hub.acceptors.push(thread);
    }
    hub.janitor = match config.idle_unload {
        Some(idle) => {
            let (stop, rx) = mpsc::channel::<()>();
            let shared = shared.clone();
            let every = (idle / 4).clamp(Duration::from_millis(50), Duration::from_secs(30));
            let t = std::thread::Builder::new()
                .name("hub-janitor".into())
                .spawn(move || {
                    while let Err(mpsc::RecvTimeoutError::Timeout) = rx.recv_timeout(every) {
                        shared.registry.unload_idle(idle);
                    }
                })
                .map_err(HubError::Network)?;
            Some((t, stop))
        }
        None => None,
    };
    Ok(hub)
}

fn lock_data_dir(config: &HubConfig) -> Result<File, HubError> {
    let path = config.data_dir.join(LOCK_FILE);
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(HubError::io(&path))?;
    match file.try_lock() {
        // File systems without locks are accepted as they are.
        Ok(()) | Err(std::fs::TryLockError::Error(_)) => Ok(file),
        Err(std::fs::TryLockError::WouldBlock) => {
            Err(HubError::DataDirInUse(config.data_dir.clone()))
        }
    }
}
