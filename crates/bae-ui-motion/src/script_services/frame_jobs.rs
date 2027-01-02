//! Background layer frames for resident plug-ins. Only owned, immutable inputs cross threads.
//! No path is touched unless the caller comes back for the completed pixels.
use super::{Desktop, Path, Result, Stage, Value, json};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::Duration;

pub(super) type Picture = (Value, Vec<u8>);

struct Job {
    id: u32,
    result: mpsc::Receiver<Result<Picture>>,
    // Disconnect when collected or abandoned, releasing the worker immediately.
    _owner: mpsc::Sender<()>,
}

#[derive(Default)]
pub(super) struct Jobs(OnceLock<Arc<Mutex<Vec<Job>>>>);

impl Jobs {
    /// The script renderer serializes access to its GPU engine. Allow a frame ahead,
    /// then leave the remaining requests to the existing synchronous path.
    fn start<F: FnOnce() -> Result<Picture> + Send + 'static>(
        &self,
        prepare: impl FnOnce() -> F,
    ) -> u32 {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        let all = self.0.get_or_init(Arc::default);
        let mut jobs = all.lock().unwrap();
        if jobs.len() >= 2 {
            return 0;
        }
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        if id == 0 {
            return 0;
        }
        let draw = prepare();
        let (send, result) = mpsc::channel();
        let (owner, taken) = mpsc::channel();
        let weak = Arc::downgrade(all);
        let worker = std::thread::Builder::new()
            .name("aex-layer".into())
            .spawn(move || {
                // A runner can exit without cancelling. Never keep its frame until app exit.
                if send.send(draw()).is_ok()
                    && matches!(
                        taken.recv_timeout(Duration::from_secs(120)),
                        Err(mpsc::RecvTimeoutError::Timeout)
                    )
                    && let Some(all) = weak.upgrade()
                {
                    all.lock().unwrap().retain(|j| j.id != id);
                }
            });
        if worker.is_err() {
            return 0;
        }
        jobs.push(Job {
            id,
            result,
            _owner: owner,
        });
        id
    }

    fn take(&self, id: u32, cancel: bool, wait: bool) -> Result<Option<Picture>> {
        let missing = "no such layer request";
        let mut jobs = self.0.get().ok_or(missing)?.lock().unwrap();
        let i = jobs.iter().position(|job| job.id == id).ok_or(missing)?;
        if cancel {
            jobs.swap_remove(i);
            return Ok(None);
        }
        if wait {
            let frame = jobs.swap_remove(i);
            drop(jobs);
            return frame
                .result
                .recv()
                .map_err(|_| "frame renderer stopped")?
                .map(Some);
        }
        let result = jobs[i].result.try_recv();
        if matches!(result, Err(mpsc::TryRecvError::Empty)) {
            return Ok(None);
        }
        jobs.swap_remove(i);
        result.map_err(|_| "layer renderer stopped")?.map(Some)
    }
}

impl Desktop {
    pub(super) fn plugin_frame(&self, stage: &Stage, op: &str, args: &Value) -> Result<Value> {
        let jobs = &self.0.frames;
        if op == "beginFrame" {
            return Ok(json!(jobs.start(|| {
                let desktop = self.clone();
                let stage = stage.reading_copy();
                let args = args.clone();
                move || bae_aex::windows::control_input(|| desktop.frame_pixels(&stage, &args))
            })));
        }
        let path = args["path"].as_str();
        let (info, bytes) = if op == "takeFrame" {
            let id = args["id"]
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .ok_or("expected a frame number")?;
            let Some(frame) = jobs.take(id, path.is_none(), args["wait"] == true)? else {
                return Ok(Value::Null);
            };
            frame
        } else {
            self.frame_pixels(stage, args)?
        };
        let path = self.output(Path::new(path.ok_or("expected a file")?));
        std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(info)
    }
}

#[test]
fn a_layer_request_survives_the_script_that_started_it() {
    let mut app = super::test_app::App::new(
        r#"var c = app.project.items.addComp("Main", 64, 32, 1, 1, 24);
           c.layers.addSolid([1,0,0], "card", 64, 32, 1); 0"#,
    );
    let id = app.run("app.project.item(1).layer(1).__beginFrame(0, 1, 8)");
    let id = id.as_f64().unwrap() as u32;
    assert_ne!(id, 0);
    assert_eq!(app.run(&format!("app.__takeFrame({id}, null)")), "");
    let err = app.run(&format!(
        "no(function() {{ app.__takeFrame({id}, null); }})"
    ));
    assert!(
        err.as_str().unwrap().contains("no such layer request"),
        "{err}"
    );
}

#[test]
fn layer_requests_are_bounded_cancellable_and_collected_once() {
    let jobs = Jobs::default();
    let (release, wait) = mpsc::channel();
    let one = jobs.start(|| {
        move || {
            let _ = wait.recv();
            Ok((Value::Null, vec![1]))
        }
    });
    let owner = std::thread::current().id();
    let two = jobs.start(|| {
        move || {
            assert_ne!(std::thread::current().id(), owner);
            Ok((json!([1, 1, 0, 0]), vec![7, 8, 9, 10]))
        }
    });
    assert!(one != 0 && two != 0 && one != two);
    assert_eq!(jobs.start(|| || Err("unexpected".into())), 0);
    assert_eq!(jobs.take(one, false, false).unwrap(), None);
    assert_eq!(jobs.take(one, true, false).unwrap(), None);
    release.send(()).unwrap();
    assert!(jobs.take(one, false, false).is_err());
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(frame) = jobs.take(two, false, false).unwrap() {
            assert_eq!(frame, (json!([1, 1, 0, 0]), vec![7, 8, 9, 10]));
            break;
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert!(jobs.take(two, false, false).is_err());
}

#[test]
fn the_redraw_can_collect_its_pending_picture_without_polling() {
    let jobs = Jobs::default();
    let (release, wait) = mpsc::channel();
    let id = jobs.start(|| {
        move || {
            wait.recv().unwrap();
            Ok((Value::Null, vec![4, 5, 6, 7]))
        }
    });
    assert!(jobs.take(id, false, false).unwrap().is_none());
    release.send(()).unwrap();
    let frame = jobs.take(id, false, true).unwrap().unwrap();
    assert_eq!(frame.1, [4, 5, 6, 7]);
    assert!(jobs.take(id, false, true).is_err());
}
