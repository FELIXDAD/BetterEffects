//! Installed only when another editor is present or the project lives on a hub.
//! A worker owns every probe, filesystem check, and settings read.
mod choice;
mod output;
use crate::preview_snapshot::PreviewSnapshot;
use bae_model::{
    Stage,
    asset::mounted::{key, measure},
};
use bae_package::FootagePlan;
pub(crate) use choice::ZH;
pub(crate) use output::ZH as OUTPUT_ZH;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Mode {
    #[default]
    Auto,
    Local,
    Remote,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Role {
    #[default]
    Ask,
    Edit,
    Export,
}

#[derive(Default, Debug, Clone, Copy, Serialize, Deserialize)]
struct Policy {
    mode: Mode,
    role: Role,
    slow: bool,
    speed: u64,
}

impl Policy {
    fn remote(self) -> bool {
        self.mode == Mode::Remote || (self.mode == Mode::Auto && self.slow)
    }
}

#[derive(Default)]
struct State {
    ctx: Option<egui::Context>,
    output: Option<output::Question>,
    preparing: bool,
    remaining: usize,
    choice: choice::Choice,
    profile: PathBuf,
    policy: Policy,
    metered: bool,
    checked: Option<Instant>,
    probe: Option<Instant>,
    revision: Option<u64>,
    scanning: bool,
    plan: Option<Arc<FootagePlan>>,
    error: bool,
}

struct Core {
    project: PathBuf,
    settings: PathBuf,
    cache: PathBuf,
    playing: AtomicBool,
    writer: Mutex<()>,
    writes: Mutex<()>,
    network: fn() -> (String, bool),
    closed: AtomicBool,
    state: Mutex<State>,
}

pub struct Mounted(Arc<Core>);

impl Drop for Mounted {
    fn drop(&mut self) {
        self.0.closed.store(true, Ordering::Release);
    }
}

impl Mounted {
    pub fn new(
        project: &Path,
        dirs: &bae_platform::AppDirs,
        network: fn() -> (String, bool),
    ) -> Self {
        Self(Arc::new(Core {
            project: project.to_owned(),
            settings: dirs
                .state
                .join("mounts")
                .join(key(project.as_os_str().as_encoded_bytes())),
            cache: dirs
                .cache
                .join("originals")
                .join(key(project.as_os_str().as_encoded_bytes())),
            playing: AtomicBool::new(false),
            writer: Mutex::default(),
            writes: Mutex::default(),
            network,
            closed: AtomicBool::new(false),
            state: Mutex::default(),
        }))
    }

    pub fn is_remote(&self) -> bool {
        self.0.state.lock().policy.remote()
    }

    pub fn project(&self) -> &Path {
        &self.0.project
    }

    pub(super) fn tick(&self, ctx: &egui::Context, stage: &Stage) {
        let mut state = self.0.state.lock();
        state.ctx.get_or_insert_with(|| ctx.clone());
        if state.scanning {
            return;
        }
        let changed = state.revision != Some(stage.revision());
        let next = Duration::from_secs(if changed { 5 } else { 30 });
        if let Some(wait) = state.checked.and_then(|t| next.checked_sub(t.elapsed())) {
            ctx.request_repaint_after(wait);
            return;
        }
        let revision = stage.revision();
        let rebuild = changed
            || state
                .probe
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(600));
        state.scanning = true;
        drop(state);
        let snapshot = PreviewSnapshot::take(stage);
        let ctx = ctx.clone();
        let core = self.0.clone();
        std::thread::spawn(move || {
            let result = core.inspect(snapshot, rebuild);
            let mut s = core.state.lock();
            s.scanning = false;
            s.checked = Some(Instant::now());
            s.error = result.is_err();
            if result.is_ok() {
                s.revision = Some(revision);
            }
            drop(s);
            ctx.request_repaint();
        });
    }
}

fn save(path: &Path, policy: Policy) -> std::io::Result<()> {
    bae_platform::settings::write_atomic(path, &serde_json::to_vec(&policy)?)
}

impl Core {
    fn inspect(&self, snapshot: PreviewSnapshot, rebuild: bool) -> Result<(), ()> {
        let (network, metered) = (self.network)();
        let profile = self.settings.join(key(network.as_bytes()));
        let changed = self.state.lock().profile != profile;
        if !changed && !rebuild {
            return Ok(());
        }
        let mut policy: Policy = if changed {
            std::fs::read(&profile)
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default()
        } else {
            self.state.lock().policy
        };
        let stage = snapshot.restore().map_err(|_| ())?;
        let locator = bae_render::AssetFiles::open(Some(&self.project));
        let plan = FootagePlan::scan(&stage, locator.locator(), None);
        if self.closed.load(Ordering::Acquire) {
            return Ok(());
        }
        let probe = changed
            || self
                .state
                .lock()
                .probe
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(600));
        let probe = probe
            || self.state.lock().plan.as_ref().is_some_and(|p| {
                p.peak_bytes_per_second != plan.peak_bytes_per_second
                    || p.files.len() != plan.files.len()
            });
        if probe {
            let sample = plan.files.values().max_by_key(|file| file.bytes);
            if let Some(source) = sample {
                // Metadata is enough to ask on a metered network. Never
                // trigger a full cloud download for the sake of measurement.
                let measured = (!metered
                    && source
                        .source
                        .metadata()
                        .is_ok_and(|m| !bae_platform::disk::is_away(&m)))
                .then(|| measure(&source.source).ok())
                .flatten();
                policy.speed = measured.map_or(0, |s| s.bytes_per_second);
                policy.slow = measured.is_none_or(|s| !s.local(plan.peak_bytes_per_second));
            } else {
                policy.slow = !plan.missing.is_empty();
            }
        }
        let size = plan.bytes();
        let _guard = self.writes.lock();
        let mut state = self.state.lock();
        if changed {
            state.choice = choice::Choice::default();
            if !metered || policy.role == Role::Edit {
                state.choice.role = policy.role;
            }
        }
        state.choice.size = size;
        state.choice.started = false;
        if !changed {
            policy.mode = state.policy.mode;
            policy.role = state.policy.role;
        }
        if changed || probe {
            state.probe = Some(Instant::now());
        }
        state.profile = profile.clone();
        state.policy = policy;
        state.metered = metered;
        state.plan = Some(Arc::new(plan));
        drop(state);
        if probe {
            save(&profile, policy).map_err(|_| ())?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_slow_measurement_prompts_in_auto_and_manual_choice_wins() {
        let mut p = Policy::default();
        assert!(!p.remote());
        p.slow = true;
        assert!(p.remote());
        p.mode = Mode::Local;
        assert!(!p.remote());
        p.mode = Mode::Remote;
        p.slow = false;
        assert!(p.remote());
    }
}
