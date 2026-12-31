//! The listening socket (`services/bae-hub/README.md` lists the routes).
//!
//! Each incoming connection gets a short-lived thread that peeks at the HTTP
//! request head without consuming it. Plain HTTP requests (health, info, status,
//! project list) are answered there. A WebSocket request for
//! `/projects/<id>` is authenticated and routed here, then the untouched socket
//! goes to `bae_sync::HubTransport::accept_granting` for the handshake (the
//! same WebSocket code the clients use; the response tells the client its
//! access level) and the connection is attached to the project's relay.

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime};

use bae_sync::HubTransport;
use serde_json::json;

use crate::auth::{Auth, AuthError, Grant, token_from_request};
use crate::config::{Access, HubConfig};
use crate::error::HubError;
use crate::link::PeerLink;
use crate::project::{PeerInfo, ProjectId};
use crate::registry::Registry;
use crate::wire::Wire;

/// Path prefix of the WebSocket sync endpoint: `/projects/<id>`.
pub const SYNC_PREFIX: &str = "/projects/";

/// Request heads larger than this are refused.
const MAX_HEAD: usize = 16 * 1024;
/// Time a client has to send its request head.
const HEAD_TIMEOUT: Duration = Duration::from_secs(10);
/// Connections being set up at once; more are dropped (cheap flood guard).
const MAX_PENDING: usize = 128;

pub(crate) struct Shared {
    pub tls: Option<Arc<rustls::ServerConfig>>,
    pub config: Arc<HubConfig>,
    pub auth: Auth,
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

/// Accept connections until `shared.stopping` is set (the stopper then makes
/// one connection to wake this loop).
pub(crate) fn accept_loop(listener: TcpListener, shared: Arc<Shared>) {
    for conn in listener.incoming() {
        if shared.stopping.load(Ordering::Acquire) {
            break;
        }
        let stream = match conn {
            Ok(s) => s,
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
        let shared = shared.clone();
        let spawned = std::thread::Builder::new()
            .name("hub-conn".into())
            .spawn(move || {
                let _guard = PendingGuard(&shared.pending);
                if let Ok(addr) = stream.peer_addr() {
                    handle(stream, addr, &shared);
                }
            });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "cannot start a connection thread");
        }
    }
}

/// A parsed request head.
#[derive(Debug)]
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
        let text = std::str::from_utf8(head).ok()?;
        let mut lines = text.split("\r\n");
        let mut first = lines.next()?.split(' ');
        let method = first.next()?.to_owned();
        let target = first.next()?;
        if !first.next()?.starts_with("HTTP/1.") {
            return None;
        }
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let query = query
            .split('&')
            .filter(|kv| !kv.is_empty())
            .map(|kv| {
                let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
                (percent_decode(k), percent_decode(v))
            })
            .collect();
        let headers = lines
            .take_while(|l| !l.is_empty())
            .filter_map(|l| {
                let (n, v) = l.split_once(':')?;
                Some((n.trim().to_ascii_lowercase(), v.trim().to_owned()))
            })
            .collect();
        Some(Request {
            method,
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

/// Keep the head and any over-read bytes for the WebSocket handshake.
fn peek_head(stream: &mut Wire) -> io::Result<Option<Vec<u8>>> {
    let mut buf = vec![0u8; MAX_HEAD];
    let mut used = 0usize;
    while used < MAX_HEAD {
        let n = stream.read(&mut buf[used..])?;
        if n == 0 {
            return Ok(None);
        }
        let start = used.saturating_sub(3);
        used += n;
        if let Some(end) = buf[start..used].windows(4).position(|w| w == b"\r\n\r\n") {
            buf.truncate(used);
            let head = buf[..start + end + 4].to_vec();
            stream.replay = io::Cursor::new(buf);
            return Ok(Some(head));
        }
    }
    Err(io::Error::other("request head too large"))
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

    fn write(&self, stream: &mut Wire) -> io::Result<()> {
        let reason = match self.status {
            200 => "OK",
            201 => "Created",
            409 => "Conflict",
            400 => "Bad Request",
            401 => "Unauthorized",
            403 => "Forbidden",
            404 => "Not Found",
            405 => "Method Not Allowed",
            426 => "Upgrade Required",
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
            tracing::error!(error = %e, "request failed");
        }
        Reply::error(status, e.to_string())
    }
}

fn handle(stream: TcpStream, addr: SocketAddr, shared: &Shared) {
    let deadline = Instant::now() + HEAD_TIMEOUT;
    let _ = stream.set_nodelay(true);
    if stream.set_read_timeout(Some(HEAD_TIMEOUT)).is_err()
        || stream.set_write_timeout(Some(HEAD_TIMEOUT)).is_err()
    {
        return;
    }
    // Docker's loopback liveness probe has no credentials, routes or upgrades.
    let mut first = [0];
    let probe = shared.tls.is_some()
        && addr.ip().is_loopback()
        && matches!(stream.peek(&mut first), Ok(1))
        && first[0] == b'G';
    let tls = if probe { None } else { shared.tls.clone() };
    let Ok(mut stream) = Wire::new(stream, tls) else {
        return;
    };
    stream.deadline = Some(deadline);
    let head = match peek_head(&mut stream) {
        Ok(Some(h)) => h,
        Ok(None) => return,
        Err(e) => {
            tracing::debug!(%addr, error = %e, "no request");
            return;
        }
    };
    stream.deadline = None;
    let Some(req) = Request::parse(&head) else {
        return answer(stream, head.len(), Reply::error(400, "malformed request"));
    };
    if probe && (req.path != "/healthz" || req.is_websocket()) {
        return;
    }
    if req.method == "PUT" && req.path == "/v1/projects" {
        return answer(stream, req.head_len, create(&req, shared));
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
    let reply = match req.path.as_str() {
        "/healthz" => Reply::text(200, "ok\n"),
        "/v1/info" => info(shared),
        "/v1/status" => status(&req, shared),
        "/v1/projects" => projects(&req, shared),
        _ => Reply::error(404, "no such endpoint"),
    };
    answer(stream, req.head_len, reply);
}

/// Consume the request head, write `reply`, close.
fn answer(mut stream: Wire, head_len: usize, reply: Reply) {
    let mut head = vec![0u8; head_len];
    // Read what was only peeked, so closing does not reset the connection
    // before the client has read the reply.
    let _ = stream.read_exact(&mut head);
    let _ = reply.write(&mut stream);
    stream.finish();
}

fn authenticate(req: &Request, shared: &Shared) -> Result<Grant, Reply> {
    let token = token_from_request(req.header("authorization"), req.query("token"));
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

/// Keep the protocol and on-disk ID portable even for a Unicode project name.
fn project_id(name: &str) -> Option<ProjectId> {
    if name.is_empty() || name.len() > 255 || name.chars().any(char::is_control) {
        return None;
    }
    ProjectId::new(name)
        .ok()
        .or_else(|| ProjectId::new(&blake3::hash(name.as_bytes()).to_hex()).ok())
}

/// Exclusive creation must happen here, never by trusting the client's list.
fn create(req: &Request, shared: &Shared) -> Reply {
    let grant = match authenticate(req, shared) {
        Ok(g) => g,
        Err(r) => return r,
    };
    let name = req.query("name").unwrap_or_default().trim();
    let Some(id) = project_id(name) else {
        return Reply::error(400, "invalid project name");
    };
    if grant.access_to(&id) != Some(Access::Write) {
        return Reply::error(403, "write access required");
    }
    let dir = shared.config.projects_dir().join(id.as_str());
    match std::fs::create_dir(&dir) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            return Reply::error(409, "project already exists");
        }
        Err(_) => return Reply::error(500, "cannot create project"),
        Ok(()) => {}
    }
    if name != id.as_str()
        && crate::private::write(&dir.join("display-name"), name.as_bytes()).is_err()
    {
        let _ = std::fs::remove_file(dir.join("display-name"));
        let _ = std::fs::remove_dir(&dir);
        return Reply::error(500, "cannot store project name");
    }
    Reply::json(201, json!({"id": id.as_str(), "name": name}))
}

fn projects(req: &Request, shared: &Shared) -> Reply {
    let grant = match authenticate(req, shared) {
        Ok(g) => g,
        Err(r) => return r,
    };
    if req.query("compact") == Some("1") {
        let after = req.query("after").unwrap_or_default();
        let list = match shared
            .registry
            .page(after, 501, |id| grant.access_to(id).is_some())
        {
            Ok(list) => list,
            Err(e) => return e.into(),
        };
        let projects: Vec<_> = list
            .iter()
            .take(500)
            .map(|(p, modified)| {
                let file = shared
                    .config
                    .projects_dir()
                    .join(&p.id)
                    .join("display-name");
                let name = std::fs::symlink_metadata(&file)
                    .ok()
                    .filter(|m| m.is_file() && m.len() <= 255)
                    .and_then(|_| std::fs::read_to_string(file).ok())
                    .filter(|n| project_id(n).is_some_and(|id| id.as_str() == p.id))
                    .unwrap_or_else(|| p.id.clone());
                json!({"id":p.id,"name":name,"modified":modified,"peers":p.peers.len()})
            })
            .collect();
        return Reply::json(
            200,
            json!({"projects":projects,"more": list.len()>500,"writable":grant.access==Access::Write}),
        );
    }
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
    stream: Wire,
    addr: SocketAddr,
    req: &Request,
    id: &str,
    shared: &Shared,
) -> Result<(), (Wire, Reply)> {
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
    // Older clients may still create a project on first connect. New
    // clients reserve names explicitly, and must never resurrect a deletion.
    let existing = req.query("existing") == Some("1");
    // A server can grant guests read access alongside signed-in writers.
    // Ask for credentials before opening a previously writable copy as a guest.
    if existing
        && access == Access::Read
        && req.query("write") == Some("1")
        && token_from_request(req.header("authorization"), req.query("token")).is_none()
    {
        return Err((stream, Reply::error(401, "sign in to edit")));
    }
    if existing && !shared.config.projects_dir().join(id.as_str()).is_dir() {
        return Err((stream, HubError::NoSuchProject(id.to_string()).into()));
    }
    let project = match shared
        .registry
        .open(&id, !existing && access == Access::Write)
    {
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
        Err(e) => {
            tracing::debug!(%addr, error = %e, "WebSocket handshake failed");
            return Ok(());
        }
    };
    let max_incoming = transport.peer_max_incoming();
    let link = PeerLink::new(transport, access, shared.config.peer_timeout);
    let info = PeerInfo {
        token: grant.name.clone(),
        access,
        addr,
        connected: SystemTime::now(),
        max_incoming,
    };
    if let Err(e) = project.connect(Box::new(link), info) {
        // Unloaded in the meantime; the client reconnects.
        tracing::info!(project = %project.id(), %addr, error = %e, "connection dropped");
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
