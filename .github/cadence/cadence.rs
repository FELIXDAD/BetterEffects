//! Test-only record of the system presentation events and corresponding source frames.
use core::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

static SERIAL: AtomicU64 = AtomicU64::new(0);
static VIEW: AtomicU64 = AtomicU64::new(0);
static START: OnceLock<Instant> = OnceLock::new();
static EVENTS: Mutex<std::vec::Vec<(u64, u64, u64, u64, u64, u64, u64)>> = Mutex::new(std::vec::Vec::new());

pub fn us(t: Instant) -> u64 {
    t.saturating_duration_since(*START.get_or_init(Instant::now)).as_micros() as u64
}

pub fn record(kind: u64, a: u64, b: u64, c: u64, d: u64, e: u64) {
    let now = us(Instant::now());
    EVENTS.lock().unwrap().push((kind, now, a, b, c, d, e));
}

pub fn begin() -> u64 {
    let serial = SERIAL.fetch_add(1, Relaxed) + 1;
    VIEW.store(serial, Relaxed);
    serial
}

pub fn take() -> u64 {
    VIEW.swap(0, Relaxed)
}

pub fn stop() {
    use std::io::Write;
    let file = std::env::var_os("BAE_CADENCE").unwrap();
    let mut out = std::io::BufWriter::new(std::fs::File::create(file).unwrap());
    for (kind, at, a, b, c, d, e) in EVENTS.lock().unwrap().iter() {
        writeln!(out,"{kind}\t{at}\t{a}\t{b}\t{c}\t{d}\t{e}").unwrap();
    }
    out.flush().unwrap();
}

#[cfg(windows)]
pub fn dxgi(chain: &windows::Win32::Graphics::Dxgi::IDXGISwapChain3, id: u64) {
    use windows::Win32::Graphics::Dxgi::DXGI_FRAME_STATISTICS;
    fn sample(chain: &windows::Win32::Graphics::Dxgi::IDXGISwapChain3) {
        let mut stats = DXGI_FRAME_STATISTICS::default();
        match unsafe { chain.GetFrameStatistics(&mut stats) } {
            Ok(()) => record(4, stats.PresentCount as u64, stats.PresentRefreshCount as u64,
                stats.SyncRefreshCount as u64, stats.SyncQPCTime as u64, 0),
            Err(error) => record(5, error.code().0 as u64, 0, 0, 0, 0),
        }
    }
    let count = unsafe { chain.GetLastPresentCount() }.unwrap_or_default();
    record(3, id, count as u64, 0, 0, 0);
    sample(chain);
    // The observer blocks on the compositor itself. It cannot wake the app.
    static WATCH: OnceLock<()> = OnceLock::new();
    WATCH.get_or_init(|| {
        let copy = chain.clone();
        let _ = std::thread::spawn(move || {
            #[link(name = "dwmapi")]
            extern "system" { fn DwmFlush() -> i32; }
            let mut last = Instant::now();
            let mut early = 0;
            while unsafe { DwmFlush() } == 0 {
                sample(&copy);
                if last.elapsed().as_millis() < 2 { early += 1; } else { early = 0; }
                if early >= 4 { break; }
                last = Instant::now();
            }
        });
    });
}
