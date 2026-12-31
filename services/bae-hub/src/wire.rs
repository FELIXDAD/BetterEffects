//! A single stream for HTTP routing and the subsequent WebSocket upgrade.
use rustls::{ServerConfig, ServerConnection};
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Instant;

pub(crate) struct Wire {
    pub socket: TcpStream,
    pub deadline: Option<Instant>,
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
            deadline: None,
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
        loop {
            if let Some(tls) = self.tls.as_mut() {
                match tls.reader().read(buf) {
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                    result => return result,
                }
            }
            // Only the initial blocking handshake needs to send a reply
            // before reading. In duplex mode never wait on a full send queue.
            if let Some(end) = self.deadline {
                self.flush()?;
                self.socket.set_read_timeout(Some(remaining(end)?))?;
            }
            let Some(tls) = self.tls.as_mut() else {
                return self.socket.read(buf);
            };
            if tls.read_tls(&mut self.socket)? == 0 {
                return tls.reader().read(buf);
            }
            tls.process_new_packets().map_err(io::Error::other)?;
        }
    }
}

fn remaining(end: Instant) -> io::Result<std::time::Duration> {
    end.checked_duration_since(Instant::now())
        .ok_or(io::ErrorKind::TimedOut.into())
}

impl Write for Wire {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.flush()?;
        match self.tls.as_mut() {
            Some(tls) => tls.writer().write(buf),
            None => self.socket.write(buf),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        if let Some(tls) = self.tls.as_mut() {
            while tls.wants_write() {
                if let Some(end) = self.deadline {
                    self.socket.set_write_timeout(Some(remaining(end)?))?;
                }
                if tls.write_tls(&mut self.socket)? == 0 {
                    return Err(io::ErrorKind::WriteZero.into());
                }
            }
        }
        Ok(())
    }
}
