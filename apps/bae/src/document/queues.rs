//! Only the solo queue travels in the file. Presence and edits carry no paths.
use super::{Document, Path, PathBuf, Project};
use bae_ui_motion::SharedRenderQueue;
use bae_ui_motion::render_queue::{QueueEdits, QueueSnapshot, QueueStep, RenderQueue};
use serde_json::Value;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

const FIELD: &str = "render_queue";
const PERSONAL: &str = "personal_render_queues";

fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf29ce484222325, |v, b| {
        (v ^ u64::from(b)).wrapping_mul(0x100000001b3)
    })
}

/// Prepared by Open Project's existing worker, before publishing any rows.
pub(super) struct Prepared {
    field: String,
    contents: Option<Box<RenderQueue>>,
}

impl Prepared {
    pub(super) fn read(project: &Project, folder: bool) -> Self {
        let fields = &project.manifest.extra;
        let mut field = String::from(FIELD);
        while fields.contains_key(&format!("{field}-v1")) {
            field.push_str("-v1");
        }
        let Some(value) = fields.get(&field) else {
            return Self {
                field,
                contents: RenderQueue::from_ae(&project.stage).map(Box::new),
            };
        };
        let contents = {
            let path = project.location().unwrap_or(Path::new(""));
            let base = if folder {
                path
            } else {
                path.parent().unwrap_or(Path::new(""))
            };
            let mut queue = Box::<RenderQueue>::default();
            if queue.restore_record(value, base) {
                Some(queue)
            } else {
                // A later edit must leave the entire opaque value intact.
                field.push_str("-v1");
                None
            }
        };
        Self { field, contents }
    }
}

#[derive(Clone, Debug)]
struct Local {
    id: u64,
    path: PathBuf,
    written: Arc<Mutex<Option<u64>>>,
}

impl Local {
    // Never overwrite an unreadable personal file. Keep the same sibling
    // across sessions, including after a later upgrade of that sibling.
    fn read(mut self) -> (Self, Option<RenderQueue>) {
        let mut queue = RenderQueue::default();
        loop {
            let next = self.path.with_added_extension("v1");
            let Ok(exists) = next.try_exists() else {
                self.path = next;
                break;
            };
            if !exists {
                match std::fs::read(&self.path) {
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
                    Ok(bytes)
                        if serde_json::from_slice(&bytes)
                            .is_ok_and(|value| queue.restore_record(&value, Path::new(""))) =>
                    {
                        return (self, Some(queue));
                    }
                    _ => {}
                }
            }
            self.path = next;
        }
        (self, None)
    }

    fn write(&self, snapshot: &QueueSnapshot, revision: u64) -> anyhow::Result<()> {
        // A recovery copy can finish later than an explicit Save.
        let mut written = self.written.lock().unwrap();
        if written.is_none_or(|old| old < revision) {
            let value = snapshot.record(Path::new(""))?;
            bae_platform::settings::write_atomic(&self.path, &serde_json::to_vec(&value)?)?;
            *written = Some(revision);
        }
        Ok(())
    }
}

pub(super) struct Queues {
    queue: SharedRenderQueue,
    edits: QueueEdits,
    root: PathBuf,
    wake: Arc<dyn Fn() + Send + Sync>,
    saved: u64,
    since: Instant,
    field: String,
    personal: Option<Local>,
    waiting: Option<Box<RenderQueue>>,
    loading: Option<mpsc::Receiver<(Local, Option<RenderQueue>)>>,
    changed_scope: bool,
    has_record: bool,
}

impl Document {
    pub(crate) fn manages_queue(&self) -> bool {
        self.queues.is_some()
    }

    pub(crate) fn bind_queue(
        &mut self,
        queue: SharedRenderQueue,
        state: &Path,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) {
        self.queues = Some(Queues {
            saved: queue.revision(),
            edits: queue.record_edits(),
            since: Instant::now(),
            queue,
            root: state
                .join("render-queues")
                .join(format!("{:016x}", hash(self.author.as_str()))),
            wake,
            field: FIELD.into(),
            personal: None,
            waiting: None,
            loading: None,
            changed_scope: false,
            has_record: false,
        });
    }

    pub(crate) fn queue_deadline(&self) -> Option<Instant> {
        let q = self.queues.as_ref()?;
        (q.waiting.is_some() && q.loading.is_none()).then(|| q.since + Duration::from_secs(3))
    }

    pub(super) fn queue_edit_label(&self) -> Option<&'static str> {
        self.queues.as_ref()?.edits.label()
    }

    pub(super) fn collect_queue_edits(&mut self) {
        if let Some(q) = &self.queues {
            for step in q.edits.take() {
                self.project
                    .stage
                    .push_private_undo(&self.author, step.label(), step);
            }
        }
    }

    pub(super) fn swap_queue_edit(&mut self, undo: bool) -> Option<bool> {
        let queue = &self.queues.as_ref()?.queue;
        self.project
            .stage
            .replay_private(&self.author, undo, |step: &mut QueueStep| step.swap(queue))
    }

    pub(super) fn poll_queue(&mut self) {
        self.collect_queue_edits();
        let Some(q) = &mut self.queues else { return };
        q.poll();
        if q.waiting.is_some()
            && self
                .sharing
                .as_ref()
                .and_then(super::Sharing::connection)
                .is_none_or(|link| {
                    !link.is_online()
                        && (q.since.elapsed() >= Duration::from_secs(3)
                            || !matches!(link.status().state, super::ConnectionState::Connecting))
                })
        {
            q.online(&self.project, false);
        }
    }

    pub(super) fn queue_copy(&self, independent: bool) -> Option<Copy> {
        self.queues.as_ref()?.copy(independent)
    }
}

impl Queues {
    pub(super) fn revision(&self) -> u64 {
        self.queue.revision()
    }

    pub(super) fn dirty(&self) -> bool {
        self.changed_scope || self.revision() != self.saved
    }

    pub(super) fn open(&mut self, project: &Project, prepared: Prepared) {
        drop(self.edits.take());
        self.queue.lock().clear();
        self.saved = self.revision();
        self.since = Instant::now();
        self.loading = None;
        self.changed_scope = false;
        self.personal = None;
        self.field = prepared.field;
        self.has_record = prepared.contents.is_some();
        self.waiting = prepared.contents;
        if let Some(id) = project.manifest.extra.get(PERSONAL).and_then(Value::as_u64) {
            self.join(id, true);
        } else if project.location().is_none() {
            self.online(project, false);
        }
    }

    // The folder transport polls existing presence files before its first
    // Hello. An offline link and an unconfirmed author are not evidence.
    pub(super) fn online(&mut self, project: &Project, other: bool) {
        if self.loading.is_some() {
            return;
        }
        if other && self.personal.is_none() {
            let path = project
                .location()
                .unwrap_or(Path::new(""))
                .to_string_lossy();
            let id = hash(project.file_identity().unwrap_or(&path));
            let newcomer = self.waiting.take().is_some();
            self.changed_scope = self.has_record && !newcomer;
            self.join(id, newcomer);
        } else if let Some(queue) = self.waiting.take()
            && !other
        {
            self.receive(*queue);
        }
    }

    fn join(&mut self, id: u64, read: bool) {
        let local = Local {
            id,
            path: self.root.join(format!("{id:016x}.json")),
            written: Arc::default(),
        };
        self.personal = Some(local.clone());
        if read {
            let (send, receive) = mpsc::channel();
            self.loading = Some(receive);
            let wake = self.wake.clone();
            std::thread::spawn(move || {
                if send.send(local.read()).is_ok() {
                    wake();
                }
            });
        }
    }

    fn receive(&mut self, queue: RenderQueue) {
        let mut live = self.queue.lock();
        let added = self.revision() != self.saved;
        live.receive(queue);
        if !added {
            self.saved = self.revision();
        }
    }

    pub(super) fn poll(&mut self) {
        if let Some(rx) = &self.loading
            && let Ok((local, queue)) = rx.try_recv()
        {
            self.loading = None;
            if self.personal.is_some() {
                self.personal = Some(local);
            }
            if let Some(queue) = queue {
                self.waiting = None;
                self.receive(queue);
            }
        }
    }

    fn copy(&self, independent: bool) -> Option<Copy> {
        if self.waiting.is_some()
            || self.loading.is_some()
            || !(self.dirty() || self.has_record || self.personal.is_some())
        {
            return None;
        }
        let queue = self.queue.lock();
        Some(Copy {
            field: self.field.clone(),
            revision: self.revision(),
            personal: if independent {
                None
            } else {
                self.personal.clone()
            },
            snapshot: queue.snapshot(),
        })
    }

    pub(super) fn saved(
        &mut self,
        copy: Option<Copy>,
        independent: bool,
        project: &mut Project,
        record: Option<Value>,
    ) {
        if independent {
            self.personal = None;
        }
        let Some(copy) = copy else {
            self.changed_scope |= self.loading.is_some() || self.waiting.is_some();
            return;
        };
        let fields = &mut project.manifest.extra;
        if let Some(local) = &copy.personal {
            fields.insert(PERSONAL.into(), local.id.into());
        } else if let Some(record) = record {
            fields.remove(PERSONAL);
            fields.insert(copy.field, record);
        }
        if copy.personal.is_some() != self.personal.is_some() {
            return;
        }
        self.changed_scope = false;
        self.has_record = true;
        self.saved = copy.revision;
    }
}

#[derive(Clone, Debug)]
pub(super) struct Copy {
    pub(super) field: String,
    revision: u64,
    personal: Option<Local>,
    snapshot: QueueSnapshot,
}

impl Copy {
    pub(super) fn apply(&self, contents: &mut bae_model::ProjectContents, base: &Path) -> bool {
        let fields = &mut contents.manifest_mut().extra;
        let result = if let Some(local) = &self.personal {
            let result = local.write(&self.snapshot, self.revision);
            // The portable record is frozen once another client joins.
            if result.is_ok() {
                fields.insert(PERSONAL.into(), local.id.into());
            }
            result
        } else {
            self.snapshot
                .record(base)
                .map(|record| {
                    fields.remove(PERSONAL);
                    fields.insert(self.field.clone(), record);
                })
                .map_err(anyhow::Error::from)
        };
        if let Err(error) = result {
            tracing::warn!("render queue not saved: {error:#}");
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        AuthorId, ClientId,
        tests::{create, stop, sync_until},
    };
    use super::*;

    fn owner(name: &str, state: &Path) -> (Document, SharedRenderQueue) {
        let mut doc = Document::new(None);
        doc.author = AuthorId::new(name).unwrap();
        let queue = SharedRenderQueue::default();
        doc.bind_queue(queue.clone(), state, Arc::new(|| {}));
        (doc, queue)
    }

    fn add(doc: &Document, queue: &SharedRenderQueue, base: &Path) -> u64 {
        let comp = bae_motion::query::comp_info(doc.stage(), &"/Comp1".parse().unwrap()).unwrap();
        queue.lock().add(&comp, base)
    }

    fn fixture(base: &Path) -> (Document, SharedRenderQueue, PathBuf) {
        let path = base.join("solo.bae");
        let (mut doc, queue) = owner("user:first", base);
        create(&mut doc, "/Comp1");
        add(&doc, &queue, base);
        doc.save_as(&path).unwrap();
        doc.open(&path).unwrap();
        (doc, queue, path)
    }

    // A single measured layout with entirely synthetic settings, including
    // an odd-sized, opaque options field with a nonzero pad byte.
    fn queued_aep(path: &Path, comp: u32) -> Vec<u8> {
        fn chunk(tag: &[u8; 4], data: &[u8]) -> Vec<u8> {
            let mut out = tag.to_vec();
            out.extend((data.len() as u32).to_be_bytes());
            out.extend(data);
            if !data.len().is_multiple_of(2) {
                out.push(0x9b);
            }
            out
        }
        fn list(kind: &[u8; 4], data: Vec<u8>) -> Vec<u8> {
            let mut bytes = kind.to_vec();
            bytes.extend(data);
            chunk(b"LIST", &bytes)
        }
        fn record(data: &[u8]) -> Vec<u8> {
            let mut header = [0; 52];
            header[11] = 1;
            header[16..20].copy_from_slice(&(data.len() as u32).to_be_bytes());
            let mut bytes = chunk(b"lhd3", &header);
            bytes.extend(chunk(b"ldat", data));
            list(b"list", bytes)
        }
        let mut row = [0; 2246];
        row[7] = 1;
        row[8..12].copy_from_slice(&comp.to_be_bytes());
        row[15] = 6;
        row[59] = 1;
        row[61] = 1;
        let mut queue = chunk(b"Rhed", &[0; 20]);
        let mut routes = [0; 24];
        routes[3] = 5;
        queue.extend(chunk(b"Rout", &routes));
        queue.extend(record(&row));
        let mut modules = record(&[0; 128]);
        let mut info = [0; 154];
        info[26..30].copy_from_slice(b"H264");
        info[71] = 24;
        let mut options = chunk(b"Roou", &info);
        options.extend(chunk(b"Ropt", b"\xff\x01\x00"));
        options.extend(chunk(b"Utf8", b"Film"));
        options.extend(chunk(b"Utf8", b"first.mp4"));
        modules.extend(list(b"LOm ", options));
        queue.extend(list(b"LItm", modules));
        let queue = list(b"LRdr", queue);
        let mut file = std::fs::read(path).unwrap();
        let at = file.windows(4).position(|w| w == b"LRdr").unwrap() - 8;
        let len = u32::from_be_bytes(file[at + 4..at + 8].try_into().unwrap()) as usize;
        file.splice(at..at + 8 + len, queue.iter().copied());
        let size = (file.len() - 8) as u32;
        file[4..8].copy_from_slice(&size.to_be_bytes());
        std::fs::write(path, file).unwrap();
        queue
    }

    #[test]
    fn ae_queue_open_is_clean_and_saves_keep_the_source_block_byte_for_byte() {
        use bae_ui_motion::render_queue::ItemStatus;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("two.aep");
        let (mut doc, queue) = owner("user:first", dir.path());
        bae_motion::register_commands(&mut doc.commands);
        for name in ["First", "Second"] {
            let command =
                bae_ui::Invocation::with_params("comp.create", serde_json::json!({"name":name}));
            assert!(matches!(
                doc.run(&command),
                crate::document::Outcome::Changed
            ));
        }
        doc.save_as(&path).unwrap();
        doc.open(&path).unwrap();
        let comp = bae_motion::query::comps(doc.stage())
            .into_iter()
            .find(|p| bae_motion::query::display_name_of(doc.stage(), p) == "Second")
            .unwrap();
        let prim = doc.stage().prim(&comp).unwrap();
        let Some(bae_model::Value::Int(id)) = prim.value(bae_model::AE_ID) else {
            panic!()
        };
        let raw = queued_aep(&path, *id as u32);
        doc.open(&path).unwrap();
        let check = || {
            let live = queue.lock();
            let [item] = live.items() else { panic!() };
            assert_eq!(item.comp_name, "Second");
            assert!(item.render && matches!(item.status, ItemStatus::Done { .. }));
            assert_eq!(item.outputs.len(), 1);
        };
        check();
        assert!(!doc.is_dirty());
        doc.save().unwrap();
        assert!(!doc.is_dirty());
        let bae = dir.path().join("native.bae");
        doc.save_as(&bae).unwrap();
        doc.open(&bae).unwrap();
        doc.pump_sync();
        check();
        assert!(!doc.is_dirty());
        let copy = dir.path().join("back.aep");
        doc.save_as(&copy).unwrap();
        for file in [path, copy] {
            assert!(
                std::fs::read(file)
                    .unwrap()
                    .windows(raw.len())
                    .any(|bytes| bytes == raw)
            );
        }
    }

    #[test]
    fn queue_offline_add_before_the_first_pump_survives_save() {
        let dir = tempfile::tempdir().unwrap();
        let (mut doc, queue, path) = fixture(dir.path());
        add(&doc, &queue, dir.path());
        doc.save().unwrap();
        doc.open(&path).unwrap();
        doc.pump_sync();
        assert_eq!(queue.lock().items().len(), 2);
    }

    #[test]
    fn queue_offline_save_as_carries_the_jobs() {
        let dir = tempfile::tempdir().unwrap();
        let (mut doc, queue, _) = fixture(dir.path());
        let target = dir.path().join("another.bae");
        doc.save_as(&target).unwrap();
        doc.open(&target).unwrap();
        doc.pump_sync();
        assert_eq!(queue.lock().items().len(), 1);
    }

    #[test]
    fn queue_connection_failure_never_blocks_save() {
        let dir = tempfile::tempdir().unwrap();
        let (mut doc, queue, path) = fixture(dir.path());
        doc.share_hub(
            "127.0.0.1:0",
            "test",
            None,
            ClientId::new("one").unwrap(),
            Arc::new(|| {}),
        );
        sync_until(&mut doc, &mut Document::new(None), |_, _| {
            !queue.lock().items().is_empty()
        });
        assert!(!doc.sharing().unwrap().connection().unwrap().is_online());
        add(&doc, &queue, dir.path());
        doc.save().unwrap();
        stop(&mut doc);
        doc.open(&path).unwrap();
        doc.pump_sync();
        assert_eq!(queue.lock().items().len(), 2);
    }

    #[test]
    fn queue_same_login_on_two_installations_is_private() {
        let here = tempfile::tempdir().unwrap();
        let there = tempfile::tempdir().unwrap();
        let id = crate::collab::client_id(Some(here.path()));
        assert_eq!(id, crate::collab::client_id(Some(here.path())));
        let other = crate::collab::client_id(Some(there.path()));
        assert_ne!(id, other);
        let (mut a, qa, path) = fixture(here.path());
        let (mut b, qb) = owner("user:first", there.path());
        a.share(id, Arc::new(|| {})).unwrap();
        sync_until(&mut a, &mut b, |_, _| !qa.lock().items().is_empty());
        b.open(&path).unwrap();
        b.share(other, Arc::new(|| {})).unwrap();
        sync_until(&mut a, &mut b, |a, b| {
            [a, b].iter().all(|d| {
                let q = d.queues.as_ref().unwrap();
                q.personal.is_some() && q.loading.is_none()
            })
        });
        assert_eq!(qa.lock().items().len(), 1);
        assert!(qb.lock().items().is_empty());
        stop(&mut a);
        stop(&mut b);
    }

    #[test]
    fn queue_local_write_failure_leaves_the_portable_field_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let (mut doc, queue, path) = fixture(dir.path());
        doc.pump_sync();
        let q = doc.queues.as_mut().unwrap();
        q.root = path.clone(); // A file cannot contain the local directory.
        q.online(&doc.project, true);
        add(&doc, &queue, dir.path());
        let expected = Project::open(&path).unwrap().manifest.extra[FIELD].clone();
        create(&mut doc, "/StillSaved");
        doc.save().unwrap();
        let saved = Project::open(path).unwrap();
        assert_eq!(saved.manifest.extra[FIELD], expected);
        assert!(saved.stage.has_prim(&"/StillSaved".parse().unwrap()));
        assert!(doc.is_dirty());
    }

    #[test]
    fn queue_undo_interleaves_with_model_edits_and_never_appears_in_activity() {
        use super::super::{HistoryLog, Invocation, Outcome, ids};
        let dir = tempfile::tempdir().unwrap();
        let log = Arc::new(HistoryLog::new());
        let mut doc = Document::new(Some(log.clone()));
        let queue = SharedRenderQueue::default();
        doc.bind_queue(queue.clone(), dir.path(), Arc::new(|| {}));
        let run = |doc: &mut Document, id: &str| {
            assert!(matches!(doc.run(&Invocation::new(id)), Outcome::Changed))
        };
        create(&mut doc, "/Comp1");
        let id = add(&doc, &queue, dir.path());
        create(&mut doc, "/Comp2");
        let model_steps = log.entries().len();
        queue.lock().item_mut(id).unwrap().render = false;
        assert!(queue.lock().remove(id));
        assert_eq!(doc.queue_edit_label(), Some("Delete Output Module"));
        run(&mut doc, ids::UNDO);
        assert!(!queue.lock().items()[0].render);
        run(&mut doc, ids::UNDO);
        assert!(queue.lock().items()[0].render);
        assert_eq!(log.entries().len(), model_steps);
        run(&mut doc, ids::UNDO);
        assert!(doc.stage().prim(&"/Comp2".parse().unwrap()).is_none());
        run(&mut doc, ids::UNDO);
        assert!(queue.lock().items().is_empty());
        for _ in 0..4 {
            run(&mut doc, ids::REDO);
        }
        assert!(queue.lock().items().is_empty());
        assert!(doc.stage().prim(&"/Comp2".parse().unwrap()).is_some());
        run(&mut doc, ids::UNDO);
        assert!(doc.undo_state().1.is_some());
        add(&doc, &queue, dir.path());
        assert!(doc.undo_state().1.is_none());
        doc.clear_undo();
        assert_eq!(doc.undo_state(), (None, None));
    }

    #[test]
    fn queue_undo_respects_author_limit_and_opening_a_new_project() {
        use super::super::{Invocation, Outcome, ids};
        let dir = tempfile::tempdir().unwrap();
        let (mut doc, queue) = owner("user:first", dir.path());
        create(&mut doc, "/Comp1");
        doc.set_undo_limit(1);
        let id = add(&doc, &queue, dir.path());
        queue.lock().item_mut(id).unwrap().render = false;
        doc.pump_sync();
        let other = AuthorId::new("other").unwrap();
        assert!(!doc.stage().can_undo(&other));
        assert!(matches!(
            doc.run(&Invocation::new(ids::UNDO)),
            Outcome::Changed
        ));
        assert!(queue.lock().items()[0].render);
        assert!(doc.undo_state().0.is_none());
        let path = dir.path().join("solo.bae");
        doc.save_as(&path).unwrap();
        queue.lock().remove(id);
        doc.open(&path).unwrap();
        doc.pump_sync();
        assert_eq!(doc.undo_state(), (None, None));
        assert_eq!(queue.lock().items().len(), 1);
    }

    #[test]
    fn queue_progress_alone_does_not_dirty_the_project() {
        let dir = tempfile::tempdir().unwrap();
        let (mut doc, queue) = owner("user:first", dir.path());
        create(&mut doc, "/Comp1");
        doc.save_as(&dir.path().join("solo.bae")).unwrap();
        let id = add(&doc, &queue, dir.path());
        assert!(doc.is_dirty());
        queue.lock().item_mut(id).unwrap().status =
            bae_ui_motion::render_queue::ItemStatus::Rendering { done: 0, total: 10 };
        doc.save().unwrap();
        let state = doc.state();
        queue.lock().report_progress(id, 1, 10);
        queue.lock().report_progress(id, 2, 10);
        assert_eq!(doc.state(), state);
        assert!(!doc.is_dirty());
        queue.lock().clear();
        assert!(doc.is_dirty());
    }

    #[test]
    fn queue_opening_an_old_project_by_another_author_is_clean() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.bae");
        let mut old = Document::new(None);
        create(&mut old, "/Comp1");
        old.save_as(&path).unwrap();
        let (mut doc, queue) = owner("user:other", dir.path());
        doc.open(&path).unwrap();
        doc.pump_sync();
        assert!(queue.lock().items().is_empty());
        assert!(!doc.is_dirty());
    }

    #[test]
    fn queue_opaque_record_and_new_edits_both_survive_two_saves() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("future.bae");
        let mut old = Document::new(None);
        create(&mut old, "/Comp1");
        let opaque = serde_json::json!({"version":99, "blob":[0,1,0]});
        old.project
            .manifest
            .extra
            .insert(FIELD.into(), opaque.clone());
        old.save_as(&path).unwrap();
        let (mut doc, queue) = owner("user:other", dir.path());
        doc.open(&path).unwrap();
        assert!(queue.lock().items().is_empty());
        for n in 1..=2 {
            add(&doc, &queue, dir.path());
            doc.save().unwrap();
            doc.open(&path).unwrap();
            assert!(queue.lock().items().is_empty());
            doc.pump_sync();
            assert_eq!(queue.lock().items().len(), n);
            assert_eq!(doc.project.manifest.extra[FIELD], opaque);
            assert!(!doc.is_dirty());
        }
        let moved = tempfile::tempdir().unwrap();
        let target = moved.path().join("moved.bae");
        std::fs::copy(path, &target).unwrap();
        doc.open(&target).unwrap();
        doc.pump_sync();
        assert!(Path::new(&queue.lock().items()[0].outputs[0].output).starts_with(moved.path()));
    }

    #[test]
    fn queue_first_owner_keeps_their_jobs_and_save_as_makes_them_portable() {
        handoff(true);
    }

    #[test]
    fn queue_second_person_saved_first_and_the_original_owner_closed_without_saving() {
        handoff(false);
    }

    fn handoff(save_original_owner: bool) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("team.bae");
        let (mut a, qa) = owner("user:alice", dir.path());
        create(&mut a, "/Comp1");
        add(&a, &qa, &dir.path().join("alice-only"));
        a.save_as(&path).unwrap();
        let (mut b, qb) = owner("user:bob", dir.path());
        b.open(&path).unwrap();
        b.pump_sync();
        assert_eq!(qb.lock().items().len(), 1);
        a.share(ClientId::new("alice").unwrap(), Arc::new(|| {}))
            .unwrap();
        sync_until(&mut a, &mut b, |a, _| {
            a.sharing()
                .unwrap()
                .connection()
                .is_some_and(|c| c.is_online())
        });
        b.open(&path).unwrap();
        b.share(ClientId::new("bob").unwrap(), Arc::new(|| {}))
            .unwrap();
        sync_until(&mut a, &mut b, |a, b| {
            [a, b].iter().all(|doc| {
                let queues = doc.queues.as_ref().unwrap();
                queues.personal.is_some() && queues.loading.is_none()
            })
        });
        assert_eq!(qa.lock().items().len(), 1);
        assert!(qb.lock().items().is_empty());
        add(&b, &qb, &dir.path().join("bob-only"));
        let original = Project::open(&path).unwrap().manifest.extra[FIELD].clone();
        b.save().unwrap();
        assert_eq!(
            Project::open(&path).unwrap().manifest.extra[FIELD],
            original
        );
        if save_original_owner {
            add(&a, &qa, &dir.path().join("another"));
            a.save().unwrap();
            b.save().unwrap();
        }
        let project = Project::open(&path).unwrap();
        assert!(project.manifest.extra.contains_key(PERSONAL));
        assert_eq!(project.manifest.extra[FIELD], original);
        assert!(stop(&mut a));
        assert!(stop(&mut b));
        for (doc, queue, name) in [(&mut a, qa, "alice-only"), (&mut b, qb, "bob-only")] {
            doc.open(&path).unwrap();
            sync_until(doc, &mut Document::new(None), |d, _| {
                let queues = d.queues.as_ref().unwrap();
                queues.loading.is_none() && queues.waiting.is_none()
            });
            let expected = 1 + usize::from(save_original_owner && name == "alice-only");
            assert_eq!(queue.lock().items().len(), expected);
            assert!(queue.lock().items()[0].outputs[0].output.contains(name));
            let out = dir.path().join(name).join("single.bae");
            std::fs::create_dir_all(out.parent().unwrap()).unwrap();
            doc.save_as(&out).unwrap();
            let solo = Project::open(out).unwrap();
            assert!(!solo.manifest.extra.contains_key(PERSONAL));
            assert_eq!(
                solo.manifest.extra[FIELD]["items"]
                    .as_array()
                    .unwrap()
                    .len(),
                expected
            );
        }
    }

    #[test]
    fn queue_still_loading_keeps_the_file_and_the_unsaved_edit() {
        let dir = tempfile::tempdir().unwrap();
        let (mut doc, queue, path) = fixture(dir.path());
        let original = doc.project.manifest.extra[FIELD].clone();
        let (send, receive) = mpsc::channel();
        let queues = doc.queues.as_mut().unwrap();
        let previous = queues.waiting.take().unwrap();
        queues.loading = Some(receive);
        add(&doc, &queue, dir.path());
        create(&mut doc, "/StillSaved");
        doc.save().unwrap();
        let saved = Project::open(&path).unwrap();
        assert!(saved.stage.has_prim(&"/StillSaved".parse().unwrap()));
        assert_eq!(saved.manifest.extra[FIELD], original);
        assert!(doc.is_dirty());
        let local = Local {
            id: 1,
            path: dir.path().join("user.json"),
            written: Arc::default(),
        };
        send.send((local, Some(*previous))).unwrap();
        doc.pump_sync();
        assert_eq!(queue.lock().items().len(), 2);
        assert!(doc.is_dirty());
        doc.save().unwrap();
        assert!(!doc.is_dirty());
    }

    #[test]
    fn queue_offline_by_choice_or_timeout_delivers_the_existing_rows() {
        for manual in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let (mut doc, queue, path) = fixture(dir.path());
            doc.share(ClientId::new("one").unwrap(), Arc::new(|| {}))
                .unwrap();
            if manual {
                doc.work_offline();
            } else {
                doc.queues.as_mut().unwrap().since -= Duration::from_secs(3);
                assert!(doc.queue_deadline().unwrap() <= Instant::now());
            }
            doc.pump_sync();
            assert_eq!(queue.lock().items().len(), 1);
            assert!(doc.queue_deadline().is_none());
            add(&doc, &queue, dir.path());
            doc.save().unwrap();
            doc.stop_sharing();
            let saved = Project::open(path).unwrap();
            assert_eq!(
                saved.manifest.extra[FIELD]["items"]
                    .as_array()
                    .unwrap()
                    .len(),
                2
            );
        }
    }

    #[test]
    fn queue_corrupt_personal_file_and_stale_autosave_are_safe() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("user.json");
        std::fs::write(&path, b"incomplete").unwrap();
        let local = Local {
            id: 1,
            path: path.clone(),
            written: Arc::default(),
        };
        let (local, loaded) = local.read();
        assert!(loaded.is_none());
        let mut restored = RenderQueue::default();
        let empty = restored.snapshot();
        let (mut doc, queue, _) = fixture(dir.path());
        restored.receive(*doc.queues.take().unwrap().waiting.unwrap());
        local.write(&restored.snapshot(), 2).unwrap();
        local.write(&empty, 1).unwrap();
        assert_eq!(std::fs::read(path).unwrap(), b"incomplete");
        assert!(queue.lock().items().is_empty());
        assert_eq!(local.read().1.unwrap().items().len(), 1);
    }
}
