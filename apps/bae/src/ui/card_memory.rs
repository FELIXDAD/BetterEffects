//! Preferences ▸ Memory & CPU: who has how much of the graphics card's memory, looked at
//! once a second while the page is open.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use bae_media::memory::Shares;
use bae_ui::settings::MemoryBar;

use crate::i18n::tr;

/// The page it is on.
pub const PAGE: &str = "memory_cpu";

/// How often it is looked at.
const EVERY: Duration = Duration::from_secs(1);

/// The active settings and their effective limit at the time of the sample.
#[derive(Clone, Copy, Default)]
struct Usage {
    used: u64,
    total: u64,
    percent: u32,
    limit: u64,
}

type Seen = (Option<Usage>, Option<Shares>);

#[derive(Default)]
pub struct CardMemory {
    asked: Option<Instant>,
    /// (Asking takes tens of milliseconds: not on the window's thread.)
    seen: Arc<Mutex<Option<Seen>>>,
}

impl CardMemory {
    /// The page is there: its bar.
    pub fn bar(
        &mut self,
        ctx: &egui::Context,
        media: Option<&bae_media::MediaLibrary>,
    ) -> MemoryBar {
        if self.asked.is_none_or(|at| at.elapsed() >= EVERY) {
            self.asked = Some(Instant::now());
            let (seen, ctx) = (self.seen.clone(), ctx.clone());
            let look = move || {
                let own = bae_media::gpu_memory().map(|memory| {
                    let percent = bae_media::memory::max_percent();
                    Usage {
                        used: memory.used,
                        total: memory.total,
                        percent,
                        limit: memory.share_now(percent),
                    }
                });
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
        let footage = media.map_or(0, |media| media.cache().stats().bytes);
        let rendered = bae_media::memory::rendered().bytes();
        let seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        bar(seen.clone().unwrap_or_default(), rendered, footage)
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
    let stay = bae_aex::stay::processes();
    all.extend(stay.into_iter().map(|(process, _)| process));
    all
}

fn bar((own, shares): Seen, rendered: u64, footage: u64) -> MemoryBar {
    let amount = |name: &str, bytes: u64| format!("{name}: {:.1} GiB", MemoryBar::gib(0, bytes));
    let Usage {
        used,
        total,
        percent,
        limit,
    } = own.unwrap_or_default();
    let mut of_bae = format!(
        "{}\n{}",
        amount(tr("Drawn layers"), rendered),
        amount(tr("Decoded footage"), footage)
    );
    if total != 0 {
        let label = tr("BAE budget now ({n}% setting)").replace("{n}", &percent.to_string());
        let left = MemoryBar::gib(limit, total.saturating_sub(limit));
        of_bae.push_str(&format!(
            "\n{}\n{}: {left:.1} GiB\n{}",
            amount(tr("Total reported by the system"), total),
            tr("Left for the system and other uses"),
            amount(&label, limit)
        ));
    }
    let bae = |bytes| (bae_platform::APP_NAME.to_owned(), bytes, of_bae);
    let Some(shares) = shares else {
        // (Of the system's memory nobody says who has how much for graphics.)
        let parts = if total == 0 {
            Vec::new()
        } else {
            vec![bae(used)]
        };
        let free = None;
        return MemoryBar { total, parts, free };
    };
    let most = shares.most.as_ref();
    let most = most.map_or_else(String::new, |(name, bytes)| {
        amount(&tr("Most: {program}").replace("{program}", name), *bytes)
    });
    MemoryBar {
        total,
        parts: vec![
            bae(shares.bae),
            (tr("Plug-ins").to_owned(), shares.plugins, String::new()),
            (tr("Other programs").to_owned(), shares.others, most),
        ],
        free: Some((tr("Free").to_owned(), shares.free)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_budget_is_not_the_percentage_of_the_advertised_capacity() {
        let mib = 1u64 << 20;
        let usage = Usage {
            used: 370 * mib,
            total: 1960 * mib,
            percent: 95,
            limit: 1680 * mib / 100 * 92,
        };
        let details = bar((Some(usage), None), 0, 0);
        let text = &details.parts[0].2;
        for value in ["1.9 GiB", "0.4 GiB", "1.5 GiB", "95%"] {
            assert!(text.contains(value), "{text}");
        }
    }

    #[test]
    fn everybody_has_a_part_of_the_bar() {
        let gib = 1_u64 << 30;
        let shares = Shares {
            bae: 3 * gib,
            plugins: gib / 2,
            others: 5 * gib / 2,
            most: Some(("chrome".into(), 6 * gib / 5)),
            free: 2 * gib,
        };
        let usage = Usage {
            used: 3 * gib,
            total: 8 * gib,
            percent: 80,
            limit: 9 * gib / 2,
        };
        let seen = (Some(usage), Some(shares));
        let whole = bar(seen, gib / 2, gib);
        assert_eq!(whole.total, 8 * gib);
        let bytes: Vec<u64> = whole.parts.iter().map(|part| part.1).collect();
        assert_eq!(bytes, [3 * gib, gib / 2, 5 * gib / 2]);
        assert_eq!(whole.free.map(|free| free.1), Some(2 * gib));
        assert!(whole.parts[0].2.contains("1.0 GiB") && whole.parts[2].2.contains("chrome"));
        // The configured share and the effective budget are different from
        // the size and occupancy of the card. Only BAE has this setting.
        assert!(whole.parts[0].2.contains("80%"));
        assert!(whole.parts[0].2.contains("4.5 GiB"));
        assert!(!whole.parts[2].2.contains('%'));
        // A Mac's graphics memory is the system's; before the first look nothing is known.
        let mac = bar(
            (
                Some(Usage {
                    used: 4 * gib,
                    total: 10 * gib,
                    ..usage
                }),
                None,
            ),
            0,
            0,
        );
        assert!(mac.parts[0].2.contains("4.5 GiB"));
        assert_eq!((mac.parts.len(), mac.free), (1, None));
        assert_eq!(bar((None, None), 0, 0), MemoryBar::default());
    }
}
