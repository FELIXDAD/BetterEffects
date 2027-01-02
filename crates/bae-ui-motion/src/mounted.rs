//! Active only while collaborating. Classify the route before touching any footage.
//! A worker owns every probe, filesystem check, and settings read.
mod choice;
mod output;
mod space;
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
pub use space::AgentCopies;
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
    fn read(path: &Path) -> Option<Self> {
        serde_json::from_slice(&std::fs::read(path).ok()?).ok()
    }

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
    shortage: u64,
    clearing: bool,
    choice: choice::Choice,
    profile: PathBuf,
    policy: Policy,
    metered: bool,
    checked: Option<Instant>,
    probe: Option<Instant>,
    revision: Option<u64>,
    edits: Option<Instant>,
    inventory: Option<(u64, Instant)>,
    scanning: bool,
    retry: Option<Instant>,
    nearby: bool,
    plan: Option<Arc<FootagePlan>>,
    error: bool,
}

type Route = fn(&Path, Option<&str>) -> bool;

// Route detection, copying, settings and cleanup share one thread entry point.
fn background(work: impl FnOnce() + Send + 'static) {
    std::thread::spawn(Box::new(work) as Box<dyn FnOnce() + Send>);
}

struct Core {
    generation: u64,
    address: Option<String>,
    route: Option<Route>,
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
        Self::with_cache(
            project,
            dirs,
            network,
            &dirs.cache.join("BAE Preview Frames"),
        )
    }

    pub fn with_cache(
        project: &Path,
        dirs: &bae_platform::AppDirs,
        network: fn() -> (String, bool),
        preview: &Path,
    ) -> Self {
        Self(Arc::new(Core {
            generation: 0,
            address: None,
            route: None,
            project: project.to_owned(),
            settings: dirs
                .state
                .join("mounts")
                .join(key(project.as_os_str().as_encoded_bytes())),
            cache: space::project_cache(preview, project),
            playing: AtomicBool::new(false),
            writer: Mutex::default(),
            writes: Mutex::default(),
            network,
            closed: AtomicBool::new(false),
            state: Mutex::default(),
        }))
    }

    pub fn in_session(mut self, generation: u64, address: Option<&str>, route: Route) -> Self {
        let core = Arc::get_mut(&mut self.0).expect("a new mount");
        core.generation = generation;
        core.address = address.map(str::to_owned);
        core.route = Some(route);
        self
    }

    pub fn same_session(
        &self,
        generation: u64,
        address: Option<&str>,
        location: Option<&Path>,
    ) -> bool {
        self.0.generation == generation
            && self.0.address.as_deref() == address
            && (address.is_some() || location == Some(self.0.project.as_path()))
    }

    pub fn configurable(&self) -> bool {
        !self.0.state.lock().nearby
    }

    pub(super) fn tick(&self, ctx: &egui::Context, stage: &Stage) {
        let mut state = self.0.state.lock();
        state.ctx.get_or_insert_with(|| ctx.clone());
        if state.scanning || state.nearby {
            return;
        }
        let now = Instant::now();
        if state.revision != Some(stage.revision()) {
            state.revision = Some(stage.revision());
            state.edits = Some(now);
        }
        // Retry broken mounts in the background without repeatedly walking
        // the stage while it is offline. The next render also rechecks now.
        let retry = state.retry.is_some_and(|t| t <= now);
        let first = state.checked.is_none() || retry;
        let dirty = state.edits;
        let inventory_due = first
            || dirty.is_some_and(|last| {
                let since = state.inventory.map_or(Duration::MAX, |(_, t)| t.elapsed());
                let wait = Duration::from_secs(60)
                    .saturating_sub(since)
                    .max(Duration::from_secs(2).saturating_sub(last.elapsed()));
                if !wait.is_zero() {
                    ctx.request_repaint_after(wait);
                    return false;
                }
                !ctx.input(|i| i.pointer.any_down())
            });
        let mut rebuild = first;
        if inventory_due {
            let signature = footage_signature(stage);
            rebuild |= state.error || state.inventory.is_none_or(|(old, _)| old != signature);
            state.inventory = Some((signature, now));
            state.edits = None;
        }
        if !rebuild
            && let Some(wait) = state
                .checked
                .and_then(|t| Duration::from_secs(30).checked_sub(t.elapsed()))
        {
            ctx.request_repaint_after(wait);
            return;
        }
        state.scanning = true;
        state.retry = None;
        drop(state);
        let snapshot = rebuild.then(|| PreviewSnapshot::take(stage));
        let ctx = ctx.clone();
        let core = self.0.clone();
        background(move || {
            let result = core.inspect(snapshot);
            let mut s = core.state.lock();
            s.scanning = false;
            s.checked = Some(Instant::now());
            s.error = result.is_err();
            if s.error {
                s.edits = Some(Instant::now());
            }
            drop(s);
            ctx.request_repaint();
        });
    }
}

// The stage maintains this index incrementally. Never walk layers or
// resolve files to find out if there is any work for the scan thread.
fn footage_signature(stage: &Stage) -> u64 {
    use bae_model::asset::{
        FILE_REVISION,
        attrs::{HASH, MTIME, ORIGINAL, RELATIVE, SIZE},
    };
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    for path in stage.prims_of(&bae_model::PrimType::ASSET).iter() {
        path.hash(&mut hash);
        if let Some(asset) = stage.prim(path) {
            for attr in [ORIGINAL, RELATIVE, HASH] {
                asset
                    .value(attr)
                    .and_then(bae_model::Value::as_str)
                    .hash(&mut hash);
            }
            for attr in [SIZE, MTIME, FILE_REVISION] {
                if let Some(bae_model::Value::Int(n)) = asset.value(attr) {
                    n.hash(&mut hash);
                }
            }
        }
    }
    hash.finish()
}

fn save(path: &Path, policy: Policy) -> std::io::Result<()> {
    bae_platform::settings::write_atomic(path, &serde_json::to_vec(&policy)?)
}

impl Core {
    fn inspect(&self, snapshot: Option<PreviewSnapshot>) -> Result<(), ()> {
        if let Some(distant) = self.route
            && !distant(&self.project, self.address.as_deref())
        {
            let mut s = self.state.lock();
            s.nearby = true;
            s.policy = Policy::default();
            s.choice = choice::Choice::default();
            s.plan = None;
            return Ok(());
        }
        let (network, metered) = (self.network)();
        let profile = self.settings.join(key(network.as_bytes()));
        let changed = {
            let state = self.state.lock();
            state.profile != profile || state.metered != metered
        };
        let probe = changed
            || snapshot.is_some()
            || self
                .state
                .lock()
                .probe
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(600));
        if !probe {
            return Ok(());
        }
        let mut policy: Policy = if changed {
            Policy::read(&profile).unwrap_or_default()
        } else {
            self.state.lock().policy
        };
        let plan = if let Some(snapshot) = snapshot {
            let stage = snapshot.restore().map_err(|_| ())?;
            let locator =
                bae_render::AssetFiles::open(self.address.is_none().then_some(&self.project));
            Arc::new(FootagePlan::for_session(
                &stage,
                locator.locator(),
                None,
                self.address.is_some(),
                &|_, _, _| false,
            ))
        } else {
            self.state.lock().plan.clone().ok_or(())?
        };
        if self.closed.load(Ordering::Acquire) {
            return Ok(());
        }
        {
            let sample = plan.files.values().max_by_key(|file| file.bytes);
            if let Some(source) = sample {
                // Metadata is enough to ask on a metered network. Never
                // trigger a full cloud download for the sake of measurement.
                let measured = (policy.mode == Mode::Auto
                    && !metered
                    && source
                        .source
                        .metadata()
                        .is_ok_and(|m| !bae_platform::disk::is_away(&m)))
                .then(|| measure(&source.source).ok())
                .flatten();
                policy.speed = measured.map_or(0, |s| s.bytes_per_second);
                policy.slow = !plan.missing.is_empty()
                    || measured.is_none_or(|s| !s.local(plan.peak_bytes_per_second));
            } else {
                policy.slow = !plan.missing.is_empty();
            }
        }
        if changed {
            space::visit(&self.cache);
        }
        let size = plan.pending(&self.cache).1;
        let shortage = space::missing(&self.cache, size);
        let _guard = self.writes.lock();
        let mut state = self.state.lock();
        if changed {
            state.choice = choice::Choice::default();
            if !metered || policy.role == Role::Edit {
                state.choice.role = policy.role;
                state.choice.remember = policy.role != Role::Ask;
            }
        }
        state.shortage = shortage;
        state.choice.size = size;
        state.choice.done = 0;
        state.choice.started = false;
        if !changed {
            policy.mode = state.policy.mode;
            policy.role = state.policy.role;
        }
        state.probe = Some(Instant::now());
        state.profile = profile.clone();
        state.policy = policy;
        state.metered = metered;
        if !plan.missing.is_empty() && state.choice.role == Role::Export {
            state.retry = Some(Instant::now() + Duration::from_secs(30));
        }
        state.plan = Some(plan);
        drop(state);
        save(&profile, policy).map_err(|_| ())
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

#[test]
fn layer_edits_do_not_restart_the_inventory_scan() {
    let dir = tempfile::tempdir().unwrap();
    let mount = Mounted::new(
        &dir.path().join("Film.bae"),
        &bae_platform::AppDirs::under_root(dir.path()),
        || ("local".into(), false),
    );
    let ctx = egui::Context::default();
    let mut stage = Stage::new();
    mount.tick(&ctx, &stage);
    let start = Instant::now();
    while mount.0.state.lock().scanning {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(5));
    }
    let old = mount.0.state.lock().plan.clone().unwrap();
    bae_model::CommandRegistry::with_builtins()
        .execute(
            &mut stage,
            &bae_model::AuthorId::system(),
            "prim.create",
            serde_json::json!({"path":"/New","prim_type":"Layer"}),
        )
        .unwrap();
    mount.0.state.lock().checked = Some(Instant::now() - Duration::from_secs(8));
    mount.tick(&ctx, &stage);
    let state = mount.0.state.lock();
    assert!(!state.scanning && Arc::ptr_eq(&old, state.plan.as_ref().unwrap()));
}

#[test]
fn replacing_a_file_changes_the_inventory_even_with_the_same_asset_count() {
    use serde_json::json;
    let mut stage = Stage::new();
    let commands = bae_model::CommandRegistry::with_builtins();
    let mut last = footage_signature(&stage);
    for (id, params) in [
        ("prim.create", json!({"path":"/Card","prim_type":"Asset"})),
        (
            "asset.set_file",
            json!({"path":"/Card","file":{"original":"first.png","size":1}}),
        ),
        (
            "asset.set_file",
            json!({"path":"/Card","file":{"original":"second.png","size":1}}),
        ),
    ] {
        commands
            .execute(&mut stage, &bae_model::AuthorId::system(), id, params)
            .unwrap();
        let now = footage_signature(&stage);
        assert_ne!(last, now);
        last = now;
    }
}

#[test]
fn same_lan_never_opens_a_profile_or_probes_files() {
    let dir = tempfile::tempdir().unwrap();
    let mount = Mounted::new(
        &dir.path().join("Film.bae"),
        &bae_platform::AppDirs::under_root(dir.path()),
        || panic!("a local network must not start a speed or cost check"),
    )
    .in_session(1, Some("127.0.0.1:9200"), |_, _| false);
    mount.0.inspect(None).unwrap();
    assert!(!mount.configurable());
    let ctx = egui::Context::default();
    let stage = Stage::new();
    for _ in 0..3 {
        mount.tick(&ctx, &stage);
        assert!(!mount.dialog(&ctx, false));
    }
    assert!(mount.0.state.lock().plan.is_none());
    assert!(!mount.0.cache.exists() && !mount.0.settings.exists());
}

#[test]
fn metering_changes_revoke_remembered_automatic_downloads_before_reading() {
    let temp = tempfile::tempdir().unwrap();
    let mount = Mounted::new(
        &temp.path().join("film.bae"),
        &bae_platform::AppDirs::under_root(temp.path()),
        || ("same".into(), true),
    );
    let profile = mount.0.settings.join(key(b"same"));
    save(
        &profile,
        Policy {
            mode: Mode::Remote,
            role: Role::Export,
            ..Default::default()
        },
    )
    .unwrap();
    mount
        .0
        .inspect(Some(PreviewSnapshot::take(&Stage::new())))
        .unwrap();
    let state = mount.0.state.lock();
    assert!(state.metered);
    assert_eq!(state.choice.role, Role::Ask);
    assert_eq!(state.policy.speed, 0);
    assert!(!mount.0.cache.exists());
}
