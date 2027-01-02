//! The isolated effect hosts use the same file identities, description
//! records, crash limits and retry policy. Scanning never holds the cache
//! lock while foreign code is running.
use crate::ipc::{CLOSED, EffectInfo, NOT_PROVIDED, RunnerError, TOO_MUCH_MEMORY};
use crate::scan::{Installed, is_adobes};
use parking_lot::{Mutex, MutexGuard};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// What a plug-in file's effects set up, as of the file's stamp.
#[derive(Clone, Serialize, Deserialize)]
pub struct CachedFile<T = EffectInfo> {
    /// File size and modification time when these effects were read.
    pub stamp: (u64, u64),
    /// Descriptions or individual failures in the plug-in’s declared order.
    pub effects: Effects<T>,
}

impl<T> CachedFile<T> {
    /// Why the file's effects were not there, if none of `effects` was: it did not start.
    pub fn failed(&self, effects: &[Installed]) -> Option<&str> {
        if effects.is_empty() {
            return self
                .effects
                .iter()
                .all(Result::is_err)
                .then(|| self.effects.first()?.as_ref().err().map(String::as_str))
                .flatten();
        }
        let of = |e: &Installed| {
            let own = self.effects.get(e.effect as usize);
            // (One that could not be described has one error for all.)
            own.or(self.effects.first().filter(|r| r.is_err()))
        };
        let mut found = effects.iter().filter_map(of);
        let first = found.next()?.as_ref().err()?;
        found.all(Result::is_err).then_some(first)
    }

    /// Whether this is still to be believed of `effects`. A plug-in that did not start is tried
    /// again when BAE is started or searches `again`: what it lacked may be there now. Only
    /// when the user has BAE search, where trying it anew cannot help by itself or does harm.
    pub fn stands(&self, effects: &[Installed], again: bool) -> bool {
        if effects.is_empty() {
            // Do not reopen a declined module or a licence prompt on startup.
            return !again || self.effects.iter().all(Result::is_ok);
        }
        let known = [NOT_PROVIDED, CLOSED, TOO_MUCH_MEMORY];
        let failed = self.failed(effects);
        failed.is_none_or(|why| !again && known.iter().any(|text| why.contains(text)))
    }
}

/// How many starts in a row a plug-in file may crash the runner when its
/// effects are read before BAE stops trying, until the file or BAE (the
/// runner) changes.
pub const CRASHES_BEFORE_GIVING_UP: u32 = 3;

/// A plug-in file that crashed the runner when its effects were read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Crashes {
    /// The file's stamp then.
    pub stamp: (u64, u64),
    /// The runner build that crashed.
    pub runner: (u64, u64),
    /// Starts in a row it crashed in (each reads it twice).
    pub times: u32,
}

/// What a description holds and how the runner gets it. Raise it when either
/// changes: every installed plug-in is read again then, which takes a minute
/// and more with a few hundred of them, at the user's next start. 2: a
/// parameter that repeats an id has AE's for it.
pub const DESCRIPTION_FORMAT: u32 = 2;

/// The descriptions of the installed plug-ins, kept from one BAE build to the
/// next while [`DESCRIPTION_FORMAT`] stays.
#[derive(Serialize, Deserialize)]
pub struct Records<T> {
    #[serde(skip)]
    /// Whether a scan has changed any record since the last write.
    pub changed: bool,
    #[serde(default)]
    /// Description schema version.
    pub format: u32,
    /// File stamp of the helper that produced this cache.
    pub runner: (u64, u64),
    /// What each file's effects set up. A crash is not kept here: it is
    /// tried again ([`Cache::crashes`]).
    pub files: BTreeMap<PathBuf, CachedFile<T>>,
    /// Plug-in files that crashed the runner when described: tried again
    /// at the next start, until [`CRASHES_BEFORE_GIVING_UP`] starts in a
    /// row crashed; then not until the file or the runner changes. (The
    /// `crashed` of earlier caches, never tried again, is left behind.)
    #[serde(default)]
    pub crashes: BTreeMap<PathBuf, Crashes>,
    /// Plug-in files that did not answer the last time they were read, and their stamps then:
    /// read after all others at every start, since it may have been the computer's fault (a
    /// service of the system's or a licence's that hangs).
    #[serde(default)]
    pub silent: BTreeMap<PathBuf, (u64, u64)>,
    /// Plug-in files macOS kept from running when described, and their
    /// quarantine value then: not described again until it changes (the
    /// user allows it).
    #[serde(default)]
    pub blocked: BTreeMap<PathBuf, String>,
    /// The general plug-ins there were: an effect that did not start for want of a suite is
    /// read again when they are others.
    #[serde(default)]
    pub general: BTreeMap<PathBuf, GeneralFile>,
}

/// A general plug-in's file.
#[derive(Clone, Serialize, Deserialize)]
pub struct GeneralFile {
    /// File identity when the suites were first enumerated.
    pub stamp: (u64, u64),
    /// The names of suites in it, once it was read ([`crate::general::General::names`]).
    pub names: Option<Vec<String>>,
}

/// Diagnostic marker for a macOS quarantine.
pub const BLOCKED: &str = "macOS is blocking it";
/// Diagnostic marker for an interrupted probe.
pub const CRASHED: &str = "it crashed BAE's plug-in runner when its effects were read";
/// Diagnostic marker for a file at its crash limit.
pub const GAVE_UP: &str = "it crashed BAE's plug-in runner each of the last";
/// Diagnostic marker for a probe timeout.
pub const SILENT: &str = "it did not answer when its effects were read";

/// Why a plug-in macOS keeps from running is not loaded, and what to do.
pub fn blocked_message(path: &Path) -> String {
    format!(
        "{0}: {BLOCKED} (it was downloaded and has not been allowed to run): allow it in System Settings > Privacy & Security, or remove its quarantine with xattr -dr com.apple.quarantine \"{0}\", then restart BAE",
        path.display()
    )
}

/// Why a plug-in file that did not answer when its effects were read is not loaded (`why`: how
/// long it was waited for), and when it is tried again.
fn silent_message(path: &Path, why: &str) -> String {
    format!(
        "{}: {SILENT} ({why}); tried again, after all others, when BAE next starts",
        path.display()
    )
}

/// Why a plug-in file whose effects crashed the runner `times` starts in a
/// row is not loaded (`why`: how the runner ended this time), and when it
/// is tried again.
fn crash_message(path: &Path, why: Option<&str>, times: u32) -> String {
    let why = why.map_or_else(String::new, |w| format!(" ({w})"));
    if times >= CRASHES_BEFORE_GIVING_UP {
        format!(
            "{}: {GAVE_UP} {times} times its effects were read{why}; tried again when the file or BAE changes",
            path.display()
        )
    } else {
        format!(
            "{}: {CRASHED}{why}; tried again when BAE next starts ({times} of {CRASHES_BEFORE_GIVING_UP})",
            path.display()
        )
    }
}

/// Size and modification time (ns) of a plug-in file or bundle.
pub fn stamp(path: &Path) -> (u64, u64) {
    let meta = std::fs::metadata(path).ok();
    let modified = meta
        .as_ref()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos() as u64);
    (meta.map_or(0, |m| m.len()), modified)
}

/// The editor reads its existing typed AE records. The index process
/// forwards a JSON description produced by the isolated probe, preserving
/// every field without linking a second EffectDef and ParamDescriptor decoder.
pub type Cache = Records<EffectInfo>;
/// Prepared descriptions remain JSON objects until the editor reads them.
pub type Prepared = serde_json::Value;
/// The same cache and crash policy, with the probe payload left intact.
pub type IndexCache = Records<Prepared>;

impl<T: Serialize + serde::de::DeserializeOwned> Records<T> {
    /// Load compatible records for this helper build.
    pub fn open(path: &Path, runner_exe: &Path) -> Self {
        let runner = stamp(runner_exe);
        match std::fs::read(path)
            .ok()
            .and_then(|b| bae_model::read_json::<Self>(&b).ok())
        {
            Some(c) if c.runner == runner && c.format == DESCRIPTION_FORMAT => c,
            // Another BAE build: only what the last one could not read.
            Some(mut c) if c.format == DESCRIPTION_FORMAT => {
                c.files
                    .retain(|_, file| file.effects.iter().all(|e| e.is_ok()));
                Self {
                    changed: true,
                    format: DESCRIPTION_FORMAT,
                    runner,
                    ..c
                }
            }
            found => {
                let (crashes, silent, blocked) = found
                    .map(|c| (c.crashes, c.silent, c.blocked))
                    .unwrap_or_default();
                Self {
                    changed: false,
                    format: DESCRIPTION_FORMAT,
                    runner,
                    files: BTreeMap::new(),
                    crashes,
                    silent,
                    blocked,
                    general: BTreeMap::new(),
                }
            }
        }
    }
    /// Replace an old cache atomically when a scan changed it.
    pub fn write(&mut self, path: &Path) {
        if !self.changed {
            return;
        }
        let result = serde_json::to_vec(self)
            .map_err(std::io::Error::other)
            .and_then(|bytes| bae_platform::settings::write_atomic(path, &bytes));
        match result {
            Ok(()) => self.changed = false,
            Err(error) => tracing::warn!("Could not save AE plug-in descriptions: {error}"),
        }
    }
}

/// `why` with the file's path before it, unless it has that.
pub fn of_file(path: &Path, why: String) -> String {
    let path = path.display().to_string();
    match why.starts_with(&path) {
        true => why,
        false => format!("{path}: {why}"),
    }
}

/// Read one library, without holding the cache lock while waiting for the runner.
/// A self-describing host has no static list of effects before the first read.
#[allow(clippy::too_many_arguments)]
pub fn read_cached<T: Clone>(
    cache: &Mutex<Records<T>>,
    describe: &DescribeFn<'_, T>,
    path: &Path,
    effects: &[Installed],
    stamp: (u64, u64),
    wanted: bool,
    again: bool,
    blocked: Option<String>,
) -> (Effects<T>, Option<String>) {
    let mut cache = cache.lock();
    // Crashes of this file as it is, by this runner.
    let crashed = cache
        .crashes
        .get(path)
        .filter(|c| c.stamp == stamp && c.runner == cache.runner)
        .map_or(0, |c| c.times);
    // Why the file is not loaded, for a notice.
    let mut not_loaded = None;
    // The same as last time is not said again.
    let before = cache.files.get(path).filter(|c| c.stamp == stamp);
    let before = before.and_then(|c| c.failed(effects)).map(str::to_owned);
    let described = match cache.files.get(path) {
        // A failure from before macOS's block was known is tried again.
        Some(c)
            if c.stamp == stamp
                && c.stands(effects, again)
                && !(blocked.is_some() && before.is_some()) =>
        {
            c.effects.clone()
        }
        _ if blocked.is_none() && crashed >= CRASHES_BEFORE_GIVING_UP && !again => {
            let message = crash_message(path, None, crashed);
            not_loaded = Some(message.clone());
            vec![Err(message)]
        }
        _ if blocked.is_some() && cache.blocked.get(path) == blocked.as_ref() && !again => {
            vec![Err(blocked_message(path))]
        }
        _ => {
            // A project reader must be able to describe a different file
            // while this runner is loading its plug-in.
            let described = MutexGuard::unlocked(&mut cache, || {
                let first = describe(path, wanted);
                // A crash that does not happen again is passed over (a
                // quarantined file would only hang again, and so would
                // a plug-in that did not answer: it is tried next start).
                match (&first, &blocked) {
                    (Err(e @ RunnerError::Crashed(why)), None) if !e.timed_out() => {
                        tracing::warn!(
                            "AE plug-in {}: the runner crashed reading its effects ({why}); reading them once more",
                            path.display()
                        );
                        describe(path, wanted)
                    }
                    (Err(RunnerError::CudaCrashed), _) => describe(path, wanted),
                    _ => first,
                }
            });
            cache.changed = true;
            // A quarantined file the user has not allowed hangs in
            // macOS's check when it is loaded.
            let was_silent = cache.silent.remove(path) == Some(stamp);
            if let (Err(RunnerError::Crashed(_)), Some(value)) = (&described, &blocked) {
                cache.blocked.insert(path.to_owned(), value.clone());
                vec![Err(blocked_message(path))]
            } else if let Err(e @ RunnerError::Crashed(why)) = &described
                && e.timed_out()
            {
                cache.files.remove(path);
                cache.blocked.remove(path);
                cache.crashes.remove(path);
                cache.silent.insert(path.to_owned(), stamp);
                let message = silent_message(path, why);
                // (Not said again at every start.)
                not_loaded = (!was_silent).then(|| message.clone());
                vec![Err(message)]
            } else if let Err(RunnerError::Crashed(why)) = &described {
                // Not kept with the files: tried again next start.
                cache.files.remove(path);
                cache.blocked.remove(path);
                let times = crashed + 1;
                let runner = cache.runner;
                cache.crashes.insert(
                    path.to_owned(),
                    Crashes {
                        stamp,
                        runner,
                        times,
                    },
                );
                let message = crash_message(path, Some(why), times);
                not_loaded = Some(message.clone());
                vec![Err(message)]
            } else {
                cache.blocked.remove(path);
                cache.crashes.remove(path);
                let read = described
                    .unwrap_or_else(|e| vec![Err(e.to_string())])
                    .into_iter()
                    .map(|r| r.map_err(|e| of_file(path, e)));
                let file = CachedFile {
                    stamp,
                    effects: read.collect(),
                };
                // Said when it is new, not at every start. (Of a file with several, that
                // one of them lacks something of BAE's; Adobe's own BAE does not need.)
                let lacks = |e: &&String| e.contains(NOT_PROVIDED);
                let mut errors = file.effects.iter().filter_map(|e| e.as_ref().err());
                let whole = file
                    .failed(effects)
                    .filter(|_| effects.is_empty() || !is_adobes(path));
                not_loaded = (errors.find(lacks).map(String::as_str).or(whole))
                    .filter(|why| before.as_deref() != Some(why))
                    .map(str::to_owned);
                let read = file.effects.clone();
                cache.files.insert(path.to_owned(), file);
                read
            }
        }
    };
    if blocked.is_some() && cache.blocked.contains_key(path) {
        not_loaded = Some(blocked_message(path));
    }
    drop(cache);
    (described, not_loaded)
}

/// An isolated probe, told whether the project needs the file now.
pub type DescribeFn<'a, T = EffectInfo> =
    dyn Fn(&Path, bool) -> Result<Effects<T>, RunnerError> + 'a;

/// The index process reads the cache but never loads foreign code. The editor
/// still owns the per-file runner and its timeout, window and crash handling.
pub type Effects<T = EffectInfo> = Vec<Result<T, String>>;
/// One step in a supervised index pass.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Query {
    /// Cache path and whether the user requested a rescan.
    Open(PathBuf, bool),
    /// Enabled file and any macOS quarantine value.
    Get(PathBuf, Option<String>),
    /// Forward the existing Described reply unchanged. Only the index
    /// decodes the probe, validates it and builds the file record.
    Results(String),
    /// The editor could not start a helper for this file.
    Failed(String),
    /// The helper did not return a valid result.
    Crash(String),
    /// CUDA failed and the driver was disabled for the next attempt.
    CudaCrash,
    /// Commit the records and finish the pass.
    Close,
}
/// One response from the trusted index.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Answer<T = EffectInfo> {
    /// Candidates in cache and search priority order.
    Paths(Vec<PathBuf>),
    /// A cache miss requires the editor to supervise one isolated probe.
    Inspect,
    /// Ready-to-register effects and an optional diagnostic.
    File(Effects<T>, Option<String>),
    /// The pass has finished.
    Closed,
}
impl<T> Records<T> {
    /// Allow other requests to look up files while a probe is outstanding.
    pub fn shared(self) -> Mutex<Self> {
        Mutex::new(self)
    }
}

/// The index has no image, service or UI messages. Keep its JSON wire format
/// identical to that of the corresponding variants of Request and Reply.
#[derive(Deserialize)]
pub enum IndexRequest {
    /// The same variant as in the full editor request.
    Catalog(Query),
}
/// Only these replies are valid when describing a file.
#[derive(Deserialize)]
pub enum ProbeReply {
    /// The original list in plug-in order.
    Described(Effects<Prepared>),
    /// A refusal or loading error for this bundle.
    Failed(String),
}
/// Wire-compatible subset of the full editor reply.
#[derive(Serialize)]
pub enum IndexReply {
    /// The response to one index request.
    Catalog(Answer<Prepared>),
}
