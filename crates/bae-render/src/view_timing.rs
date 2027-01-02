//! Optional viewport CPU tracing. One record per redraw, including redraws
//! without an available surface. Render-worker spans may overlap the UI thread.
//! Nested spans (mesh inside execute, evaluate inside UI) are not additive.
use std::io::Write;
use std::sync::{
    LazyLock, Mutex,
    atomic::{AtomicU64, Ordering},
};
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
#[repr(usize)]
pub enum Phase {
    Ui,
    Evaluate,
    Bounds,
    Pick,
    Render,
    Execute,
    Mesh,
    Finish,
    Submit,
    Wait,
    Window,
    Present,
    CyclesScene,
    CyclesIpc,
    CyclesConvert,
    CyclesShown,
    Draws,
    RasterShown,
}
use Phase::*;
const N: usize = RasterShown as usize + 1;
const HEADER: &str = "elapsed_us,frame_us,acquire_us,ui_us,eval_us,bounds_us,pick_us,render_us,execute_us,mesh_us,finish_us,submit_us,wait_us,window_us,present_us,scene_us,ipc_us,convert_us,shown,draws,raster,presented";

struct Trace {
    start: Instant,
    file: Mutex<std::fs::File>,
    totals: [AtomicU64; N],
}
static TRACE: LazyLock<Option<Trace>> = LazyLock::new(|| {
    let path = std::env::var_os("BAE_VIEW_TIMING")?;
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .ok()?;
    writeln!(file, "{HEADER}").ok()?;
    Some(Trace {
        start: Instant::now(),
        file: Mutex::new(file),
        totals: std::array::from_fn(|_| AtomicU64::new(0)),
    })
});

#[must_use]
pub struct Span(Option<(&'static AtomicU64, Instant)>);

impl Drop for Span {
    fn drop(&mut self) {
        if let Some((sum, start)) = self.0 {
            sum.fetch_add(start.elapsed().as_nanos() as u64, Ordering::Relaxed);
        }
    }
}

#[inline]
pub fn span(phase: Phase) -> Span {
    Span(
        TRACE
            .as_ref()
            .map(|t| (&t.totals[phase as usize], Instant::now())),
    )
}

pub fn count(phase: Phase, amount: usize) {
    if let Some(t) = TRACE.as_ref() {
        t.totals[phase as usize].fetch_add(amount as u64, Ordering::Relaxed);
    }
}

pub fn finish_frame(frame: Duration, acquire: Duration, presented: bool) {
    let Some(t) = TRACE.as_ref() else { return };
    let mut row = format!(
        "{},{},{}",
        t.start.elapsed().as_micros(),
        frame.as_micros(),
        acquire.as_micros()
    );
    for (i, total) in t.totals.iter().enumerate() {
        use std::fmt::Write as _;
        let n = total.swap(0, Ordering::Relaxed);
        let _ = write!(
            row,
            ",{}",
            if i < CyclesShown as usize {
                n / 1000
            } else {
                n
            }
        );
    }
    if let Ok(mut file) = t.file.lock() {
        let _ = writeln!(file, "{row},{}", u8::from(presented));
    }
}
