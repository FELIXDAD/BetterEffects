from pathlib import Path
src=Path('apps/bae/src/document.rs')
anchor='    fn create(doc: &mut Document, path: &str) {'
s=src.read_text()
assert s.count(anchor)==1
src.write_text(s.replace(anchor,Path('tools/ci/native_document.rs').read_text()+anchor))
host=Path('apps/bae/src/team_host.rs')
host.write_text(host.read_text()+"""
#[cfg(test)]
pub(crate) fn wrap_test_peer(s: host::Connection) -> Box<dyn bae_sync::HubStream> { Box::new(Incoming(s)) }
""")
# Replace only the virtual adapters' TCP destination, after address policy
# validation. Both listeners are ephemeral and strictly local to this job.
tls=Path('crates/bae-platform/src/invitation/tls.rs')
s=tls.read_text()
anchor='        let Ok(raw) = TcpStream::connect_timeout(&addr, left) else {'
assert s.count(anchor)==1
tls.write_text(s.replace(anchor,'''        let addr=match addr.ip().to_string().as_str() {
            "192.168.252.253" | "100.79.252.253" => std::net::SocketAddr::from(([127,0,0,1],addr.port())),
            _ => addr,
        };
'''+anchor))
