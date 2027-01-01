//! A preferred template may be on an offline drive. Show the blank document
//! first and never wait for the OS to interrupt a blocked read, even at exit.

use std::path::PathBuf;
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

use crate::document::{Document, ReadProject};

type Loaded = anyhow::Result<ReadProject>;

pub(super) struct Template {
    generation: u64,
    revision: u64,
    state: State,
}

enum State {
    Pending(PathBuf),
    Reading(Instant, mpsc::Receiver<Loaded>),
}

impl Template {
    pub fn new(doc: &Document, path: PathBuf) -> Self {
        Self {
            generation: doc.generation(),
            revision: doc.stage().revision(),
            state: State::Pending(path),
        }
    }

    pub fn deadline(&self) -> Option<Instant> {
        match self.state {
            State::Pending(_) => None,
            State::Reading(deadline, _) => Some(deadline),
        }
    }

    // Even an edit followed by Undo takes precedence over a late template.
    fn still_blank(&self, doc: &Document) -> bool {
        self.generation == doc.generation()
            && self.revision == doc.stage().revision()
            && doc.location().is_none()
            && !doc.saving_current_project()
            && !doc.is_dirty()
            && doc.origin().is_none()
            && doc.sharing().is_none()
    }

    fn poll(&mut self, now: Instant, wake: impl FnOnce() + Send + 'static) -> Option<Loaded> {
        match &mut self.state {
            State::Pending(path) => {
                let file = std::mem::take(path);
                let (tx, rx) = mpsc::channel();
                let spawn = std::thread::Builder::new()
                    .name("bae-template".into())
                    .spawn(move || {
                        // Repeated New Project while a share is down must not
                        // leave an unbounded number of blocked threads.
                        static READER: Mutex<()> = Mutex::new(());
                        let read = match READER.try_lock() {
                            Ok(_guard) => Document::load_template(&file).map(ReadProject::from),
                            Err(_) => Err(anyhow::anyhow!("template reader busy")),
                        };
                        if tx.send(read).is_ok() {
                            wake();
                        }
                    });
                if let Err(error) = spawn {
                    return Some(Err(error.into()));
                }
                self.state = State::Reading(now + Duration::from_secs(3), rx);
                None
            }
            State::Reading(deadline, _) if now >= *deadline => {
                Some(Err(anyhow::anyhow!("template read timed out")))
            }
            State::Reading(_, rx) => match rx.try_recv() {
                Ok(read) => Some(read),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err(anyhow::anyhow!("template reader stopped")))
                }
            },
        }
    }
}

impl super::Shell {
    pub(super) fn poll_template(&mut self) {
        let Some(job) = &mut self.template else {
            return;
        };
        if self.reading.is_some() || !job.still_blank(&self.document) {
            self.template = None;
            return;
        }
        if self.ui_passes == 0 {
            return;
        }
        let proxy = self.proxy.clone();
        let Some(result) = job.poll(Instant::now(), move || {
            let _ = proxy.send_event(super::UserEvent::Repaint {
                delay: Duration::ZERO,
            });
        }) else {
            return;
        };
        self.template = None;
        match result {
            Ok(read) => {
                self.document.replace(read);
                crate::view_state::project_opened(
                    &mut self.app,
                    &self.document,
                    &mut self.workspace,
                );
                self.after_file_command(true, None);
            }
            Err(error) => {
                // Formatting a file error can itself stat the inaccessible path.
                tracing::warn!("project template not loaded: {error:#}");
                self.set_notice(crate::i18n::tr("Could not open the template.").to_owned());
            }
        }
        self.request_redraw();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bae_ui::Invocation;

    #[test]
    fn template_read_stops_waiting_even_if_the_worker_can_still_send() {
        let doc = Document::new(None);
        let mut job = Template::new(&doc, "Slow.aep".into());
        let (tx, rx) = mpsc::channel();
        let limit = Instant::now() + Duration::from_secs(3);
        job.state = State::Reading(limit, rx);
        assert!(job.poll(limit - Duration::from_millis(1), || {}).is_none());
        assert!(job.poll(limit, || {}).unwrap().is_err());
        drop(job);
        assert!(tx.send(Err(anyhow::anyhow!("late"))).is_err());
        assert!(!doc.is_dirty());
    }

    #[test]
    fn template_read_yields_to_edits_and_replacement() {
        let mut doc = Document::new(None);
        let job = Template::new(&doc, "Layout.bae".into());
        assert!(job.still_blank(&doc));
        doc.new_project();
        assert!(!job.still_blank(&doc));
        let next = Template::new(&doc, "Layout.bae".into());
        assert!(next.still_blank(&doc));
        let _ = doc.run(&Invocation::with_params(
            "prim.create",
            serde_json::json!({"path":"/Keep","prim_type":"Comp"}),
        ));
        assert!(doc.is_dirty());
        assert!(!next.still_blank(&doc));
        let _ = doc.run(&Invocation::new(bae_ui::action::ids::UNDO));
        assert!(doc.stage().prim(&"/Keep".parse().unwrap()).is_none());
        assert!(!next.still_blank(&doc));
    }

    #[test]
    fn template_read_wakes_the_window_with_an_untitled_copy() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Source.bae");
        let mut source = Document::new(None);
        let _ = source.run(&Invocation::with_params(
            "prim.create",
            serde_json::json!({"path":"/Card","prim_type":"Comp"}),
        ));
        source.save_as(&path).unwrap();
        let mut doc = Document::new(None);
        let mut job = Template::new(&doc, path);
        let (tx, rx) = mpsc::channel();
        let now = Instant::now();
        assert!(job.poll(now, move || tx.send(()).unwrap()).is_none());
        assert_eq!(job.deadline(), Some(now + Duration::from_secs(3)));
        rx.recv_timeout(Duration::from_secs(10)).unwrap();
        doc.replace(job.poll(now, || {}).unwrap().unwrap());
        assert!(doc.location().is_none());
        assert!(doc.stage().prim(&"/Card".parse().unwrap()).is_some());
    }
}
