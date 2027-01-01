//! Parameters passed to the hub by the desktop or standalone application.
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::time::Duration;

use bae_sync::HubLimits;
use serde::{Deserialize, Serialize};

use crate::error::HubError;

/// Default TCP port of the hub.
pub const DEFAULT_PORT: u16 = 7341;
/// What a connection may do with a project.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Access {
    /// Receive everything; edits sent by the client are dropped.
    Read,
    /// Receive and send edits; may create projects.
    Write,
}

impl Access {
    pub fn as_str(self) -> &'static str {
        match self {
            Access::Read => "read",
            Access::Write => "write",
        }
    }
}

/// What the handshake response tells the client (`x-bae-access`).
impl From<Access> for bae_sync::Access {
    fn from(access: Access) -> Self {
        match access {
            Access::Read => bae_sync::Access::Read,
            Access::Write => bae_sync::Access::Write,
        }
    }
}

/// Access granted to connections without a token.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Anonymous {
    /// A token is required (default).
    #[default]
    None,
    Read,
    Write,
}

impl Anonymous {
    pub fn access(self) -> Option<Access> {
        match self {
            Anonymous::None => None,
            Anonymous::Read => Some(Access::Read),
            Anonymous::Write => Some(Access::Write),
        }
    }
}

// These types can reach a panic report. They include user-supplied paths,
// addresses and the legacy fixed tokens.
macro_rules! redacted {
    ($($name:ident),+) => {$(
        impl std::fmt::Debug for $name {
            fn fmt(&self, out: &mut std::fmt::Formatter<'_>)->std::fmt::Result {
                out.debug_struct(stringify!($name)).finish_non_exhaustive()
            }
        }
    )+};
}
redacted!(TokenConfig, HubConfig);

/// One team token (`[[token]]` in `hub.toml`).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TokenConfig {
    /// Shown in the status API instead of the secret.
    pub name: String,
    pub token: String,
    pub access: Access,
    /// Projects this token may open; `None` (or `"*"` in the list) means all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projects: Option<Vec<String>>,
}

/// Everything the hub needs to run.
#[derive(Clone)]
pub struct HubConfig {
    pub listen: SocketAddr,
    /// Holds `hub.toml` and `projects/<id>/`.
    pub data_dir: PathBuf,
    pub tokens: Vec<TokenConfig>,
    pub anonymous: Anonymous,
    /// `None`: keep projects loaded until shutdown.
    pub idle_unload: Option<Duration>,
    /// Drop connections that sent nothing for this long (clients say `Hello`
    /// every few seconds, so silence means a dead link, e.g. a sleeping laptop).
    /// Counted in bytes: a large message that takes longer to upload is fine.
    pub peer_timeout: Duration,
    /// How often a project relay polls its connections right after traffic...
    pub active_tick: Duration,
    /// ...backing off to this while they are quiet (worst-case added latency).
    pub quiet_tick: Duration,
    /// Poll interval while a project has no connections (presence expiry,
    /// reopening a failed project directory). Writes the store held back are not
    /// left waiting for it: they are flushed as soon as the last client leaves.
    pub empty_tick: Duration,
    /// A project relay writes to its project directory at most this often
    /// (spec 4.5: a few hundred milliseconds for shared-folder peers), so a drag
    /// that reaches the hub as dozens of updates per second becomes a few
    /// appends per second. Clients still get every update at once.
    pub store_send_interval: Duration,
    /// Limits of client connections (`bae_sync::HubLimits`, spec 3.1): the
    /// largest message, flow control (the relay holds document data back while
    /// more than `max_backlog` waits for a client, and goes on once it read
    /// that), the hard cap on what waits for one client, the stall timeout.
    /// Read-only connections take less, see `read_only_max_incoming`.
    pub limits: HubLimits,
    /// Largest message a read-only connection may send (its
    /// `HubLimits::max_incoming`, at most `limits.max_incoming`), so a
    /// read-only token cannot make the hub take in messages as large as
    /// writers may send, which it would only drop. Default 16 MiB.
    ///
    /// Not smaller: what a viewer must send grows too. Its `Hello` holds a
    /// version vector per document, about 11 bytes per (document, Loro peer)
    /// pair, and every editing session adds a peer to the documents it edits
    /// (about 95 000 pairs per MiB). And viewers edit locally: a session that
    /// does not know it is read-only (`SessionConfig::send_data`) sends those
    /// edits after every `Hello` of the hub and every reconnect. This build's
    /// clients learn this limit in the handshake (`x-bae-max-incoming`, at
    /// most `max_message_mib`) and skip a document or presence over it
    /// (`SyncError::MessageTooLarge`); a client that does not read the
    /// header (an older build, a hand-written handshake) with more than this
    /// in one document is dropped every time it connects. A viewer whose
    /// `Hello` is over it cannot connect at all: its session's pump fails
    /// (`SyncError::MessageTooLarge` without a document) and `Connection`
    /// retries with backoff.
    /// Clients that know their token is read-only (`GET /v1/status`) set
    /// `send_data = false` and never send data at all.
    pub read_only_max_incoming: usize,
}

impl HubConfig {
    /// Defaults for `data_dir`, without tokens.
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        HubConfig {
            listen: SocketAddr::from((Ipv4Addr::UNSPECIFIED, DEFAULT_PORT)),
            data_dir: data_dir.into(),
            tokens: Vec::new(),
            anonymous: Anonymous::None,
            idle_unload: Some(Duration::from_secs(600)),
            peer_timeout: Duration::from_secs(60),
            active_tick: Duration::from_millis(1),
            quiet_tick: Duration::from_millis(10),
            empty_tick: Duration::from_millis(500),
            store_send_interval: Duration::from_millis(300),
            limits: HubLimits::default(),
            read_only_max_incoming: 16 << 20,
        }
    }

    /// The limits of a client connection with `access`.
    pub fn client_limits(&self, access: Access) -> HubLimits {
        match access {
            Access::Write => self.limits,
            Access::Read => HubLimits {
                max_incoming: self.read_only_max_incoming.min(self.limits.max_incoming),
                ..self.limits
            },
        }
    }

    /// Check the settings (tokens long enough and unique, names present, limits
    /// not zero and fitting together).
    pub fn validate(&self) -> Result<(), HubError> {
        let l = &self.limits;
        let mib = |n: usize| n.div_ceil(1 << 20);
        for (name, zero) in [
            ("max_message_mib", l.max_message == 0 || l.max_incoming == 0),
            // 0 would hold back document data whenever a single byte waits:
            // it works, but only as a misconfiguration.
            ("max_backlog_mib", l.max_backlog == 0),
            ("max_unsent_mib", l.max_unsent == 0),
            ("stall_timeout_secs", l.stall_timeout.is_zero()),
            (
                "read_only_max_message_kib",
                self.read_only_max_incoming == 0,
            ),
        ] {
            if zero {
                return Err(HubError::Config(format!("limits: {name} must not be 0")));
            }
        }
        // Clients connect with the default limits.
        let clients_take = HubLimits::default().max_incoming;
        if l.max_message > clients_take {
            return Err(HubError::Config(format!(
                "limits: max_message_mib ({} MiB) is more than clients take ({} MiB): \
                 they would refuse such messages and get them again after every reconnect",
                mib(l.max_message),
                mib(clients_take)
            )));
        }
        let held_back = l.max_message.saturating_add(l.max_backlog);
        if l.max_unsent < held_back {
            return Err(HubError::Config(format!(
                "limits: max_unsent_mib ({} MiB) must be at least max_message_mib + \
                 max_backlog_mib ({} MiB), what may wait for a client that flow control \
                 held back; leave it out to get 2 x max_message_mib + max_backlog_mib",
                l.max_unsent >> 20,
                mib(held_back)
            )));
        }
        for (i, t) in self.tokens.iter().enumerate() {
            if t.name.trim().is_empty() {
                return Err(HubError::Config(format!("token #{} has no name", i + 1)));
            }
            if t.token.len() < MIN_TOKEN_LEN {
                return Err(HubError::Config(format!(
                    "token {:?} is shorter than {MIN_TOKEN_LEN} characters",
                    t.name
                )));
            }
            if self.tokens[..i].iter().any(|o| o.token == t.token) {
                return Err(HubError::Config(format!(
                    "token {:?} has the same secret as another token",
                    t.name
                )));
            }
        }
        Ok(())
    }

    /// The directory that holds one directory per project.
    pub fn projects_dir(&self) -> PathBuf {
        self.data_dir.join("projects")
    }
}

/// Shorter secrets are rejected (guessable on a LAN).
pub const MIN_TOKEN_LEN: usize = 16;

/// A fresh random token (64 hex digits, 244 random bits).
pub fn generate_token() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}
