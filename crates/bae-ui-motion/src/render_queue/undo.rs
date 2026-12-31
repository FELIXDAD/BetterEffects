//! Queue edits join the author's local undo order. Capture just the touched
//! rows, never a project copy, a running worker, or a synchronized command.
use super::*;

#[derive(Debug)]
enum Change {
    Added(u64),
    Removed(usize, Box<QueueItem>),
    Edited(Box<QueueItem>),
}

impl Change {
    fn id(&self) -> u64 {
        match self {
            Self::Added(id) => *id,
            Self::Removed(_, item) | Self::Edited(item) => item.id,
        }
    }
}

#[derive(Debug)]
pub struct QueueStep(Vec<Change>);

/// The queue hands completed UI commands to the document without making
/// the render worker take a document lock. The editor drains before the
/// next command and on the regular document pump.
#[derive(Clone, Debug, Default)]
pub struct QueueEdits(Arc<Mutex<Vec<QueueStep>>>, Arc<AtomicBool>);

impl QueueEdits {
    pub fn pending(&self) -> bool {
        self.1.load(Ordering::Acquire)
    }
    pub fn take(&self) -> Vec<QueueStep> {
        if !self.pending() {
            return Vec::new();
        }
        let mut pending = self.0.lock().unwrap();
        self.1.store(false, Ordering::Release);
        std::mem::take(&mut *pending)
    }
}

#[derive(Debug, Default)]
pub(super) struct History {
    edits: Option<QueueEdits>,
    grouped: bool,
}

impl History {
    // All operations under the same queue guard (e.g. the new item,
    // its optional template and its automatically chosen file) are one step.
    pub(super) fn begin(&mut self) {
        self.grouped = false;
    }

    fn record(&mut self, make: impl FnOnce() -> Change, editing: Option<u64>) {
        let Some(edits) = &self.edits else { return };
        let mut pending = edits.0.lock().unwrap();
        if self.grouped
            && let Some(step) = pending.last_mut()
        {
            if editing.is_none_or(|id| !step.0.iter().any(|op| op.id() == id)) {
                step.0.push(make());
            }
        } else {
            pending.push(QueueStep(vec![make()]));
            edits.1.store(true, Ordering::Release);
            self.grouped = true;
        }
    }

    pub(super) fn added(&mut self, id: u64) {
        self.record(|| Change::Added(id), None);
    }
    pub(super) fn removed(&mut self, index: usize, item: QueueItem) {
        self.record(|| Change::Removed(index, Box::new(item)), None);
    }
    pub(super) fn editing(&mut self, item: &QueueItem) {
        self.record(|| Change::Edited(Box::new(item.clone())), Some(item.id));
    }
    pub(super) fn edited(&mut self, item: QueueItem) {
        let id = item.id;
        self.record(|| Change::Edited(Box::new(item)), Some(id));
    }
    pub(super) fn reset(&mut self) {
        if let Some(edits) = &self.edits {
            drop(edits.take());
        }
        self.grouped = false;
    }
}

impl SharedRenderQueue {
    /// Scratch queues and the Open Project worker do not record steps.
    pub fn record_edits(&self) -> QueueEdits {
        let edits = QueueEdits::default();
        self.lock().history.edits = Some(edits.clone());
        edits
    }
}

impl QueueStep {
    /// The inverse of an add is removal of that stable ID. A settings
    /// change swaps the editable fields only. Rendering never creates a
    /// step, and undoing a prior edit cannot restart a completed job.
    pub fn swap(&mut self, shared: &SharedRenderQueue) -> bool {
        let mut queue = shared.lock();
        if self.0.iter().any(|op| {
            queue.batch.contains(&op.id())
                || queue
                    .items
                    .iter()
                    .any(|it| it.id == op.id() && matches!(it.status, ItemStatus::Rendering { .. }))
        }) {
            return false;
        }
        self.0.reverse();
        for change in &mut self.0 {
            let at = queue.items.iter().position(|it| it.id == change.id());
            match change {
                Change::Added(_) => {
                    if let Some(i) = at {
                        *change = Change::Removed(i, Box::new(queue.items.remove(i)));
                    }
                }
                Change::Removed(index, _) => {
                    let i = (*index).min(queue.items.len());
                    let id = change.id();
                    if let Change::Removed(_, mut item) =
                        std::mem::replace(change, Change::Added(id))
                    {
                        clean(&mut item);
                        queue.items.insert(i, *item);
                    }
                }
                Change::Edited(old) => {
                    if let Some(i) = at {
                        let item = &mut queue.items[i];
                        clean(old);
                        std::mem::swap(&mut item.status, &mut old.status);
                        std::mem::swap(&mut item.started, &mut old.started);
                        std::mem::swap(&mut item.log_file, &mut old.log_file);
                        std::mem::swap(&mut item.written, &mut old.written);
                        std::mem::swap(&mut item.cancel, &mut old.cancel);
                        if matches!(old.status, ItemStatus::Done { .. }) {
                            old.post_render = PostRender::None;
                        }
                        std::mem::swap(item, old.as_mut());
                    }
                }
            }
        }
        queue.changed();
        true
    }
}

fn clean(item: &mut QueueItem) {
    for output in &mut item.outputs {
        output.replace_agreed = None;
    }
    if matches!(item.status, ItemStatus::Done { .. }) {
        item.post_render = PostRender::None;
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::comp_info;
    use super::*;

    #[test]
    fn queue_undo_keeps_finished_jobs_and_does_not_restore_overwrite_permission() {
        let queue = SharedRenderQueue::default();
        let edits = queue.record_edits();
        let id = queue.lock().add(&comp_info("/c", "C"), Path::new("out"));
        let [mut add]: [QueueStep; 1] = edits.take().try_into().unwrap();
        {
            let mut q = queue.lock();
            q.item_mut(id).unwrap().outputs[0].set_picked(Path::new("test.mov"));
            q.item_mut(id).unwrap().render = true;
        }
        let [mut edit]: [QueueStep; 1] = edits.take().try_into().unwrap();
        {
            let mut q = queue.lock();
            assert!(q.begin());
            q.take_next(&|_| Some(30)).unwrap();
            q.report_progress(id, 2, 6);
        }
        assert!(!edit.swap(&queue));
        let done = ItemStatus::Done {
            first: "test.mov".into(),
            files: 1,
            seconds: 0.1,
            warnings: vec![],
        };
        queue.lock().worker_item(id).unwrap().written = vec!["test.mov".into()];
        queue.lock().set_status(id, done.clone());
        assert!(!edits.pending());
        assert!(edit.swap(&queue));
        assert_eq!(queue.lock().items[0].status, done);
        assert!(add.swap(&queue));
        assert!(queue.lock().items.is_empty());
        assert!(add.swap(&queue));
        assert!(edit.swap(&queue));
        let q = queue.lock();
        assert_eq!(q.items[0].status, done);
        assert_eq!(q.items[0].outputs[0].output, "test.mov");
        assert!(q.items[0].outputs[0].replace_agreed.is_none());
        assert_eq!(q.queued(), 0);
        assert!(!edits.pending());
    }
}
