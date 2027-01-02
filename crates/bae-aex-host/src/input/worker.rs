//! A dedicated analysis or editor process pulls work through the input service.
use crate::ipc::{REGION_ALIGN, Runner, RunnerError, WORLD_SLACK};
use crate::service::{Call, Op, Response, UNAVAILABLE};
use bae_ipc::shm::Shm;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::{Arc, Mutex};

/// One reference rectangle and its search window in the current picture.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct TrackPoint {
    /// Feature box in layer pixels.
    pub feature: [f64; 4],
    /// Translation from the moving feature to the reference picture's patch.
    pub patch_offset: [f64; 2],
    /// Search box in layer pixels.
    pub search: [f64; 4],
    /// Index of the reference picture.
    pub reference: usize,
    /// Whether the tracker should analyze this point.
    pub enabled: bool,
}

/// Unique pictures, in slot order so a current frame can become a
/// reference without being read back or copied again.
#[derive(Debug, Serialize, Deserialize)]
pub struct TrackFrame {
    /// Dimensions of the distinct pictures.
    pub pictures: Vec<[u32; 2]>,
    /// Index of the current frame.
    pub current: usize,
    /// Track points in layer order.
    pub points: Vec<TrackPoint>,
}

impl TrackFrame {
    /// Checked, aligned pixel ranges inside shared frame memory.
    pub fn layout(&self) -> Option<Vec<std::ops::Range<usize>>> {
        if self.current >= self.pictures.len()
            || self.points.len() > i32::MAX as usize
            || self.points.iter().any(|p| {
                p.reference >= self.pictures.len()
                    || p.feature
                        .iter()
                        .chain(&p.search)
                        .chain(&p.patch_offset)
                        .any(|x| !x.is_finite())
            })
        {
            return None;
        }
        let mut start = 0usize;
        self.pictures
            .iter()
            .map(|&[w, h]| {
                if w == 0 || h == 0 || w > i32::MAX as u32 / 4 || h > i32::MAX as u32 {
                    return None;
                }
                let len = (w as usize * 4).checked_mul(h as usize)?;
                let end = start.checked_add(len)?;
                let range = start..end;
                start = end
                    .checked_add(WORLD_SLACK + 1)?
                    .checked_next_multiple_of(REGION_ALIGN)?;
                (start <= isize::MAX as usize).then_some(range)
            })
            .collect()
    }
}

/// A worker is bound to one plug-in file. A callback can neither pick a file
/// nor request a picture belonging to another analysis.
pub struct Worker {
    runner: Runner,
    plugin: std::path::PathBuf,
    state: Arc<Mutex<Work>>,
}

#[derive(Default)]
struct Work {
    next: Option<Value>,
    pictures: Option<Shm>,
    frame: bool,
    result: Option<Value>,
}

impl Work {
    fn answer(&mut self, call: Call, memory: Option<Shm>) -> Response {
        match (call.op, call.path.as_str()) {
            (Op::Read, "input/next") => return Ok((self.next.take().ok_or(UNAVAILABLE)?, None)),
            _ if self.next.is_some() || self.result.is_some() => return Err(UNAVAILABLE),
            (Op::Frame, "input/pictures") if self.frame => {
                return Ok((Value::Null, Some(self.pictures.take().ok_or(UNAVAILABLE)?)));
            }
            (Op::Submit(_), "input/pictures") if self.frame && self.pictures.is_none() => {
                self.pictures = Some(memory.ok_or(UNAVAILABLE)?);
            }
            (Op::Command, "input/result") if !self.frame => {}
            _ => return Err(UNAVAILABLE),
        }
        self.result = Some(call.data);
        Ok((Value::Null, None))
    }
}

impl Worker {
    /// Start an isolated worker with no user interface.
    pub fn start_for(program: &Path, plugin: &Path) -> Result<Self, RunnerError> {
        Self::start(program, plugin, false)
    }

    /// The user requested the plug-in's own settings dialog.
    pub fn start_for_user(program: &Path, plugin: &Path) -> Result<Self, RunnerError> {
        Self::start(program, plugin, true)
    }

    fn start(program: &Path, plugin: &Path, visible: bool) -> Result<Self, RunnerError> {
        let mut runner = Runner::input(program, plugin, visible)?;
        let state = Arc::new(Mutex::new(Work::default()));
        let service = state.clone();
        runner.set_service("input", move |call, memory| {
            service
                .lock()
                .map_err(|_| UNAVAILABLE)?
                .answer(call, memory)
        });
        Ok(Self {
            runner,
            state,
            plugin: plugin.to_owned(),
        })
    }

    /// Let a stopped analysis signal the active callback.
    pub fn set_wanted(&mut self, wanted: Option<Arc<dyn Fn() -> bool + Send + Sync>>) {
        self.runner.set_wanted(wanted);
    }

    fn call(&mut self, name: &str, data: Value, frame: bool) -> Result<Value, RunnerError> {
        {
            let mut work = self.state.lock().unwrap();
            work.next = Some(json!([name, data]));
            work.result = None;
            work.frame = frame;
        }
        self.runner.wait_input(frame)?;
        self.state
            .lock()
            .unwrap()
            .result
            .take()
            .ok_or_else(|| RunnerError::Failed("missing input result".into()))
    }

    /// Convert one complete key column in the worker. The worker resolves the
    /// stable disk identifier against the plug-in it actually loaded.
    pub fn key_column(
        &mut self,
        effect: u32,
        disk: u32,
        labels: &[String; 2],
        values: Value,
    ) -> Result<Value, RunnerError> {
        self.call(
            "keys",
            json!([self.plugin, effect, disk, labels, values]),
            false,
        )
    }

    /// Start a point tracker with default options.
    pub fn open_tracker(&mut self, plugin: &Path, key: String) -> Result<(), RunnerError> {
        self.restore_tracker(plugin, key, None)
    }

    /// Restore the instance's opaque options on a new runner.
    pub fn restore_tracker(
        &mut self,
        plugin: &Path,
        key: String,
        data: Option<bae_model::Bytes>,
    ) -> Result<(), RunnerError> {
        if plugin != self.plugin {
            return Err(RunnerError::Failed("wrong tracker library".into()));
        }
        self.call("open", json!([plugin, key, data]), false)
            .map(drop)
    }

    /// Return the settings only after the plug-in accepted and flattened them.
    pub fn tracker_options(&mut self) -> Result<bae_model::Bytes, RunnerError> {
        serde_json::from_value(self.call("options", Value::Null, false)?)
            .map_err(|_| RunnerError::Failed("invalid tracker options".into()))
    }

    /// Fill contiguous premultiplied ARGB pictures. When slots are reused,
    /// unchanged pictures can stay in their previous locations.
    pub fn track(
        &mut self,
        frame: TrackFrame,
        fill: impl FnOnce(&mut [u8], &[std::ops::Range<usize>], bool) -> Result<(), String>,
    ) -> Result<Vec<[f32; 3]>, RunnerError> {
        self.track_pictures(frame, |memory, ranges, reused| {
            fill(memory, ranges, reused)?;
            Ok(Vec::new())
        })
    }

    /// For straight RGBA readbacks return the index and field for every newly
    /// written slot. The helper converts each of those slots exactly once.
    pub fn track_pictures(
        &mut self,
        frame: TrackFrame,
        fill: impl FnOnce(
            &mut [u8],
            &[std::ops::Range<usize>],
            bool,
        ) -> Result<Vec<(usize, u32)>, String>,
    ) -> Result<Vec<[f32; 3]>, RunnerError> {
        let ranges = frame
            .layout()
            .ok_or_else(|| RunnerError::Failed("invalid tracker pictures".into()))?;
        let len = ranges.last().unwrap().end + WORLD_SLACK + 1;
        let old = self
            .state
            .lock()
            .unwrap()
            .pictures
            .take()
            .filter(|s| s.map.len() >= len);
        let reused = old.is_some();
        let mut shm = match old {
            Some(m) => m,
            None => Shm::create(len).map_err(|e| RunnerError::Failed(e.to_string()))?,
        };
        *shm.map.last_mut().unwrap() = 0;
        let fresh = fill(&mut shm.map[..len - 1], &ranges, reused).map_err(RunnerError::Failed)?;
        self.state.lock().unwrap().pictures = Some(shm);
        let count = frame.points.len();
        let value = self.call("track", json!([frame, fresh]), true)?;
        serde_json::from_value::<Vec<[f32; 3]>>(value)
            .ok()
            .filter(|p| p.len() == count && p.iter().flatten().all(|x| x.is_finite()))
            .ok_or_else(|| RunnerError::Failed("invalid tracker result".into()))
    }

    /// Release context, instance and global data in that order.
    pub fn close_tracker(&mut self) -> Result<(), RunnerError> {
        self.call("close", Value::Null, false).map(drop)
    }
}
