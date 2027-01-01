//! The listening socket (`services/bae-hub/README.md` lists the routes).
//!
//! TLS is supplied by the platform. Read the bounded request head once,
//! authenticate it here, then replay the same bytes through the very same
//! stream for the WebSocket handshake. The client never switches to raw TCP.

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime};

use bae_sync::{HubStream, HubTransport};
use serde_json::json;

use crate::auth::{Auth, AuthError, Grant, token_from_request};
use crate::config::{Access, HubConfig};
use crate::error::HubError;
use crate::link::PeerLink;
use crate::project::{PeerInfo, ProjectId};
use crate::registry::Registry;

/// Path prefix of the WebSocket sync endpoint: `/projects/<id>`.
pub const SYNC_PREFIX: &str = "/projects/";

/// Request heads larger than this are refused.
const MAX_HEAD: usize = 16 * 1024;
/// Time a client has to send its request head.
const HEAD_TIMEOUT: Duration = Duration::from_secs(10);
/// Connections being set up at once; more are dropped (cheap flood guard).
const MAX_PENDING: usize = 128;

pub(crate) struct Shared {
    pub secure: Option<Arc<crate::Accept>>,
    pub config: Arc<HubConfig>,
    pub auth: Auth,
    #[cfg(feature = "team")]
    pub members: crate::members::Membership,
    pub registry: Registry,
    pub stopping: AtomicBool,
    pub started: Instant,
    /// Connections whose thread is still running (handshake or HTTP answer).
    pub pending: AtomicUsize,
}

struct PendingGuard<'a>(&'a AtomicUsize);

impl Drop for PendingGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Stop on the next accept or when the desktop listener is unparked.
pub(crate) fn accept_loop(listener: TcpListener, shared: Arc<Shared>) {
    for conn in listener.incoming() {
        if shared.stopping.load(Ordering::Acquire) {
            break;
        }
        let stream = match conn {
            Ok(s) => s,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                std::thread::park_timeout(Duration::from_millis(8));
                continue;
            }
            Err(e) => {
                // E.g. out of file descriptors: back off instead of spinning.
                tracing::warn!(error = %e, "accept failed");
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }
        };
        if shared.pending.fetch_add(1, Ordering::AcqRel) >= MAX_PENDING {
            shared.pending.fetch_sub(1, Ordering::AcqRel);
            continue;
        }
        let worker = shared.clone();
        let spawned = std::thread::Builder::new()
            .name("hub-conn".into())
            .spawn(move || {
                let shared = worker;
                let _guard = PendingGuard(&shared.pending);
                if let Ok(addr) = stream.peer_addr() {
                    handle(stream, addr, &shared);
                }
            });
        if let Err(e) = spawned {
            shared.pending.fetch_sub(1, Ordering::AcqRel);
            tracing::warn!(error = %e, "cannot start a connection thread");
        }
    }
}

/// A parsed request head.
struct Request {
    method: String,
    path: String,
    query: Vec<(String, String)>,
    /// Lower-case names.
    headers: Vec<(String, String)>,
    head_len: usize,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    fn query(&self, name: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    fn is_websocket(&self) -> bool {
        self.header("upgrade")
            .is_some_and(|v| v.eq_ignore_ascii_case("websocket"))
    }

    fn parse(head: &[u8]) -> Option<Request> {
        let bae_sync::http_head::Head {
            method,
            target,
            headers,
        } = bae_sync::http_head::parse(head)?;
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let query = query
            .split('&')
            .filter(|kv| !kv.is_empty())
            .map(|kv| {
                let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
                (percent_decode(k), percent_decode(v))
            })
            .collect();
        Some(Request {
            method: method.to_owned(),
            path: percent_decode(path),
            query,
            headers,
            head_len: head.len(),
        })
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        match b[i] {
            b'%' if i + 2 < b.len() => match (hex(b[i + 1]), hex(b[i + 2])) {
                (Some(h), Some(l)) => {
                    out.push((h * 16 + l) as u8);
                    i += 3;
                    continue;
                }
                _ => out.push(b'%'),
            },
            b'+' => out.push(b' '),
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Buffered reads must not lose any WebSocket frames or body bytes that
/// arrived in the same TLS record as the upgrade request.
struct Channel {
    prefix: io::Cursor<Vec<u8>>,
    inner: Box<dyn HubStream>,
}

impl HubStream for Channel {
    fn socket(&self) -> &TcpStream {
        self.inner.socket()
    }
}

impl Read for Channel {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        if self.prefix.position() < self.prefix.get_ref().len() as u64 {
            self.prefix.read(dst)
        } else {
            self.inner.read(dst)
        }
    }
}

impl Write for Channel {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.inner.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

struct Timed<'a>(&'a mut dyn HubStream, Instant);

impl Read for Timed<'_> {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        let left = self.1.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.0.socket().set_read_timeout(Some(left))?;
        self.0.read(dst)
    }
}

fn receive(stream: TcpStream, shared: &Shared) -> Option<(Channel, usize)> {
    stream.set_nonblocking(false).ok()?;
    stream.set_nodelay(true).ok()?;
    stream.set_read_timeout(Some(HEAD_TIMEOUT)).ok()?;
    stream.set_write_timeout(Some(HEAD_TIMEOUT)).ok()?;
    let mut inner: Box<dyn HubStream> = match &shared.secure {
        Some(accept) => accept(stream)?,
        None => Box::new(stream),
    };
    let timed = Timed(&mut *inner, Instant::now() + HEAD_TIMEOUT);
    let mut reader = io::BufReader::new(timed);
    let mut head = bae_sync::http_head::read(&mut reader, MAX_HEAD).ok()??;
    let len = head.len();
    head.extend_from_slice(reader.buffer());
    Some((
        Channel {
            prefix: io::Cursor::new(head),
            inner,
        },
        len,
    ))
}

/// An HTTP response: status, body (JSON or text).
struct Reply {
    status: u16,
    body: String,
    json: bool,
}

impl Reply {
    fn json(status: u16, value: serde_json::Value) -> Reply {
        Reply {
            status,
            body: value.to_string(),
            json: true,
        }
    }

    fn error(status: u16, message: impl Into<String>) -> Reply {
        Reply::json(status, json!({ "error": message.into() }))
    }

    fn text(status: u16, body: &str) -> Reply {
        Reply {
            status,
            body: body.to_owned(),
            json: false,
        }
    }

    fn write(&self, stream: &mut dyn Write) -> io::Result<()> {
        let reason = match self.status {
            200 => "OK",
            400 => "Bad Request",
            401 => "Unauthorized",
            403 => "Forbidden",
            404 => "Not Found",
            405 => "Method Not Allowed",
            410 => "Gone",
            426 => "Upgrade Required",
            429 => "Too Many Requests",
            500 => "Internal Server Error",
            _ => "Service Unavailable",
        };
        let mut head = format!(
            "HTTP/1.1 {} {reason}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n",
            self.status,
            if self.json {
                "application/json"
            } else {
                "text/plain; charset=utf-8"
            },
            self.body.len()
        );
        if self.status == 401 {
            head.push_str("WWW-Authenticate: Bearer realm=\"bae-hub\"\r\n");
        }
        if self.status == 426 {
            head.push_str("Upgrade: websocket\r\n");
        }
        head.push_str("\r\n");
        stream.write_all(head.as_bytes())?;
        stream.write_all(self.body.as_bytes())?;
        stream.flush()
    }
}

impl From<HubError> for Reply {
    fn from(e: HubError) -> Self {
        let status = match &e {
            HubError::InvalidProjectId(_) => 400,
            HubError::NoSuchProject(_) => 404,
            HubError::ProjectClosed(_) | HubError::DataDirInUse(_) => 503,
            _ => 500,
        };
        if status == 500 {
            tracing::error!("request failed");
        }
        if status == 500 {
            Reply::error(status, "request failed")
        } else {
            Reply::error(status, e.to_string())
        }
    }
}

fn handle(stream: TcpStream, addr: SocketAddr, shared: &Shared) {
    let Some((stream, len)) = receive(stream, shared) else {
        return;
    };
    let Some(req) = Request::parse(&stream.prefix.get_ref()[..len]) else {
        return answer(stream, len, Reply::error(400, "malformed request"));
    };
    #[cfg(feature = "team")]
    if req.method == "POST" && req.path == "/v1/team" {
        return team(stream, addr, req, shared);
    }
    if req.method != "GET" {
        return answer(stream, req.head_len, Reply::error(405, "only GET"));
    }
    if let Some(id) = req.path.strip_prefix(SYNC_PREFIX) {
        let id = id.trim_end_matches('/').to_owned();
        match sync(stream, addr, &req, &id, shared) {
            Ok(()) => {}
            Err((stream, reply)) => answer(stream, req.head_len, reply),
        }
        return;
    }
    // Monitoring and NAS project enumeration belong only to the standalone
    // service. The desktop serves just its project and team requests.
    let reply = match req.path.as_str() {
        "/healthz" if cfg!(feature = "standalone") => Reply::text(200, "ok\n"),
        "/v1/info" if cfg!(feature = "standalone") => info(shared),
        "/v1/status" if cfg!(feature = "standalone") => status(&req, shared),
        "/v1/projects" if cfg!(feature = "standalone") => projects(&req, shared),
        _ => Reply::error(404, "no such endpoint"),
    };
    answer(stream, req.head_len, reply);
}

/// Management requests never use the query string or a cookie. A single
/// bounded HTTP body is consumed and the socket is always closed.
#[cfg(feature = "team")]
fn team(mut stream: Channel, addr: SocketAddr, req: Request, shared: &Shared) {
    use crate::members::Error;
    let length = req
        .header("content-length")
        .and_then(|n| n.parse::<usize>().ok())
        .filter(|n| (1..=2048).contains(n));
    let accept = req.query.is_empty()
        && !req.is_websocket()
        && req.header("transfer-encoding").is_none()
        && req.header("origin").is_none()
        && req
            .header("content-type")
            .is_some_and(|s| s.eq_ignore_ascii_case("application/json"))
        && ["authorization", "content-length", "content-type"]
            .iter()
            .all(|key| req.headers.iter().filter(|(k, _)| k == *key).count() <= 1);
    let Some(length) = length.filter(|_| accept) else {
        return answer(stream, req.head_len, Reply::error(400, "invalid request"));
    };
    let mut buf = vec![0u8; req.head_len + length];
    let deadline = Instant::now() + HEAD_TIMEOUT;
    let mut bytes = buf.as_mut_slice();
    while !bytes.is_empty() {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() || stream.socket().set_read_timeout(Some(remaining)).is_err() {
            return;
        }
        let Ok(n) = stream.read(bytes) else { return };
        if n == 0 {
            return;
        }
        bytes = &mut bytes[n..];
    }
    let token = token_from_request(req.header("authorization"), None);
    let reply = match shared
        .members
        .request(&shared.auth, token, addr.ip(), &buf[req.head_len..])
    {
        Ok(value) => Reply::json(200, value),
        Err(Error::Invalid) => Reply::error(400, "invalid request"),
        Err(Error::Forbidden) => Reply::error(403, "owner required"),
        Err(Error::Expired) => Reply::error(410, "invitation expired"),
        Err(Error::Locked) => Reply::error(429, "try again in ten minutes"),
        Err(Error::Storage) => Reply::error(500, "membership unavailable"),
        Err(Error::Full) => Reply::error(503, "membership limit reached"),
    };
    answer(stream, 0, reply)
}

/// Consume the request head, write `reply`, close.
fn answer(mut stream: Channel, head_len: usize, reply: Reply) {
    stream.prefix.set_position(head_len as u64);
    let _ = reply.write(&mut stream);
}

fn authenticate(req: &Request, shared: &Shared) -> Result<Grant, Reply> {
    let token = token_from_request(req.header("authorization"), req.query("token"));
    #[cfg(feature = "team")]
    if let Some(t) = token_from_request(req.header("authorization"), None)
        && let Some(grant) = shared.members.authenticate(t)
    {
        return Ok(grant);
    }
    shared.auth.authenticate(token).map_err(|e| match e {
        AuthError::Missing => Reply::error(401, "token required"),
        AuthError::Invalid => Reply::error(401, "invalid token"),
    })
}

/// Public: what this server is, so clients can check compatibility before
/// asking the user for a token.
fn info(shared: &Shared) -> Reply {
    Reply::json(
        200,
        json!({
            "service": "bae-hub",
            "version": env!("CARGO_PKG_VERSION"),
            "protocol": bae_sync::PROTOCOL_VERSION,
            "sync_path": format!("{SYNC_PREFIX}<project>"),
            "anonymous": shared.auth.anonymous().map(Access::as_str),
        }),
    )
}

fn status(req: &Request, shared: &Shared) -> Reply {
    let grant = match authenticate(req, shared) {
        Ok(g) => g,
        Err(r) => return r,
    };
    let (projects, peers) = shared.registry.counts();
    Reply::json(
        200,
        json!({
            "service": "bae-hub",
            "version": env!("CARGO_PKG_VERSION"),
            "protocol": bae_sync::PROTOCOL_VERSION,
            "uptime_secs": shared.started.elapsed().as_secs(),
            "loaded_projects": projects,
            "peers": peers,
            "token": &*grant.name,
            "access": grant.access.as_str(),
        }),
    )
}

fn projects(req: &Request, shared: &Shared) -> Reply {
    let grant = match authenticate(req, shared) {
        Ok(g) => g,
        Err(r) => return r,
    };
    match shared.registry.list() {
        Ok(list) => {
            let visible: Vec<_> = list
                .into_iter()
                .filter(|p| {
                    ProjectId::new(&p.id)
                        .ok()
                        .is_some_and(|id| grant.access_to(&id).is_some())
                })
                .collect();
            Reply::json(200, json!({ "projects": visible }))
        }
        Err(e) => e.into(),
    }
}

/// `GET /projects/<id>` with a WebSocket upgrade. Opening a project that does
/// not exist creates it (write access only). On refusal the stream comes back
/// with the reply to send.
fn sync(
    stream: Channel,
    addr: SocketAddr,
    req: &Request,
    id: &str,
    shared: &Shared,
) -> Result<(), (Channel, Reply)> {
    if !req.is_websocket() {
        return Err((stream, Reply::error(426, "connect with a WebSocket client")));
    }
    let grant = match authenticate(req, shared) {
        Ok(g) => g,
        Err(r) => return Err((stream, r)),
    };
    let id = match ProjectId::new(id) {
        Ok(id) => id,
        Err(e) => return Err((stream, e.into())),
    };
    let Some(access) = grant.access_to(&id) else {
        let msg = format!("token {:?} may not open project {id}", &*grant.name);
        return Err((stream, Reply::error(403, msg)));
    };
    if shared.stopping.load(Ordering::Acquire) {
        return Err((stream, Reply::error(503, "hub is shutting down")));
    }
    let project = match shared.registry.open(&id, access == Access::Write) {
        Ok(p) => p,
        Err(e) => return Err((stream, e.into())),
    };
    // Authentication is done above (several tokens, per project), so the
    // handshake itself checks nothing more. The response tells the client
    // whether it may edit (`x-bae-access`), so the app can grey out editing.
    // Read-only connections get a small incoming limit: a larger message
    // fails as soon as its frame header arrives, before the hub buffers it.
    let limits = shared.config.client_limits(access);
    let transport = match HubTransport::accept_granting(stream, None, limits, access.into()) {
        Ok(t) => t,
        Err(_) => {
            tracing::debug!("WebSocket handshake failed");
            return Ok(());
        }
    };
    let max_incoming = transport.peer_max_incoming();
    let token = grant.name.clone();
    let link = PeerLink::new(transport, access, shared.config.peer_timeout);
    #[cfg(feature = "team")]
    let link = {
        let mut link = link;
        link.live = Some(shared.members.connected(id, grant));
        link
    };
    let info = PeerInfo {
        token,
        access,
        addr,
        connected: SystemTime::now(),
        max_incoming,
    };
    if let Err(e) = project.connect(Box::new(link), info) {
        // Unloaded in the meantime; the client reconnects.
        tracing::info!(project = %project.id(), error = %e, "connection dropped");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_request_head() {
        let head = b"GET /projects/film%2Da?token=a%20b&x HTTP/1.1\r\nHost: nas\r\nUpgrade: WebSocket\r\nAuthorization: Bearer t\r\n\r\n";
        let r = Request::parse(head).unwrap();
        assert_eq!(r.method, "GET");
        assert_eq!(r.path, "/projects/film-a");
        assert_eq!(r.query("token"), Some("a b"));
        assert_eq!(r.query("x"), Some(""));
        assert_eq!(r.header("authorization"), Some("Bearer t"));
        assert!(r.is_websocket());
        assert_eq!(r.head_len, head.len());
        assert!(Request::parse(b"garbage\r\n\r\n").is_none());
        assert!(Request::parse(b"GET / SPDY/3\r\n\r\n").is_none());
    }

    #[test]
    fn percent_decoding() {
        assert_eq!(percent_decode("a%2Fb"), "a/b");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz"), "%zz");
        assert_eq!(percent_decode("a+b"), "a b");
    }
}
