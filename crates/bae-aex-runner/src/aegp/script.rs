//! Idle time and scripts: plug-ins' idle hooks run when BAE says the runner
//! is idle (with the active comp and the project's timestamp AE would
//! give), and the ExtendScript they run with AEGP_ExecuteScript goes to BAE,
//! which answers with the result. Memory handles carry the result, as in AE.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ffi::{CStr, c_char, c_void};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use after_effects_sys as ae;
use bae_aex_host::ipc::CompInfo;

use super::{STUB_SLOTS, Stub, bad, fresh, ok, stubs_of, table};
use crate::host::{running, unsupported};

/// Runs a script in BAE: its result as text, or its error.
pub type Script<'a> = dyn FnMut(&str) -> Result<String, String> + 'a;

/// The idle hooks registered (AEGP_RegisterIdleHook): whose, the hook and its
/// refcon.
static HOOKS: Mutex<Vec<(ae::AEGP_PluginID, usize, usize)>> = Mutex::new(Vec::new());

/// What AE would say while the hooks run: the active comp and the
/// project's timestamp.
#[derive(Clone)]
struct Idle {
    active_comp: Option<CompInfo>,
    /// The timestamp `active_comp` is of.
    given: u64,
    stamp: u64,
}

/// The project's timestamps in idle time: when BAE said what the active
/// comp is, and now.
#[derive(Clone, Copy)]
pub(super) struct Stamps {
    pub given: u64,
    pub now: u64,
}

static IDLE: Mutex<Option<Idle>> = Mutex::new(None);

/// An item handle's item: its id, and for a layer's source what BAE said
/// of it (comps are read from the comp facts).
#[repr(C)]
pub(super) struct Item {
    pub id: u32,
    pub source: Option<bae_aex_host::ipc::SourceItem>,
}

/// One handle per item a plug-in was given: AE's item handles stay the
/// same for an item (boxed: they stay valid as more are added).
#[allow(clippy::vec_box)]
static ITEMS: Mutex<Vec<Box<Item>>> = Mutex::new(Vec::new());

thread_local! {
    /// How the scripts of the running idle hooks, or of a command that is not of a
    /// frame, reach BAE.
    static SCRIPT: RefCell<Option<*mut Script<'static>>> = const { RefCell::new(None) };
    /// The project's timestamp after the last script of the command that runs.
    static AFTER: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

/// Whether the plug-in asked for idle time.
pub fn has_idle_hooks() -> bool {
    !HOOKS.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
}

/// Runs the idle hooks once, `active_comp` the active item and `stamp` the
/// project's timestamp; `script` runs the scripts they ask for.
pub fn idle(active_comp: Option<CompInfo>, stamp: u64, script: &mut Script<'_>) {
    with_idle(active_comp, stamp, script, hooks);
}

/// The idle hooks run, or those that say what can be chosen: nobody waits for the plug-in.
static IS_IDLE: AtomicBool = AtomicBool::new(false);

pub(super) fn is_idle() -> bool {
    IS_IDLE.load(Ordering::Relaxed)
}

/// Runs `f`, which the plug-in does by itself.
pub(crate) fn by_itself(f: impl FnOnce()) {
    TURN.fetch_add(1, Ordering::Relaxed);
    let before = IS_IDLE.swap(true, Ordering::Relaxed);
    f();
    IS_IDLE.store(before, Ordering::Relaxed);
}

/// Runs the idle hooks once, in [`with_idle`].
pub(crate) fn hooks() {
    by_itself(run_hooks);
}

fn run_hooks() {
    let hooks = HOOKS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let _doing = crate::crash::doing("an idle hook");
    for (plugin, hook, hook_refcon) in hooks {
        let refcon = crate::general::refcon(plugin);
        // SAFETY: a hook the plug-in registered, with the refcons it gave.
        let hook: ae::AEGP_IdleHook = unsafe { std::mem::transmute(hook) };
        let mut sleep: ae::A_long = 0;
        if let Some(hook) = hook {
            // SAFETY: as above; `sleep` is the hook's out value.
            let err = unsafe { hook(refcon as _, hook_refcon as _, &mut sleep) };
            if err != ok() {
                eprintln!("bae-aex-runner: an idle hook failed ({err})");
            }
        }
    }
    super::later::deliver();
}

/// In [`with_idle`]: the active comp is another, or the project is at `stamp`.
pub(crate) fn now(active_comp: Option<CompInfo>, stamp: u64) {
    if let Some(idle) = IDLE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        idle.active_comp = active_comp;
        idle.given = stamp;
        idle.stamp = stamp;
    }
}

/// Runs `f` in idle time: AE's answers are about `active_comp` and the
/// project at `stamp`, and `script` runs the scripts asked for. One idle
/// time at once.
pub(crate) fn with_idle<R>(
    active_comp: Option<CompInfo>,
    stamp: u64,
    script: &mut Script<'_>,
    f: impl FnOnce() -> R,
) -> R {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    TURN.fetch_add(1, Ordering::Relaxed);
    *IDLE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Idle {
        active_comp,
        given: stamp,
        stamp,
    });
    // SAFETY: only the lifetime is erased; the pointer is taken away below,
    // before `script` goes.
    let erased: *mut Script<'static> = unsafe { std::mem::transmute(script as *mut Script<'_>) };
    // An editor can request idle time inside the event's script scope.
    let outer = SCRIPT.replace(Some(erased));
    let r = f();
    SCRIPT.set(outer);
    *IDLE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    r
}

/// How often plug-ins were called for something that is not a frame.
static TURN: AtomicU64 = AtomicU64::new(0);

/// A number that is another one each time a plug-in is called.
pub(super) fn turn() -> u64 {
    TURN.load(Ordering::Relaxed)
}

/// The plug-in is called for something the user does.
pub(crate) fn called() {
    TURN.fetch_add(1, Ordering::Relaxed);
}

/// Runs `f`, a command that is not of a frame: AE runs scripts plug-ins ask for in it.
pub fn with_scripts<R>(script: &mut Script<'_>, f: impl FnOnce() -> R) -> R {
    // SAFETY: only the lifetime is erased; the pointer is taken away below, before
    // `script` goes.
    let erased: *mut Script<'static> = unsafe { std::mem::transmute(script as *mut Script<'_>) };
    TURN.fetch_add(1, Ordering::Relaxed);
    let outer = (SCRIPT.replace(Some(erased)), AFTER.replace(None));
    let r = f();
    SCRIPT.set(outer.0);
    AFTER.set(outer.1);
    r
}

/// The project's timestamp now (after a script changed it; 0: no script ran).
pub fn set_idle_stamp(stamp: u64) {
    if stamp == 0 {
        return;
    }
    AFTER.set(Some(stamp));
    if let Some(idle) = IDLE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        idle.stamp = stamp;
    }
}

/// AEGP_RegisterIdleHook. (One of a general plug-in that is here for its suites does not
/// run: there is a copy of it for each effect that uses them.)
pub(super) unsafe extern "C" fn register_idle_hook(
    plugin: ae::AEGP_PluginID,
    hook: ae::AEGP_IdleHook,
    refcon: ae::AEGP_IdleRefcon,
) -> ae::A_Err {
    let Some(f) = hook else {
        return bad();
    };
    if crate::general::is_guest(plugin) {
        return ok();
    }
    HOOKS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push((plugin, f as usize, refcon as usize));
    ok()
}

// ---------------------------------------------------------------- memory

/// A memory handle's block.
struct Block {
    bytes: Vec<u8>,
}

/// The blocks there are: a plug-in can come with a handle it never got (it did not look at an
/// error) or gave back before.
// Only new_mem contributes to the per-plug-in totals. Other suites also
// give out valid handles, for example to return a script's result.
type Ledger = BTreeMap<usize, Option<(ae::AEGP_PluginID, ae::AEGP_MemSize)>>;
static BLOCKS: Mutex<Ledger> = Mutex::new(BTreeMap::new());
static REPORT: AtomicBool = AtomicBool::new(false);

fn blocks() -> std::sync::MutexGuard<'static, Ledger> {
    BLOCKS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether an opaque handle is still owned by this memory suite.
pub(super) fn live_block(handle: ae::AEGP_MemHandle) -> bool {
    blocks().contains_key(&(handle as usize))
}

pub(super) fn new_block(bytes: Vec<u8>) -> ae::AEGP_MemHandle {
    allocate(bytes, None)
}

fn allocate(bytes: Vec<u8>, id: Option<ae::AEGP_PluginID>) -> ae::AEGP_MemHandle {
    let owner = id.map(|id| (id, bytes.len() as ae::AEGP_MemSize));
    let block = Box::into_raw(Box::new(Block { bytes }));
    blocks().insert(block as usize, owner);
    block.cast()
}

/// A memory handle holding `text` as NUL-terminated UTF-16 (AE's
/// A_UTF16Char strings).
pub(super) fn utf16_handle(text: &str) -> ae::AEGP_MemHandle {
    let bytes = text
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_ne_bytes)
        .collect();
    new_block(bytes)
}

/// The block `handle` is, if it is one.
///
/// # Safety
/// It is not freed while it is used.
unsafe fn block<'a>(handle: ae::AEGP_MemHandle) -> Option<&'a mut Block> {
    let there = live_block(handle);
    // SAFETY: a block of `new_block`, as the caller accepts.
    there.then(|| unsafe { &mut *handle.cast::<Block>() })
}

/// A copy of what is in `handle`; `None`: it is no handle.
///
/// # Safety
/// As [`block`].
pub(super) unsafe fn bytes_of(handle: ae::AEGP_MemHandle) -> Option<Vec<u8>> {
    // SAFETY: as the caller accepts.
    unsafe { block(handle) }.map(|b| b.bytes.clone())
}

/// Transfer one of our blocks to the host without copying its bytes.
#[cfg(test)]
pub(super) fn take_flat(handle: ae::AEGP_MemHandle) -> Option<Vec<u8>> {
    blocks().remove(&(handle as usize))?;
    // SAFETY: removing this live entry gives us exclusive ownership of
    // the Box made by new_block. No plug-in code runs under the lock.
    Some(unsafe { Box::from_raw(handle.cast::<Block>()) }.bytes)
}

/// The bytes of `handle`, which is freed.
///
/// # Safety
/// As [`block`].
#[cfg(test)]
pub(super) unsafe fn taken_block(handle: ae::AEGP_MemHandle) -> Vec<u8> {
    take_flat(handle).expect("live allocation")
}

/// AEGP_NewMemHandle: zeroed.
unsafe extern "C" fn new_mem(
    id: ae::AEGP_PluginID,
    _: *const c_char,
    size: ae::AEGP_MemSize,
    _: ae::AEGP_MemFlag,
    out: *mut ae::AEGP_MemHandle,
) -> ae::A_Err {
    // SAFETY: the plug-in's out value.
    match unsafe { fresh(out) } {
        Some(out) => {
            *out = allocate(vec![0; size as usize], Some(id));
            ok()
        }
        None => bad(),
    }
}

/// AEGP_FreeMemHandle.
unsafe extern "C" fn free_mem(handle: ae::AEGP_MemHandle) -> ae::A_Err {
    if blocks().remove(&(handle as usize)).is_none() {
        return bad();
    }
    // SAFETY: a block `new_block` made, freed once.
    drop(unsafe { Box::from_raw(handle.cast::<Block>()) });
    ok()
}

/// AEGP_LockMemHandle: the block's bytes (they stay put while it is not
/// resized).
unsafe extern "C" fn lock_mem(handle: ae::AEGP_MemHandle, at: *mut *mut c_void) -> ae::A_Err {
    // SAFETY: a block; `at` is the plug-in's out value.
    match unsafe { (block(handle), fresh(at)) } {
        (Some(b), Some(out)) => {
            *out = b.bytes.as_mut_ptr().cast();
            ok()
        }
        _ => bad(),
    }
}

/// AEGP_UnlockMemHandle.
unsafe extern "C" fn unlock_mem(handle: ae::AEGP_MemHandle) -> ae::A_Err {
    if handle.is_null() { bad() } else { ok() }
}

/// AEGP_GetMemHandleSize.
unsafe extern "C" fn mem_size(
    handle: ae::AEGP_MemHandle,
    size: *mut ae::AEGP_MemSize,
) -> ae::A_Err {
    // SAFETY: a block; `size` is the plug-in's out value.
    match unsafe { (block(handle), fresh(size)) } {
        (Some(b), Some(out)) => {
            *out = b.bytes.len() as ae::AEGP_MemSize;
            ok()
        }
        _ => bad(),
    }
}

/// AEGP_ResizeMemHandle: new bytes are zeroed.
unsafe extern "C" fn resize_mem(
    _: *const c_char,
    size: ae::AEGP_MemSize,
    handle: ae::AEGP_MemHandle,
) -> ae::A_Err {
    let mut live = blocks();
    let Some(owner) = live.get_mut(&(handle as usize)) else {
        return bad();
    };
    // SAFETY: allocate created this live block. Holding the ledger
    // prevents a concurrent release or transfer during resize.
    let bytes = unsafe { &mut (*handle.cast::<Block>()).bytes };
    bytes.resize(size as usize, 0);
    if let Some((_, n)) = owner {
        *n = size;
    }
    ok()
}

unsafe extern "C" fn mem_reporting(on: ae::A_Boolean) -> ae::A_Err {
    REPORT.store(on != 0, Ordering::Relaxed);
    ok()
}

fn totals(owner: Option<ae::AEGP_PluginID>) -> (i32, i32) {
    blocks()
        .values()
        .flatten()
        .filter(|(id, _)| owner.is_none_or(|wanted| wanted == *id))
        .fold((0i32, 0i32), |(n, size), (_, bytes)| {
            (n.saturating_add(1), size.saturating_add_unsigned(*bytes))
        })
}

/// Run after death hooks so they can free the plug-in's remaining data.
pub(super) fn report_leaks() {
    if REPORT.load(Ordering::Relaxed) {
        let (n, size) = totals(None);
        if n != 0 {
            eprintln!("AEGP Memory Suite: {n} live handles ({size} bytes) after shutdown");
        }
    }
}

unsafe extern "C" fn mem_stats(
    id: ae::AEGP_PluginID,
    count: *mut ae::A_long,
    size: *mut ae::A_long,
) -> ae::A_Err {
    // SAFETY: the plug-in's out values.
    match unsafe { (fresh(count), fresh(size)) } {
        (Some(c), Some(s)) => {
            // AE 26.2.1 leaves both freshly cleared outputs at zero by default.
            if REPORT.load(Ordering::Relaxed) {
                (*c, *s) = totals(Some(id));
            }
            ok()
        }
        _ => bad(),
    }
}

type NewMem = unsafe extern "C" fn(
    ae::AEGP_PluginID,
    *const c_char,
    ae::AEGP_MemSize,
    ae::AEGP_MemFlag,
    *mut ae::AEGP_MemHandle,
) -> ae::A_Err;
type FreeMem = unsafe extern "C" fn(ae::AEGP_MemHandle) -> ae::A_Err;
type LockMem = unsafe extern "C" fn(ae::AEGP_MemHandle, *mut *mut c_void) -> ae::A_Err;
type SizeMem = unsafe extern "C" fn(ae::AEGP_MemHandle, *mut ae::AEGP_MemSize) -> ae::A_Err;
type ResizeMem =
    unsafe extern "C" fn(*const c_char, ae::AEGP_MemSize, ae::AEGP_MemHandle) -> ae::A_Err;
type Reporting = unsafe extern "C" fn(ae::A_Boolean) -> ae::A_Err;
type Stats = unsafe extern "C" fn(ae::AEGP_PluginID, *mut ae::A_long, *mut ae::A_long) -> ae::A_Err;

/// AEGP_MemorySuite1.
pub(super) static MEMORY_SUITE1: std::sync::LazyLock<[Stub; STUB_SLOTS]> =
    std::sync::LazyLock::new(|| {
        table(
            stubs_of(ae::kAEGPMemorySuite),
            &[
                (0, slot!(new_mem, NewMem)),
                (1, slot!(free_mem, FreeMem)),
                (2, slot!(lock_mem, LockMem)),
                (3, slot!(unlock_mem, FreeMem)),
                (4, slot!(mem_size, SizeMem)),
                (5, slot!(resize_mem, ResizeMem)),
                (6, slot!(mem_reporting, Reporting)),
                (7, slot!(mem_stats, Stats)),
            ],
        )
    });

// ---------------------------------------------------------------- scripts

/// `text` as a NUL-terminated memory handle (UTF-8, or the system's code
/// page when `platform`).
pub(super) fn text_handle(text: &str, platform: bool) -> ae::AEGP_MemHandle {
    let mut bytes = if platform {
        crate::host::to_platform_text(text)
    } else {
        text.as_bytes().to_vec()
    };
    bytes.push(0);
    new_block(bytes)
}

/// AEGP_ExecuteScript: BAE runs it (in idle time and in commands that are not of a
/// frame: AE's main thread); the result and the error come back as text handles.
pub(super) unsafe extern "C" fn execute_script(
    _: ae::AEGP_PluginID,
    source: *const c_char,
    platform: ae::A_Boolean,
    result: *mut ae::AEGP_MemHandle,
    error: *mut ae::AEGP_MemHandle,
) -> ae::A_Err {
    // SAFETY: the plug-in's out value.
    let _ = unsafe { (fresh(result), fresh(error)) };
    if source.is_null() {
        return bad();
    }
    // SAFETY: the plug-in's NUL-terminated script.
    let bytes = unsafe { CStr::from_ptr(source) }.to_bytes();
    let source = if platform != 0 {
        std::borrow::Cow::Owned(crate::host::from_platform_text(bytes))
    } else {
        String::from_utf8_lossy(bytes)
    };
    let Some(script) = SCRIPT.with(|s| *s.borrow()) else {
        // SAFETY: called while the plug-in runs a command, if any.
        return match unsafe { running() } {
            Some(call) => unsupported(call, "a script while a frame is rendered"),
            None => bad(),
        };
    };
    // SAFETY: set for the duration of what runs, on this thread.
    let outcome = unsafe { (*script)(&source) };
    let (text, failed, success) = match outcome {
        Ok(text) => (text, String::new(), true),
        Err(e) => (String::new(), e, false),
    };
    // Neither the script nor the returned text belongs in the user's log.
    crate::trace::trace!(
        "AEGP_ExecuteScript idle={} success={success} source={} result={} error={} (UTF-8 bytes)",
        is_idle(),
        source.len(),
        text.len(),
        failed.len()
    );
    // AE reports a script exception through the error handle (26.2.1).
    // A failure to reach the engine still fails the call.
    let executed = success || failed.starts_with("Uncaught JavaScript exception: ");
    let handle = |text: String| {
        if text.is_empty() {
            return new_block(vec![0]);
        }
        if platform != 0 {
            return text_handle(&text, true);
        }
        let mut bytes = text.into_bytes();
        bytes.push(0);
        new_block(bytes)
    };
    // SAFETY: the plug-in's optional out values.
    unsafe {
        if let Some(out) = fresh(result) {
            *out = handle(text);
        }
        if let Some(out) = fresh(error) {
            *out = handle(failed);
        }
    }
    if executed {
        ok()
    } else {
        crate::gaps::refused_for(ae::A_Err_GENERIC as ae::A_Err, "AEGP_ExecuteScript failed")
    }
}

// ---------------------------------------------------------------- items

/// The active comp BAE said, in idle time.
pub(super) fn idle_comp() -> Option<CompInfo> {
    IDLE.lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|i| i.active_comp.clone())
}

/// The project's timestamps, in idle time and while the user works with the plug-in.
pub(super) fn idle_stamp() -> Option<Stamps> {
    let idle = IDLE.lock().unwrap_or_else(|e| e.into_inner());
    let idle = idle.as_ref().map(|i| Stamps {
        given: i.given,
        now: i.stamp,
    });
    idle.or_else(|| {
        SCRIPT.with(|s| *s.borrow())?;
        // SAFETY: called while the plug-in runs a command.
        let frame = unsafe { running() }.and_then(|call| call.frame.as_ref());
        let given = frame.map_or(0, |frame| frame.document());
        Some(Stamps {
            given,
            now: AFTER.get().unwrap_or(given),
        })
    })
}

/// Whether the project is another than the one of the frame that is open: what the plug-in
/// had changed while the user works with it is there for it at once, as in AE.
pub(super) fn moved_on() -> bool {
    SCRIPT.with(|s| s.borrow().is_some()) && idle_stamp().is_some_and(|s| s.given != s.now)
}

/// The handle of item `id`, with what BAE said of it when it is a layer's
/// source: the same handle for the same item.
fn handle(id: u32, source: Option<bae_aex_host::ipc::SourceItem>) -> ae::AEGP_ItemH {
    let mut items = ITEMS.lock().unwrap_or_else(|e| e.into_inner());
    let at = match items.iter().position(|b| b.id == id) {
        Some(i) => i,
        None => {
            items.push(Box::new(Item { id, source: None }));
            items.len() - 1
        }
    };
    if source.is_some() {
        items[at].source = source;
    }
    (&raw mut *items[at]).cast()
}

/// The item handle of comp `id`: the same for the same item.
pub(super) fn item_handle(id: u32) -> ae::AEGP_ItemH {
    handle(id, None)
}

/// The item handle of a layer's source.
pub(super) fn source_handle(source: &bae_aex_host::ipc::SourceItem) -> ae::AEGP_ItemH {
    handle(source.id, Some(source.clone()))
}

/// The item an item handle is: its id and, for a layer's source, what BAE
/// said of it.
pub(super) fn item_of(
    item: ae::AEGP_ItemH,
) -> Option<(u32, Option<bae_aex_host::ipc::SourceItem>)> {
    ITEMS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|b| std::ptr::eq(&***b, item.cast::<Item>()))
        .map(|b| (b.id, b.source.clone()))
}

/// The id of a comp's item handle (not a layer's footage source).
pub(super) fn item_id(item: ae::AEGP_ItemH) -> Option<u32> {
    match item_of(item)? {
        (id, None) => Some(id),
        (id, Some(s)) => (s.kind == "comp").then_some(id),
    }
}

/// `bae_extendscript::OWN`: a script of BAE's own, not one of a plug-in's.
const OWN: &str = "/*BAE*/";

/// Runs `source`, one of BAE's own, as the idle hooks' scripts run (`None` outside idle time).
/// After Effects reads conditions without parentheses from left to right, and so do plug-ins'
/// scripts here ([`execute_script`]); this one is read by the standard.
pub(super) fn run_script(source: &str) -> Option<Result<String, String>> {
    let script = SCRIPT.with(|s| *s.borrow())?;
    // SAFETY: set for the duration of what runs, on this thread.
    Some(unsafe { (*script)(&format!("{OWN}{source}")) })
}

/// AEGP_GetCurrentTimestamp: changes when the project does (for a frame: the
/// project the frame is of).
pub(super) unsafe extern "C" fn current_timestamp(stamp: *mut ae::AEGP_TimeStamp) -> ae::A_Err {
    // SAFETY: the plug-in's out value.
    let Some(out) = (unsafe { fresh(stamp) }) else {
        return bad();
    };
    let s = idle_stamp().map(|s| s.now);
    // SAFETY: called while the plug-in runs a command or an idle hook.
    let frame = || unsafe { running() }.and_then(|call| call.frame.as_ref());
    let s = s.or_else(|| Some(frame()?.document())).unwrap_or_default();
    let folded = (s ^ (s >> 32)) as u32;
    out.a = folded.to_ne_bytes().map(|b| b as c_char);
    ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    static REPORT_TESTS: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn memory_reports_are_empty_by_default_through_the_measured_sequence() {
        let _guard = REPORT_TESTS.lock().unwrap();
        let stats = || {
            let (mut count, mut bytes) = (-1, -1);
            // SAFETY: the two output slots are writable and distinct.
            let code = unsafe { mem_stats(52, &mut count, &mut bytes) };
            (code, count, bytes)
        };
        let (mut a, mut b) = (std::ptr::null_mut(), std::ptr::null_mut());
        // SAFETY: each handle is created here and freed exactly once.
        unsafe {
            let empty = stats();
            assert_eq!(new_mem(52, c"one".as_ptr(), 13, 0, &mut a), 0);
            let one = stats();
            assert_eq!(new_mem(52, c"two".as_ptr(), 7, 0, &mut b), 0);
            let two = stats();
            assert_eq!(resize_mem(c"grow".as_ptr(), 19, a), 0);
            let resized = stats();
            assert_eq!(free_mem(b), 0);
            let left = stats();
            assert_eq!(free_mem(a), 0);
            assert_eq!([empty, one, two, resized, left, stats()], [(0, 0, 0); 6]);
        }
    }

    #[test]
    fn memory_stats_follow_the_owner_through_resize_and_transfer() {
        let _guard = REPORT_TESTS.lock().unwrap();
        let (a, b) = (73431, 73432);
        let stats = |id| {
            let (mut count, mut bytes) = (-1, -1);
            // SAFETY: both outputs live until the call returns.
            assert_eq!(unsafe { mem_stats(id, &mut count, &mut bytes) }, ok());
            (count, bytes)
        };
        let alloc = |id, size| {
            let mut handle = std::ptr::null_mut();
            // SAFETY: the name and output are valid for the call.
            let result = unsafe { new_mem(id, c"probe".as_ptr(), size, 0, &mut handle) };
            assert_eq!(result, ok());
            handle
        };
        let hidden = new_block(vec![0; 31]);
        let first = alloc(a, 13);
        let next = alloc(a, 7);
        let other = alloc(b, 5);
        // SAFETY: the suite accepts a Boolean with no borrowed data.
        assert_eq!(unsafe { mem_reporting(1) }, ok());
        assert_eq!(stats(a), (2, 20));
        assert_eq!(stats(b), (1, 5));
        // SAFETY: these are independent live handles owned by this test.
        unsafe {
            assert_eq!(resize_mem(c"grow".as_ptr(), 17, first), ok());
            assert_eq!(stats(a), (2, 24));
            assert_eq!(resize_mem(c"shrink".as_ptr(), 3, first), ok());
            assert_eq!(stats(a), (2, 10));
            assert_eq!(take_flat(next).unwrap().len(), 7);
            assert_eq!(stats(a), (1, 3));
            assert_eq!(free_mem(first), ok());
            assert_eq!(stats(a), (0, 0));
            assert_eq!(stats(b), (1, 5));
            assert_eq!(free_mem(other), ok());
            assert_eq!(free_mem(hidden), ok());
            assert_eq!(stats(b), (0, 0));
            assert_eq!(mem_reporting(0), ok());
        }
    }

    /// An idle plug-in that needs each result, including zero and false,
    /// and keeps the first result until after the next script.
    #[test]
    fn idle_scripts_retain_their_utf8_results() {
        let ask = |source: &CStr| {
            let (mut value, mut error) = (std::ptr::null_mut(), std::ptr::null_mut());
            // SAFETY: local outputs and the string are live throughout the call.
            let code = unsafe { execute_script(1, source.as_ptr(), 0, &mut value, &mut error) };
            (code, value, error)
        };
        let literal = c"'ready'";
        let mut ready = String::with_capacity(64);
        ready.push_str("ready");
        let storage = ready.as_ptr();
        let borrowed = std::cell::Cell::new(false);
        let mut host = |source: &str| match source {
            "'ready'" => {
                borrowed.set(source.as_ptr() == literal.as_ptr().cast());
                Ok(std::mem::take(&mut ready))
            }
            "''" => Ok(String::new()),
            "fail()" => Err("script error".into()),
            _ => Ok(source.to_owned()),
        };
        let take = |h| {
            // SAFETY: each answer is taken once.
            unsafe { taken_block(h) }
        };
        with_idle(None, 8, &mut host, || {
            by_itself(|| {
                let (code, first, error) = ask(literal);
                assert_eq!(code, 0);
                assert_eq!(take(error), b"\0");
                for src in [c"0", c"false", c"\u{754c}\u{9762}", c"''", c"fail()", c"42"] {
                    let (code, text, error) = ask(src);
                    let (text, error) = (take(text), take(error));
                    if src == c"fail()" {
                        assert_ne!(code, 0);
                        assert_eq!(text, b"\0");
                        assert_eq!(error, b"script error\0");
                    } else {
                        assert_eq!(code, 0);
                        let expected = if src == c"''" { c"" } else { src };
                        assert_eq!(text, expected.to_bytes_with_nul());
                        assert_eq!(error, b"\0");
                    }
                }
                let first = take(first);
                assert_eq!(first, b"ready\0");
                assert!(borrowed.get());
                assert_eq!(first.as_ptr(), storage);
            });
        });
    }

    /// A hook's script goes to BAE; its result comes back as a text handle,
    /// and the timestamp it reads afterwards is the one BAE gave after it.
    #[test]
    fn idle_hooks_run_scripts_through_bae() {
        unsafe extern "C" fn hook(
            _: ae::AEGP_GlobalRefcon,
            refcon: ae::AEGP_IdleRefcon,
            _: *mut ae::A_long,
        ) -> ae::A_Err {
            let (mut result, mut error) = (std::ptr::null_mut(), std::ptr::null_mut());
            let mut text = std::ptr::null_mut();
            // SAFETY: what a plug-in does in its hook; `refcon` is the test's
            // vector, every out value a local.
            unsafe {
                let err = execute_script(1, c"1+1".as_ptr(), 0, &mut result, &mut error);
                lock_mem(result, &mut text);
                let text = CStr::from_ptr(text.cast()).to_string_lossy().into_owned();
                let mut stamp = std::mem::zeroed::<ae::AEGP_TimeStamp>();
                current_timestamp(&mut stamp);
                (*refcon.cast::<Vec<String>>()).push(format!("{err} {text} {:?}", stamp.a));
                free_mem(result);
                free_mem(error);
            }
            ok()
        }
        let mut seen: Vec<String> = Vec::new();
        // SAFETY: the hook and its refcon outlive the idle call.
        unsafe { register_idle_hook(1, Some(hook), (&raw mut seen).cast()) };
        idle(None, 5, &mut |source| {
            set_idle_stamp(9);
            Ok(format!("ran {source}"))
        });
        assert_eq!(seen, ["0 ran 1+1 [9, 0, 0, 0]"]);
    }

    /// The error is a second answer, not the result code of ExecuteScript.
    #[test]
    fn a_plugin_gets_the_exception_in_the_error_handle() {
        let mut script = |source: &str| match source {
            "throw new Error('test 42')" => Err("Uncaught JavaScript exception: test 42".into()),
            "'ok'" => Ok("ok".into()),
            _ => Err("BAE is gone".into()),
        };
        with_scripts(&mut script, || {
            let ask = |source: &CStr| {
                let (mut value, mut error) = (std::ptr::null_mut(), std::ptr::null_mut());
                // SAFETY: the handles are read and freed once, with the script installed.
                unsafe {
                    let code = execute_script(1, source.as_ptr(), 0, &mut value, &mut error);
                    (code, taken_block(value), taken_block(error))
                }
            };
            let (code, value, error) = ask(c"throw new Error('test 42')");
            assert_eq!(code, 0);
            assert_eq!(value, b"\0");
            assert_eq!(error, b"Uncaught JavaScript exception: test 42\0");
            assert_eq!(ask(c"'ok'"), (0, b"ok\0".to_vec(), vec![0]));
            assert_ne!(ask(c"host offline").0, 0);
        });
    }

    /// In a click, for a changed parameter, in a dialog: BAE runs it too, and what it
    /// gives and what went wrong are told apart. None is run once the command is over.
    #[test]
    fn scripts_run_in_commands_that_are_not_of_a_frame() {
        let run = |source: &CStr| {
            let (mut result, mut error) = (std::ptr::null_mut(), std::ptr::null_mut());
            // SAFETY: a script that ends with 0, and places for both answers.
            unsafe {
                let err = execute_script(1, source.as_ptr(), 0, &mut result, &mut error);
                let said = [result, error].map(|handle| {
                    let mut text = std::ptr::null_mut();
                    if handle.is_null() {
                        return "none".to_owned();
                    }
                    lock_mem(handle, &mut text);
                    let text = CStr::from_ptr(text.cast()).to_string_lossy().into_owned();
                    free_mem(handle);
                    text
                });
                (err == ok(), said)
            }
        };
        let mut bae = |source: &str| match source {
            "app.version" => Ok("26.2".to_owned()),
            _ => Err("Error: no such thing".to_owned()),
        };
        with_scripts(&mut bae, || {
            assert_eq!(run(c"app.version"), (true, ["26.2".into(), String::new()]));
            let failed = [String::new(), "Error: no such thing".into()];
            assert_eq!(run(c"nothing()"), (false, failed));
        });
        assert_eq!(run(c"app.version").1, ["none", "none"]);
    }
}
