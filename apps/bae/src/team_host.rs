//! The sync worker owns the server. A cancelled save prompt never starts a
//! listener. Closing the last worker also stops the server and flushes data.
use bae_hub::{Access, HubConfig, RunningHub, TokenConfig};
use bae_platform::{
    AppDirs,
    connections::{Error, HUB_PORT, Peer},
    invitation::{host, routes},
};
use bae_sync::SyncError;
use std::io::{self, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

/// Read the adapter list again at bind time. A saved address is never
/// allowed to authorize listening on a public or wildcard interface.
fn available() -> Vec<IpAddr> {
    let (lan, vpn) = routes::interfaces(&bae_platform::system::addresses());
    let mut list = Vec::new();
    if let Some(ip) = lan.first() {
        list.push(*ip);
    }
    if let Some(ip) = vpn.first() {
        list.push(*ip);
    }
    list.extend(
        lan.into_iter()
            .skip(1)
            .chain(vpn.into_iter().skip(1))
            .take(3 - list.len()),
    );
    list
}

/// Reserve no port until the owner actually accepts opening the document.
pub(crate) fn prepare(dirs: &AppDirs, previous: Option<&Peer>) -> Result<Peer, Error> {
    let identity = host::Identity::local()?;
    if previous.is_some_and(|p| !p.hosted || p.fingerprint != identity.fingerprint) {
        return Err(Error::Keychain);
    }
    let addresses: Vec<_> = available()
        .into_iter()
        .map(|ip| SocketAddr::new(ip, HUB_PORT).to_string())
        .collect();
    if addresses.is_empty() {
        return Err(Error::Unavailable);
    }
    let mut peer = Peer::new(addresses, identity.fingerprint);
    peer.hosted = true;
    peer.host_dir = Some(dirs.data.join("shared"));
    Ok(peer)
}

struct Incoming(host::Connection);

impl Read for Incoming {
    fn read(&mut self, data: &mut [u8]) -> io::Result<usize> {
        self.0.read(data)
    }
}

impl Write for Incoming {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0.write(data)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

impl bae_sync::HubStream for Incoming {
    fn socket(&self) -> &TcpStream {
        self.0.get_ref()
    }
}

#[derive(Default)]
pub(crate) struct Server(Arc<Mutex<Option<RunningHub>>>);

impl Server {
    pub(crate) fn ensure(
        &self,
        peer: &Peer,
        project: &str,
        owner: Option<&str>,
    ) -> Result<(), SyncError> {
        if !peer.hosted {
            return Ok(());
        }
        let failed = || SyncError::Hub("cannot start private sharing".into());
        let mut active = self.0.lock().map_err(|_| failed())?;
        if active.is_some() {
            return Ok(());
        }
        let id = bae_hub::ProjectId::new(project).map_err(|_| failed())?;
        let root = peer.host_dir.as_ref().ok_or_else(failed)?;
        let mut config = HubConfig::new(root.join(id.as_str()));
        config.tokens.push(TokenConfig {
            name: "owner".into(),
            token: owner.ok_or_else(failed)?.to_owned(),
            access: Access::Write,
            projects: Some(vec![project.to_owned()]),
        });
        let identity = host::Identity::local().map_err(|_| failed())?;
        if identity.fingerprint != peer.fingerprint {
            return Err(failed());
        }
        let allowed = available();
        let sockets: Vec<_> = peer
            .addresses
            .iter()
            .filter_map(|s| s.parse::<SocketAddr>().ok())
            .filter(|s| allowed.contains(&s.ip()) && s.port() == HUB_PORT)
            .filter_map(|s| TcpListener::bind(s).ok())
            .collect();
        let accept = Arc::new(move |stream| {
            identity
                .accept(stream)
                .map(|s| Box::new(Incoming(s)) as Box<dyn bae_sync::HubStream>)
        });
        *active = Some(bae_hub::start_secure(config, sockets, accept).map_err(|_| failed())?);
        let weak = Arc::downgrade(&self.0);
        *peer.retire.lock().map_err(|_| failed())? = Some(Arc::new(move || {
            let state = weak.upgrade().ok_or(Error::Missing)?;
            let mut active = state.lock().map_err(|_| Error::Unavailable)?;
            let host = active.as_mut().ok_or(Error::Missing)?;
            host.retire_local().map_err(|_| Error::Settings)
        }));
        Ok(())
    }
}

#[cfg(test)]
pub(crate) fn wrap_test_peer(s: host::Connection) -> Box<dyn bae_sync::HubStream> {
    Box::new(Incoming(s))
}
