//! Preferences ▸ Memory & CPU: who has how much of the graphics card's memory, looked at
//! once a second while the page is open.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use bae_media::memory::Shares;

/// The page it is on.
pub const PAGE: &str = "memory_cpu";

/// How often it is looked at.
const EVERY: Duration = Duration::from_secs(1);

/// What BAE holds, and who has the rest of a card with memory of its own.
type Seen = (Option<u64>, Option<Shares>);

#[derive(Default)]
pub struct CardMemory {
    asked: Option<Instant>,
    /// (Asking takes tens of milliseconds: not on the window's thread.)
    seen: Arc<Mutex<Option<Seen>>>,
}

impl CardMemory {
    /// The page is there: its lines, each a placeholder and its text.
    pub fn lines(
        &mut self,
        ctx: &egui::Context,
        media: Option<&bae_media::MediaLibrary>,
    ) -> Vec<(&'static str, String)> {
        if self.asked.is_none_or(|at| at.elapsed() >= EVERY) {
            self.asked = Some(Instant::now());
            let (seen, ctx) = (self.seen.clone(), ctx.clone());
            let look = move || {
                let own = bae_media::gpu_memory().map(|memory| memory.used);
                let shares = bae_media::memory::shares(&plug_ins());
                *seen.lock().unwrap_or_else(PoisonError::into_inner) = Some((own, shares));
                ctx.request_repaint();
            };
            // (Without a thread the last figures stay.)
            _ = std::thread::Builder::new()
                .name("bae-card-memory".into())
                .spawn(look);
        }
        ctx.request_repaint_after(EVERY);
        let footage = media.map(|media| media.cache().stats().bytes);
        let rendered = bae_media::memory::rendered().bytes();
        let seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        lines(seen.clone(), rendered, footage)
    }

    /// The page closed: next time it is looked at once more before anything is shown.
    pub fn closed(&mut self) {
        if self.asked.take().is_some() {
            self.seen = Arc::default();
        }
    }
}

/// The processes of BAE's plug-ins: those that draw, and those that stay.
fn plug_ins() -> Vec<u32> {
    let mut all = bae_aex::effect::processes();
    all.extend(bae_aex::stay::processes());
    all
}

fn lines(seen: Option<Seen>, rendered: u64, footage: Option<u64>) -> Vec<(&'static str, String)> {
    let gb = |bytes: u64| format!("{:.1} GB", bytes as f64 / (1_u64 << 30) as f64);
    let known = |bytes: Option<u64>| bytes.map_or_else(|| "—".to_owned(), gb);
    let (own, shares) = seen.unwrap_or_default();
    let of = |what: fn(&Shares) -> u64| known(shares.as_ref().map(what));
    let mut others = of(|shares| shares.others);
    if let Some((name, bytes)) = shares.as_ref().and_then(|shares| shares.most.as_ref()) {
        others = format!("{others} ({name}: {})", gb(*bytes));
    }
    vec![
        (
            "<GpuMemoryOfBAE>",
            known(shares.as_ref().map(|shares| shares.bae).or(own)),
        ),
        ("<GpuMemoryRendered>", gb(rendered)),
        ("<GpuMemoryFootage>", known(footage)),
        ("<GpuMemoryPlugins>", of(|shares| shares.plugins)),
        ("<GpuMemoryOthers>", others),
        ("<GpuMemoryFree>", of(|shares| shares.free)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everybody_has_a_line() {
        let gib = 1_u64 << 30;
        let shares = Shares {
            bae: 3 * gib,
            plugins: gib / 2,
            others: 5 * gib / 2,
            most: Some(("chrome".into(), 6 * gib / 5)),
            free: 2 * gib,
        };
        let texts = |seen, footage| {
            let lines = lines(seen, gib / 2, footage);
            lines.into_iter().map(|line| line.1).collect::<Vec<_>>()
        };
        assert_eq!(
            texts(Some((Some(4 * gib), Some(shares))), Some(gib)),
            [
                "3.0 GB",
                "0.5 GB",
                "1.0 GB",
                "0.5 GB",
                "2.5 GB (chrome: 1.2 GB)",
                "2.0 GB"
            ]
        );
        // A Mac's graphics memory is the system's; before the first look nothing is known.
        assert_eq!(
            texts(Some((Some(4 * gib), None)), None)[..3],
            ["4.0 GB", "0.5 GB", "—"]
        );
        assert_eq!(texts(None, None)[0], "—");
    }
}
