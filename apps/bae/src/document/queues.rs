//! Only the solo queue travels in the file. Presence and edits carry no paths.
use super::{Document, Path, PathBuf, Project};
use bae_ui_motion::SharedRenderQueue;
use bae_ui_motion::render_queue::{QueueSnapshot, RenderQueue};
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
        let contents = fields.get(&field).and_then(|value| {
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
        });
        Self { field, contents }
    }
}

#[derive(Clone, Debug)]
struct Local {
    id: u64,
    visitor: bool,
    path: PathBuf,
    written: Arc<Mutex<Option<u64>>>,
}

impl Local {
    // Never overwrite an unreadable personal file. Keep the same sibling
    // across sessions, including after a later upgrade of that sibling.
    fn read(mut self) -> (Self, RenderQueue) {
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
                        break;
                    }
                    _ => {}
                }
            }
            self.path = next;
        }
        (self, queue)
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
    root: PathBuf,
    wake: Arc<dyn Fn() + Send + Sync>,
    saved: u64,
    since: Instant,
    field: String,
    personal: Option<Local>,
    waiting: Option<Box<RenderQueue>>,
    loading: Option<mpsc::Receiver<(Local, RenderQueue)>>,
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
        q.waiting.as_ref().map(|_| q.since + Duration::from_secs(3))
    }

    pub(super) fn poll_queue(&mut self) {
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
            self.waiting = None;
            self.join(id, true);
        } else if project.location().is_none() {
            self.online(project, false);
        }
    }

    // The folder transport polls existing presence files before its first
    // Hello. An offline link and an unconfirmed author are not evidence.
    pub(super) fn online(&mut self, project: &Project, other: bool) {
        if self.personal.is_some() {
            return;
        }
        if other {
            let path = project
                .location()
                .unwrap_or(Path::new(""))
                .to_string_lossy();
            let id = hash(project.file_identity().unwrap_or(&path));
            let newcomer = self.waiting.take().is_some();
            self.changed_scope = self.has_record && !newcomer;
            self.join(id, newcomer);
        } else if let Some(queue) = self.waiting.take() {
            self.receive(*queue);
        }
    }

    fn join(&mut self, id: u64, read: bool) {
        let local = Local {
            id,
            visitor: read && self.has_record,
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
            self.receive(queue);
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

    pub(super) fn saved(&mut self, copy: Option<&Copy>, independent: bool) {
        if independent {
            self.personal = None;
        }
        let Some(copy) = copy else {
            self.changed_scope |= self.loading.is_some() || self.waiting.is_some();
            return;
        };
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
    field: String,
    revision: u64,
    personal: Option<Local>,
    snapshot: QueueSnapshot,
}

impl Copy {
    pub(super) fn apply(
        &self,
        contents: &mut bae_model::ProjectContents,
        base: &Path,
        target: &Path,
    ) -> bool {
        let fields = &mut contents.manifest_mut().extra;
        let result = if let Some(local) = &self.personal {
            let result = local.write(&self.snapshot, self.revision);
            if result.is_err() || local.visitor {
                // A newcomer may save before the owner can put the queue
                // away, or after they did. Never erase or revive that field.
                if let Ok(Some(bytes)) = bae_model::project::ProjectDocs::open(target)
                    .and_then(|mut d| d.read("project.json"))
                    && let Ok(mut old) = bae_model::project::parse_manifest(&bytes)
                {
                    fields.remove(&self.field);
                    if let Some(v) = old.extra.remove(&self.field) {
                        fields.insert(self.field.clone(), v);
                    }
                    if let Some(id) = old.extra.remove(PERSONAL) {
                        fields.insert(PERSONAL.into(), id);
                    }
                }
            } else {
                fields.remove(&self.field);
            }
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
        a.save().unwrap();
        b.save().unwrap();
        let project = Project::open(&path).unwrap();
        assert!(project.manifest.extra.contains_key(PERSONAL));
        assert!(!project.manifest.extra.contains_key(FIELD));
        assert!(stop(&mut a));
        assert!(stop(&mut b));
        for (doc, queue, name) in [(&mut a, qa, "alice-only"), (&mut b, qb, "bob-only")] {
            doc.open(&path).unwrap();
            let queues = doc.queues.as_mut().unwrap();
            let (local, restored) = queues
                .loading
                .take()
                .unwrap()
                .recv_timeout(std::time::Duration::from_secs(10))
                .unwrap();
            queues.personal = Some(local);
            queues.receive(restored);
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
                1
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
            visitor: false,
            path: dir.path().join("user.json"),
            written: Arc::default(),
        };
        send.send((local, *previous)).unwrap();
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
            visitor: false,
            path: path.clone(),
            written: Arc::default(),
        };
        let (local, mut restored) = local.read();
        let empty = restored.snapshot();
        let (mut doc, queue, _) = fixture(dir.path());
        restored.receive(*doc.queues.take().unwrap().waiting.unwrap());
        local.write(&restored.snapshot(), 2).unwrap();
        local.write(&empty, 1).unwrap();
        assert_eq!(std::fs::read(path).unwrap(), b"incomplete");
        assert!(queue.lock().items().is_empty());
        assert_eq!(local.read().1.items().len(), 1);
    }
}
