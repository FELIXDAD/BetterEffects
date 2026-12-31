//! Link model on the I/O thread only. No artificial sleeps on the UI thread.
use crate::{Message, SyncError, Transport};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::time::{Duration, Instant};
pub static CUT: AtomicU64 = AtomicU64::new(0);
pub static CLOSED: AtomicU64 = AtomicU64::new(0);
pub static HOLD: AtomicBool = AtomicBool::new(false);
pub static LOST: AtomicU64 = AtomicU64::new(0);
pub static BYTES: AtomicU64 = AtomicU64::new(0);
pub static PACKETS: AtomicU64 = AtomicU64::new(0);
pub static RETRIED: AtomicU64 = AtomicU64::new(0);
pub static MAX: AtomicU64 = AtomicU64::new(0);
pub fn shaped() -> bool {
    std::env::var_os("PACE").is_some()
}
pub(crate) struct Link {
    start: u64,
    slow: bool,
    seed: u64,
}
impl Link {
    pub(crate) fn new() -> Self {
        Self {
            start: CUT.load(SeqCst),
            slow: shaped(),
            seed: 78341291,
        }
    }
    fn check(&self) -> Result<(), SyncError> {
        if self.start != CUT.load(SeqCst) {
            Err(SyncError::Closed)
        } else {
            Ok(())
        }
    }
    fn flight(&mut self, m: &Message) -> Result<(), SyncError> {
        self.check()?;
        let n = m.encoded_len() as u64;
        BYTES.fetch_add(n, SeqCst);
        MAX.fetch_max(n, SeqCst);
        if !self.slow {
            return Ok(());
        }
        // 1460 payload bytes per packet. Model reliable retransmission with
        // one extra RTT per affected 250 kB bandwidth-delay window.
        let mut extra = 0;
        let mut retries = 0;
        let mut bytes = n;
        while bytes > 0 {
            let window = bytes.min(250000);
            let mut lost = false;
            for _ in 0..window.div_ceil(1460) {
                PACKETS.fetch_add(1, SeqCst);
                self.seed ^= self.seed << 13;
                self.seed ^= self.seed >> 7;
                self.seed ^= self.seed << 17;
                if self.seed % 50 == 0 {
                    lost = true;
                    retries += 1;
                }
            }
            bytes -= window;
            if lost {
                extra += 200;
            }
        }
        RETRIED.fetch_add(retries, SeqCst);
        let end = Instant::now()
            + Duration::from_millis(100 + extra)
            + Duration::from_secs_f64((n + 1460 * retries) as f64 / 1_250_000.);
        while Instant::now() < end {
            self.check()?;
            std::thread::sleep(
                end.saturating_duration_since(Instant::now())
                    .min(Duration::from_millis(25)),
            );
        }
        self.check()
    }
    pub(crate) fn send(&mut self, t: &mut impl Transport, m: Message) -> Result<(), SyncError> {
        if HOLD.load(SeqCst) && matches!(&m, Message::Updates { .. } | Message::Snapshot { .. }) {
            LOST.fetch_add(1, SeqCst);
            return Ok(());
        }
        self.flight(&m)?;
        t.send(m)
    }
    pub(crate) fn recv(&mut self, t: &mut impl Transport) -> Result<Option<Message>, SyncError> {
        let r = self.check().and_then(|_| t.recv()).and_then(|m| {
            if let Some(v) = &m {
                self.flight(v)?;
            }
            Ok(m)
        });
        if self.start != CUT.load(SeqCst) {
            CLOSED.fetch_add(1, SeqCst);
            return Err(SyncError::Closed);
        }
        r
    }
}

// An initial log write, queued snapshot or appended tuple is not a replacement.
pub static REPLACED: AtomicU64 = AtomicU64::new(0);
pub static SKIPPED: AtomicBool = AtomicBool::new(false);
pub(crate) fn root_outcome(client: &str, doc: &crate::DocKey, result: &str, bytes: usize) {
    if client == "artist0" && doc == &crate::DocKey::sublayer(&bae_model::SublayerId::root()) {
        eprintln!(
            "ROOT_LOG {result} bytes={bytes} worker={:?}",
            std::thread::current().name()
        );
        if result == "replaced" {
            REPLACED.fetch_add(1, SeqCst);
        } else {
            SKIPPED.store(true, SeqCst);
        }
    }
}
