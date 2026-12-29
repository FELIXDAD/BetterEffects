//! The system's video decoder does not answer ([`bae_media::system_decoder_is_silent`]): the
//! user hears of it once, in one sentence; the pictures come all the same.

use std::time::{Duration, Instant};

use bae_ui::{PanelContext, tr};

/// A notice is gone from the status bar after this at the latest.
const SHOWN: Duration = Duration::from_secs(30);

/// What the user was told.
#[derive(Debug, Default)]
pub(crate) struct SystemDecoder {
    told: Option<Instant>,
    silent: bool,
}

/// Each frame; `silent`: how it is now.
pub(crate) fn tell_of_decoder(ctx: &egui::Context, cx: &mut PanelContext<'_>, silent: bool) {
    let dialogs = crate::dialogs::shared(cx.resources);
    let mut dialogs = dialogs.lock();
    let known = &mut dialogs.system_decoder;
    if std::mem::replace(&mut known.silent, silent) == silent {
        return;
    }
    if silent {
        if known.told.is_none() {
            known.told = Some(Instant::now());
            cx.notice(tr(
                "The system's video decoder does not answer: the processor decodes videos until you restart the computer.",
            ));
        }
        return;
    }
    // It answers after all: what is said is not so any more, and what could not be read can.
    if known.told.is_some_and(|at| at.elapsed() < SHOWN) {
        cx.notice("");
    }
    crate::footage_status::FootageStatus::shared(ctx).try_again();
}
