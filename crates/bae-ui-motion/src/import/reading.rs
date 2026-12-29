//! Files are read on a thread: a slow disk, or a decoder that does not answer, does not hold
//! the window up. What is there at once is used at once, in the same frame; the rest when it
//! comes. Until then the Project panel shows a row for each file with the colour bars of
//! footage that is not there. The row is not in the project: nothing of the file is known, and
//! a guess would be undone, saved and shared like the truth.

use std::sync::mpsc;
use std::time::Duration;

use bae_ui::{PanelContext, tr};

/// How long the window waits for files, as an app resource: tests, which look at the project
/// right after an import, have more of it.
#[derive(Clone, Copy, Debug)]
pub struct ReadingPatience(pub Duration);

/// What nobody notices.
const SOON: Duration = Duration::from_millis(if cfg!(test) { 60_000 } else { 80 });

/// Files that are being read.
pub(crate) struct Reading {
    /// What the Project panel shows of them.
    rows: Vec<String>,
    /// Goes on with what was read; `false`: nothing is there yet.
    go_on: Box<dyn FnMut(&mut PanelContext<'_>) -> bool + Send>,
}

impl std::fmt::Debug for Reading {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Reading").field(&self.rows).finish()
    }
}

/// What shows that the files are being read, when it takes a while.
pub(crate) enum Shown {
    /// Rows of the Project panel.
    Rows(Vec<String>),
    /// A word in the status bar: they are for items that are there already.
    Notice(String),
}

/// `work` on a thread, then `then` with what it returns: now, or in a later frame.
pub(crate) fn read<T: Send + 'static>(
    cx: &mut PanelContext<'_>,
    shown: Shown,
    work: impl FnOnce() -> T + Send + 'static,
    then: impl FnOnce(&mut PanelContext<'_>, T) + Send + 'static,
) {
    let (send, result) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("bae-read-footage".into())
        .spawn(move || {
            let _ = send.send(work());
            bae_gpu::warm_up::request_redraw();
        });
    if let Err(error) = spawned {
        crate::dialogs::alert(cx, tr("Import File"), error.to_string());
        return;
    }
    let patience = cx.resources.get::<ReadingPatience>();
    match result.recv_timeout(patience.map_or(SOON, |p| p.0)) {
        Ok(read) => return then(cx, read),
        Err(mpsc::RecvTimeoutError::Disconnected) => return,
        Err(mpsc::RecvTimeoutError::Timeout) => {}
    }
    let rows = match shown {
        Shown::Rows(rows) => rows,
        Shown::Notice(name) => {
            cx.notice(tr("Reading “{file}”…").replace("{file}", &name));
            Vec::new()
        }
    };
    let mut then = Some(then);
    let go_on = move |cx: &mut PanelContext<'_>| match result.try_recv() {
        Ok(read) => {
            if let Some(then) = then.take() {
                then(cx, read);
            }
            true
        }
        Err(mpsc::TryRecvError::Empty) => false,
        Err(mpsc::TryRecvError::Disconnected) => true,
    };
    let session = crate::common::session(cx.resources);
    session.lock().reading.push(Reading {
        rows,
        go_on: Box::new(go_on),
    });
}

/// The names of the files being read, for the Project panel.
pub(crate) fn rows(reading: &[Reading]) -> Vec<String> {
    reading.iter().flat_map(|r| r.rows.clone()).collect()
}

/// Goes on with what is there now (each frame). What belongs to a project that is not open any
/// more went with its session.
pub(crate) fn poll(cx: &mut PanelContext<'_>) {
    let session = crate::common::session(cx.resources);
    let mut reading = std::mem::take(&mut session.lock().reading);
    if reading.is_empty() {
        return;
    }
    reading.retain_mut(|r| !(r.go_on)(cx));
    let mut s = session.lock();
    // (One that went on may have begun another.)
    reading.append(&mut s.reading);
    s.reading = reading;
}
