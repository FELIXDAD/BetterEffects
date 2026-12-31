//! The queue's versioned project.json field. No selection, authorization to
//! overwrite, cancellation flags, plugin handles or other live worker state.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Keep a project-relative filename distinct from an empty output or a path
/// supplied verbatim by a script. Only the former follows a moved project.
#[derive(Serialize, Deserialize)]
enum Location {
    Project(String),
    Literal(PathBuf),
}

impl Location {
    fn save(path: &Path, base: &Path) -> Self {
        if base.is_absolute()
            && let Ok(relative) = path.strip_prefix(base)
            && relative
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_)))
        {
            return Self::Project(bae_model::asset::to_slash(relative));
        }
        Self::Literal(path.to_owned())
    }

    fn open(self, base: &Path) -> Option<PathBuf> {
        match self {
            Self::Literal(path) => Some(path),
            Self::Project(path) => {
                let path = Path::new(&path);
                path.components()
                    .all(|c| matches!(c, std::path::Component::Normal(_)))
                    .then(|| base.join(path.components().collect::<PathBuf>()))
            }
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Record {
    version: u8,
    #[serde(default)]
    ae_unreadable: bool,
    items: Vec<Item>,
}

#[derive(Serialize, Deserialize)]
struct Item {
    id: u64,
    comp: PrimPath,
    name: String,
    rate: FrameRate,
    other_rate: FrameRate,
    frames: (i64, i64),
    skip: u32,
    template: Option<String>,
    #[serde(default)]
    ae_preset: bool,
    settings: templates::Render,
    outputs: Vec<Module>,
    log: LogMode,
    post_render: PostRender,
    render: bool,
    state: ItemStatus,
    first: Option<Location>,
    comment: String,
    notify: bool,
    label: usize,
    started: Option<std::time::SystemTime>,
    written: Vec<Location>,
    log_file: Option<Location>,
}

#[derive(Serialize, Deserialize)]
struct Module {
    id: u64,
    template: Option<String>,
    #[serde(default)]
    ae_preset: bool,
    settings: templates::Output,
    file: Location,
    pattern: Option<String>,
    folder: Option<Location>,
    start_number: Option<i64>,
}

impl Module {
    fn save(output: &QueueOutput, base: &Path) -> Self {
        Self {
            id: output.id,
            template: output.template.clone(),
            ae_preset: output
                .ae_preset
                .as_ref()
                .is_some_and(|s| s.same_ae_settings(output)),
            settings: templates::Output::capture(output),
            file: Location::save(Path::new(&output.output), base),
            pattern: output.naming.pattern.clone(),
            folder: output.naming.base.as_ref().map(|p| Location::save(p, base)),
            start_number: output.start_number,
        }
    }

    fn open(self, base: &Path) -> Option<QueueOutput> {
        let format = self.settings.settings().map(|(format, ..)| format);
        let naming = filenames::Naming {
            base: match self.folder {
                Some(folder) => Some(folder.open(base)?),
                None => None,
            },
            pattern: self.pattern,
        };
        let mut output = QueueOutput::new(format.unwrap_or(DEFAULT_FORMAT), String::new(), naming);
        if format.is_some() {
            self.settings.apply(&mut output);
            output.ae_preset = self.ae_preset.then(|| Arc::new(self.settings));
        } else {
            // An unrecognized module stays in its slot. Only available
            // modules can participate in file checks or reach a worker.
            output.unavailable = Some(Box::new(self.settings));
        }
        output.id = self.id;
        // Applying a template normally changes a filename's extension.
        // A saved queue already contains the user's exact choice.
        output.output = self.file.open(base)?.to_string_lossy().into_owned();
        if bae_model::asset::is_absolute(&output.output) && !Path::new(&output.output).is_absolute()
        {
            output.foreign_path = Some(output.output.clone());
        }
        output.template = self.template;
        output.start_number = self.start_number;
        Some(output)
    }
}

fn terminal(state: ItemStatus) -> ItemStatus {
    match state {
        ItemStatus::Rendering { .. } => ItemStatus::Stopped {
            done: 0,
            total: 0,
            first: None,
        },
        state => state,
    }
}

fn first_file(state: &mut ItemStatus) -> Option<&mut PathBuf> {
    match state {
        ItemStatus::Done { first, .. } => Some(first),
        ItemStatus::Stopped { first, .. } => first.as_mut(),
        _ => None,
    }
}

impl Item {
    fn save(item: &QueueItem, base: &Path) -> Self {
        let mut state = terminal(item.status.clone());
        let first = first_file(&mut state).map(|p| Location::save(&std::mem::take(p), base));
        let settings = templates::Render::capture(item);
        Self {
            id: item.id,
            comp: item.comp.clone(),
            name: item.comp_name.clone(),
            rate: item.rate,
            other_rate: item.other_rate,
            frames: (item.start, item.end),
            skip: item.skip,
            template: item.render_template.clone(),
            ae_preset: item.ae_preset.as_deref() == Some(&settings),
            settings,
            outputs: item.outputs.iter().map(|o| Module::save(o, base)).collect(),
            log: item.log,
            post_render: item.post_render.clone(),
            render: item.render,
            state,
            first,
            comment: item.comment.clone(),
            notify: item.notify,
            label: item.label,
            started: item.started,
            written: item
                .written
                .iter()
                .map(|p| Location::save(p, base))
                .collect(),
            log_file: item.log_file.as_ref().map(|p| Location::save(p, base)),
        }
    }

    fn open(self, base: &Path) -> Option<QueueItem> {
        let s = self.settings;
        let mut ids = HashSet::new();
        if self.outputs.is_empty()
            || self
                .outputs
                .iter()
                .any(|o| o.id >= u64::from(u32::MAX) || !ids.insert(o.id))
            || [Some(self.rate), Some(self.other_rate), s.frame_rate]
                .into_iter()
                .flatten()
                .any(|rate| rate.num == 0 || rate.den == 0)
            || [self.frames.0, self.frames.1]
                .iter()
                .any(|f| i32::try_from(*f).is_err())
        {
            return None;
        }
        let mut status = terminal(self.state);
        if let Some(first) = first_file(&mut status) {
            *first = self.first?.open(base)?;
        }
        Some(QueueItem {
            id: self.id,
            comp: self.comp,
            comp_name: self.name,
            rate: self.rate,
            frame_rate: s.frame_rate,
            other_rate: self.other_rate,
            skip: self.skip,
            skip_existing: s.skip_existing,
            outputs: self
                .outputs
                .into_iter()
                .map(|o| o.open(base))
                .collect::<Option<_>>()?,
            log: self.log,
            log_file: match self.log_file {
                Some(path) => Some(path.open(base)?),
                None => None,
            },
            render_template: self.template,
            ae_preset: self.ae_preset.then(|| Arc::new(s.clone())),
            start: self.frames.0,
            end: self.frames.1,
            span: (s.span, self.frames),
            resolution: s.resolution,
            depth: s.depth,
            proxy_use: s.proxy_use,
            motion_blur: s.motion_blur,
            frame_blending: s.frame_blending,
            layers: s.layers,
            // Loading a completed job must not run a pending import or
            // replace the user's footage.
            post_render: if matches!(status, ItemStatus::Done { .. }) {
                PostRender::None
            } else {
                self.post_render
            },
            status,
            render: self.render,
            comment: self.comment,
            notify: self.notify,
            label: self.label,
            started: self.started,
            written: self
                .written
                .into_iter()
                .map(|p| p.open(base))
                .collect::<Option<_>>()?,
            cancel: Arc::default(),
        })
    }
}

/// A point-in-time copy for the writer, reusable by crash recovery.
#[derive(Clone, Debug)]
pub struct QueueSnapshot(Arc<[QueueItem]>, bool);

impl QueueSnapshot {
    pub fn record(&self, base: &Path) -> serde_json::Result<serde_json::Value> {
        serde_json::to_value(Record {
            version: 1,
            ae_unreadable: self.1,
            items: self.0.iter().map(|i| Item::save(i, base)).collect(),
        })
    }
}

impl RenderQueue {
    pub(super) fn changed(&mut self) {
        self.snapshot.take();
        self.revision.fetch_add(1, Ordering::Relaxed);
    }

    pub fn snapshot(&self) -> QueueSnapshot {
        self.snapshot
            .get_or_init(|| QueueSnapshot(Arc::from(self.items.as_slice()), self.ae_unreadable))
            .clone()
    }

    /// A script may have queued new jobs during the initial presence scan.
    /// Keep its live IDs and allocate replacements only for collisions.
    pub fn receive(&mut self, mut saved: Self) {
        self.changed();
        let previous = self.next_id;
        self.next_id = self.next_id.max(saved.next_id);
        if self.running || !self.items.is_empty() {
            let used: HashSet<_> = self.items.iter().map(|item| item.id).collect();
            for item in &mut saved.items {
                // A canceled worker from the previous project can still
                // publish the status of the frame it was finishing.
                if (self.running && item.id < previous) || used.contains(&item.id) {
                    item.id = self.next_id;
                    self.next_id += 1;
                }
            }
            saved.items.append(&mut self.items);
        }
        self.items = saved.items;
        self.ae_unreadable = saved.ae_unreadable;
        if let Some(ctx) = &self.repaint {
            ctx.request_repaint();
        }
    }

    pub fn project_record(&self, base: &Path) -> serde_json::Result<serde_json::Value> {
        self.snapshot().record(base)
    }

    /// Restore the field as one operation. Unknown or invalid records stay
    /// in the manifest untouched. No template defaults or file I/O on open.
    pub fn restore_record(&mut self, field: &serde_json::Value, base: &Path) -> bool {
        if self.running || field["version"] != 1 {
            return false;
        }
        let Ok(record) = Record::deserialize(field) else {
            return false;
        };
        let mut ids = HashSet::new();
        let mut next = self.next_id;
        let Some(items) = record
            .items
            .into_iter()
            .map(|item| {
                if item.id >= u64::from(u32::MAX) || !ids.insert(item.id) {
                    return None;
                }
                next = next.max(item.id + 1);
                item.open(base)
            })
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        self.clear();
        self.items = items;
        self.ae_unreadable = record.ae_unreadable;
        self.next_id = next;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::comp_info;
    use super::*;
    use serde_json::json;

    #[test]
    fn queue_save_point_is_immutable_and_progress_does_not_invalidate_it() {
        let shared = SharedRenderQueue::default();
        let mut q = shared.lock();
        let dir = Path::new("out");
        let id = q.add_with_format(&comp_info("/c", "C"), dir, ExportFormat::Png);
        let first = q.snapshot();
        let revision = shared.revision();
        q.cancel(id);
        assert_ne!(revision, shared.revision());
        assert_ne!(first.record(dir).unwrap(), q.project_record(dir).unwrap());
        q.requeue(id);
        assert!(q.begin());
        q.take_next(&|_| Some(30)).unwrap();
        let rendering = q.snapshot();
        let revision = shared.revision();
        q.set_status(id, ItemStatus::Rendering { done: 1, total: 6 });
        assert_eq!(revision, shared.revision());
        assert!(Arc::ptr_eq(&rendering.0, &q.snapshot().0));
        q.set_status(id, ItemStatus::Failed("test".into()));
        assert_ne!(revision, shared.revision());
        assert!(!Arc::ptr_eq(&rendering.0, &q.snapshot().0));
    }

    #[test]
    fn queue_receive_keeps_script_ids_and_isolates_a_worker_from_the_old_project() {
        let dir = Path::new("out");
        let saved = || {
            let mut queue = RenderQueue::default();
            queue.add_with_format(&comp_info("/a", "A"), dir, ExportFormat::Png);
            queue
        };
        let mut q = saved();
        let previous = q.items[0].id;
        assert!(q.begin());
        q.take_next(&|_| Some(30)).unwrap();
        q.clear();
        let early = q.add_with_format(&comp_info("/b", "B"), dir, ExportFormat::Png);
        q.receive(saved());
        q.set_status(previous, ItemStatus::Failed("old project".into()));
        assert_eq!(q.items.len(), 2);
        assert_ne!(q.items[0].id, previous);
        assert_eq!(q.items[1].id, early);
        assert_eq!(q.queued(), 2);
    }

    #[test]
    fn native_queue_keeps_order_modules_paths_and_completed_jobs() {
        let start = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let external = tempfile::tempdir().unwrap();
        let mut queue = RenderQueue::default();
        let comp = comp_info("/comps/mine", "Test");
        let done = queue.add_with_format(&comp, start.path(), ExportFormat::Png);
        let id = queue.add_with_format(&comp, start.path(), ExportFormat::Png);
        queue.add_output(id);
        queue.items.reverse();
        let item = &mut queue.items[0];
        item.render_template = Some("Test settings".into());
        item.comment = "Two outputs".into();
        item.skip = 2;
        item.outputs[0].template = Some("Test module".into());
        let target = start.path().join("first_[####].PNG").display().to_string();
        item.outputs[0].output.clone_from(&target);
        item.outputs[0].replace_agreed = Some(target);
        item.outputs[0].start_number = Some(50);
        let outside = external.path().join("other.mov");
        item.outputs[1].output = outside.display().to_string();
        let item = &mut queue.items[1];
        item.status = ItemStatus::Done {
            files: 1,
            first: start.path().join("done.png"),
            seconds: 1.0,
            warnings: vec![],
        };
        item.post_render = PostRender::Import;
        let mut field = queue.project_record(start.path()).unwrap();
        let missing = "aeio:1:{\"id\":\"absent/2\",\"options\":[0,255,1],\"preserve_rgb\":true,\"embed_profile\":false,\"output_profile\":\"Rec.709\",\"linear_light\":null}";
        field["items"][0]["outputs"][1]["settings"]["format"] = json!(missing);
        let mut project = bae_model::Project::new();
        project
            .manifest
            .extra
            .insert("render_queue".into(), field.clone());
        let path = start.path().join("project.bae");
        project.save_as(&path).unwrap();
        let moved = other.path().join("moved.bae");
        std::fs::copy(path, &moved).unwrap();
        let project = bae_model::Project::open(moved).unwrap();
        let mut restored = RenderQueue::default();
        assert!(restored.restore_record(&project.manifest.extra["render_queue"], other.path()));
        let [first, last] = restored.items() else {
            panic!("missing items")
        };
        assert_eq!((first.id, last.id), (id, done));
        assert_eq!(
            first.outputs[0].output,
            other.path().join("first_[####].PNG").display().to_string()
        );
        assert_eq!(first.outputs[0].start_number, Some(50));
        assert!(first.outputs[0].replace_agreed.is_none());
        assert!(!first.outputs[1].available());
        assert_eq!(Path::new(&first.outputs[1].output), outside);
        assert!(
            matches!(&last.status, ItemStatus::Done { first, .. } if first == &other.path().join("done.png"))
        );
        assert!(last.render);
        assert_eq!(last.post_render, PostRender::None);
        assert_eq!(
            restored.project_record(other.path()).unwrap()["items"][0],
            field["items"][0]
        );
        assert!(!restored.is_running());
        assert_eq!(restored.queued(), 1);
        assert!(restored.begin());
        let job = restored.take_next(&|_| Some(30)).unwrap();
        assert_eq!((job.id, job.outputs.len(), job.skip), (id, 1, 2));
        assert!(restored.take_next(&|_| Some(30)).is_none());
    }

    #[test]
    fn native_queue_never_resumes_work_or_partly_replaces_a_queue() {
        let mut queue = RenderQueue::default();
        let base = Path::new("");
        let comp = comp_info("/comps/mine", "Test");
        queue.add_with_format(&comp, base, ExportFormat::Png);
        queue.items[0].status = ItemStatus::Rendering { done: 1, total: 10 };
        let field = queue.project_record(base).unwrap();
        assert!(queue.restore_record(&field, base));
        assert!(matches!(queue.items[0].status, ItemStatus::Stopped { .. }));
        assert!(!queue.begin());
        assert!(!queue.restore_record(&json!({"version":2, "items":[]}), base));
        let item = &field["items"][0];
        assert!(!queue.restore_record(&json!({"version":1,"items":[item, item]}), base));
        let mut damaged = field.clone();
        damaged["items"][0]["outputs"][0]["file"] = json!({"Project":"../other"});
        assert!(!queue.restore_record(&damaged, base));
        assert_eq!(field, queue.project_record(base).unwrap());
        let foreign = if cfg!(windows) {
            "/Volumes/other/out.mov"
        } else {
            "D:/other/out.mov"
        };
        damaged["items"][0]["outputs"][0]["file"] = json!({"Literal": foreign});
        assert!(queue.restore_record(&damaged, base));
        let output = &mut queue.items[0].outputs[0];
        assert!(!output.available());
        output.set_picked(Path::new("new.png"));
        assert!(output.available());
        assert!(queue.restore_record(&json!({"version":1, "items":[]}), base));
        assert!(queue.items().is_empty());
    }
}
