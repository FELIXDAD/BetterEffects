//! A single stream for HTTP routing and the subsequent WebSocket upgrade.
use rustls::{ServerConfig, ServerConnection, Stream};
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;

pub(crate) struct Wire {
    pub socket: TcpStream,
    pub replay: io::Cursor<Vec<u8>>,
    tls: Option<Box<ServerConnection>>,
}

impl Wire {
    pub fn new(socket: TcpStream, tls: Option<Arc<ServerConfig>>) -> io::Result<Self> {
        let tls = tls
            .map(ServerConnection::new)
            .transpose()
            .map_err(io::Error::other)?
            .map(Box::new);
        Ok(Self {
            socket,
            tls,
            replay: io::Cursor::default(),
        })
    }

    pub fn finish(&mut self) {
        if let Some(tls) = self.tls.as_mut() {
            tls.send_close_notify();
            let _ = self.flush();
        }
        let _ = self.socket.shutdown(std::net::Shutdown::Write);
    }
}

impl bae_sync::HubStream for Wire {
    fn socket(&self) -> &TcpStream {
        &self.socket
    }
}

impl Read for Wire {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.replay.read(buf)?;
        if n != 0 {
            return Ok(n);
        }
        match self.tls.as_deref_mut() {
            Some(tls) => Stream::new(tls, &mut self.socket).read(buf),
            None => self.socket.read(buf),
        }
    }
}

impl Write for Wire {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self.tls.as_deref_mut() {
            Some(tls) => Stream::new(tls, &mut self.socket).write(buf),
            None => self.socket.write(buf),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match self.tls.as_deref_mut() {
            Some(tls) => Stream::new(tls, &mut self.socket).flush(),
            None => self.socket.flush(),
        }
    }
}
