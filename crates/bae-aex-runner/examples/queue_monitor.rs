//! A general plug-in observing a short render. Only queries IDs supplied by its host.
#![allow(clippy::unnecessary_cast)]
#[allow(dead_code)]
#[path = "examiner/log.rs"]
mod log;

use after_effects_sys as ae;
use std::ptr;

type R = ae::AEGP_RenderQueueMonitorSuite1;
type Data = *mut ae::AEGP_RQM_BasicData;
type Mem = ae::AEGP_MemHandle;
type Id = ae::AEGP_RQM_SessionId;
type E = ae::A_Err;
static TOKEN: u8 = 0;

fn token() -> ae::AEGP_RQM_Refcon {
    (&raw const TOKEN).cast_mut().cast()
}

unsafe fn with<T>(basic: &ae::SPBasicSuite, name: &[u8], f: impl FnOnce(&T) -> E) -> E {
    let n = name.as_ptr().cast();
    let mut at = ptr::null();
    // SAFETY: the suite name is paired with its v1 table at each call site.
    unsafe {
        let err = basic.AcquireSuite.unwrap()(n, 1, &mut at);
        if err != 0 || at.is_null() {
            log::note("acquire", &String::from_utf8_lossy(name), "setup", err, "");
            return err;
        }
        let result = f(&*at.cast::<T>());
        basic.ReleaseSuite.unwrap()(n, 1);
        result
    }
}

unsafe fn observe(
    data: Data,
    title: &str,
    detail: String,
    f: impl FnOnce(&R, &ae::AEGP_MemorySuite1),
) -> E {
    // SAFETY: host-owned callback data and suite names.
    unsafe {
        static ORDER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);
        let index = ORDER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        log::note(
            "entered",
            title,
            "callback",
            0,
            &format!("{index} {:?}", std::thread::current().id()),
        );
        log::at(title);
        let Some(data) = data.as_ref() else {
            log::note("missing data", title, "callback", 1, "");
            return 1;
        };
        if data.aegp_refconPV != token() || data.pica_basicP.is_null() {
            log::note("unexpected context", title, "callback", 1, "");
            return 1;
        }
        log::note("listener", title, "callback", 0, &detail);
        let b = &*data.pica_basicP;
        with(b, ae::kAEGPRenderQueueMonitorSuite, |r: &R| {
            with(b, ae::kAEGPMemorySuite, |m| {
                f(r, m);
                0
            })
        })
    }
}

/// A fresh output belongs to the caller. Report the first bytes even if
/// the text was not UTF-16. Do not copy pixels or full output paths.
unsafe fn inspect(m: &ae::AEGP_MemorySuite1, h: Mem, text: bool) -> String {
    // SAFETY: the caller passes a fresh memory handle or null.
    unsafe { inspect_rows(m, h, text, 0) }
}

unsafe fn inspect_rows(m: &ae::AEGP_MemorySuite1, h: Mem, text: bool, width: usize) -> String {
    if h.is_null() {
        return "none".into();
    }
    let mut size = 0;
    let mut p = ptr::null_mut();
    // SAFETY: one lock and unlock of the handle returned to the caller.
    unsafe {
        let _ = m.AEGP_GetMemHandleSize.unwrap()(h, &mut size);
        let mut out = format!("{size}");
        if size > 0 && m.AEGP_LockMemHandle.unwrap()(h, &mut p) == 0 {
            if !p.is_null() {
                let b = std::slice::from_raw_parts(
                    p.cast::<u8>(),
                    (size as usize).min(if text { 120 } else { 8 }),
                );
                if text {
                    let utf: Vec<_> = b
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .copied()
                        .map(u16::from_ne_bytes)
                        .take_while(|v| *v != 0)
                        .collect();
                    let value = String::from_utf16_lossy(&utf);
                    if !value.contains(['/', '\\']) {
                        out.push_str(&format!(" {value:?}"));
                    }
                }
                out.push_str(&format!(" {:02x?}", &b[..b.len().min(8)]));
                if !text && (9..=16_777_216).contains(&size) {
                    let image = std::slice::from_raw_parts(p.cast::<u8>(), size as usize);
                    let stride = width.saturating_mul(4);
                    if stride >= 4 && stride <= image.len() - 4 {
                        out.push_str(&format!(" row={:02x?}", &image[stride - 4..stride + 4]));
                    }
                    out.push_str(&format!(" end={:02x?}", &image[image.len() - 8..]));
                }
            }
            m.AEGP_UnlockMemHandle.unwrap()(h);
        }
        m.AEGP_FreeMemHandle.unwrap()(h);
        out
    }
}

macro_rules! ask {
    ($r:ident, $name:ident, $when:expr, ($($v:expr),*), $result:expr) => {{
        log::at(stringify!($name));
        let code = $r.$name.unwrap()($($v),*);
        log::note(stringify!($name), "queue", $when, code, &$result);
        code
    }};
}

unsafe extern "C" fn start(p: Data, session: Id) -> E {
    // SAFETY: the session is live for this callback.
    unsafe {
        observe(p, "start", session.to_string(), |r, m| {
            let mut h = ptr::null_mut();
            ask!(
                r,
                AEGP_GetProjectName,
                "start",
                (session, &mut h),
                inspect(m, h, true)
            );
            h = ptr::null_mut();
            ask!(
                r,
                AEGP_GetAppVersion,
                "start",
                (session, &mut h),
                inspect(m, h, true)
            );
            let mut n = 0;
            ask!(
                r,
                AEGP_GetNumJobItems,
                "start",
                (session, &mut n),
                n.to_string()
            );
            for i in 0..n.min(3) {
                let mut id = 0;
                ask!(
                    r,
                    AEGP_GetJobItemID,
                    "start",
                    (session, i, &mut id),
                    format!("{i} {id}")
                );
            }
        })
    }
}

unsafe extern "C" fn item(p: Data, s: Id, i: Id) -> E {
    // SAFETY: the item is live and we only access reported entries.
    unsafe {
        observe(p, "item", format!("{s} {i}"), |r, m| {
            macro_rules! pairs {
                ($count:ident,$read:ident $(,$module:expr)?) => {{
                    let mut n = 0;
                    ask!(r,$count,"item",(s,i,$($module,)? &mut n),n.to_string());
                    for j in 0..n.min(80) {
                        let (mut k,mut v)=(ptr::null_mut(),ptr::null_mut());
                        ask!(r,$read,"item",(s,i,$($module,)? j,&mut k,&mut v),format!("{j} {} {}",inspect(m,k,true),inspect(m,v,true)));
                    }
                }};
            }
            pairs!(
                AEGP_GetNumJobItemRenderSettings,
                AEGP_GetJobItemRenderSetting
            );
            let mut n = 0;
            ask!(
                r,
                AEGP_GetNumJobItemOutputModules,
                "item",
                (s, i, &mut n),
                n.to_string()
            );
            for module in 0..n.min(2) {
                pairs!(
                    AEGP_GetNumJobItemOutputModuleSettings,
                    AEGP_GetJobItemOutputModuleSetting,
                    module
                );
                pairs!(
                    AEGP_GetNumJobItemOutputModuleProperties,
                    AEGP_GetJobItemOutputModuleProperty,
                    module
                );
                let mut warnings = 0;
                ask!(
                    r,
                    AEGP_GetNumJobItemOutputModuleWarnings,
                    "item",
                    (s, i, module, &mut warnings),
                    warnings.to_string()
                );
                for j in 0..warnings.min(3) {
                    let mut h = ptr::null_mut();
                    ask!(
                        r,
                        AEGP_GetJobItemOutputModuleWarning,
                        "item",
                        (s, i, module, j, &mut h),
                        inspect(m, h, true)
                    );
                }
            }
        })
    }
}

unsafe extern "C" fn frame(p: Data, s: Id, i: Id, f: Id) -> E {
    // SAFETY: the current frame and its properties are live.
    unsafe {
        observe(p, "frame", format!("{s} {i} {f}"), |r, m| {
            if !log::first("frame") {
                return;
            }
            let mut n = 0;
            ask!(
                r,
                AEGP_GetNumJobItemFrameProperties,
                "frame",
                (s, i, f, &mut n),
                n.to_string()
            );
            for j in 0..n.min(32) {
                let (mut k, mut v) = (ptr::null_mut(), ptr::null_mut());
                ask!(
                    r,
                    AEGP_GetJobItemFrameProperty,
                    "frame",
                    (s, i, f, j, &mut k, &mut v),
                    format!("{j} {} {}", inspect(m, k, true), inspect(m, v, true))
                );
            }
            let (mut w, mut h, mut thumb) = (20, 20, ptr::null_mut());
            ask!(
                r,
                AEGP_GetJobItemFrameThumbnail,
                "frame",
                (s, i, f, &mut w, &mut h, &mut thumb),
                format!("{w} {h} {}", inspect_rows(m, thumb, false, w as usize))
            );
        })
    }
}

unsafe extern "C" fn done(p: Data, s: Id, i: Id, end: ae::AEGP_RQM_FinishedStatus) -> E {
    // SAFETY: the host's data.
    unsafe {
        observe(p, "done", format!("{s} {i} {end}"), |r, m| {
            // A missing source may be reported only after the encoder closes.
            let mut count = 0;
            ask!(
                r,
                AEGP_GetNumJobItemOutputModules,
                "done",
                (s, i, &mut count),
                count.to_string()
            );
            for module in 0..count.min(4) {
                let mut warnings = 0;
                ask!(
                    r,
                    AEGP_GetNumJobItemOutputModuleWarnings,
                    "done",
                    (s, i, module, &mut warnings),
                    warnings.to_string()
                );
                for j in 0..warnings.min(3) {
                    let mut h = ptr::null_mut();
                    ask!(
                        r,
                        AEGP_GetJobItemOutputModuleWarning,
                        "done",
                        (s, i, module, j, &mut h),
                        inspect(m, h, true)
                    );
                }
            }
        })
    }
}

unsafe extern "C" fn finish(p: Data, s: Id) -> E {
    // SAFETY: the host's data.
    unsafe { observe(p, "finish", s.to_string(), |_, _| {}) }
}

unsafe extern "C" fn report(p: Data, s: Id, i: Id, error: ae::A_Boolean, _: Mem) -> E {
    // Distinguish repeated callbacks without inspecting or storing the log text.
    use std::sync::atomic::{AtomicUsize, Ordering};
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let n = COUNT.fetch_add(1, Ordering::Relaxed) + 1;
    // SAFETY: the host's data.
    unsafe { observe(p, "log", format!("{s} {i} {error} {n}"), |_, _| {}) }
}

static EVENTS: ae::AEGP_RQM_FunctionBlock1 = ae::AEGP_RQM_FunctionBlock1 {
    AEGP_RQM_RenderJobStarted: Some(start),
    AEGP_RQM_RenderJobItemStarted: Some(item),
    AEGP_RQM_RenderJobItemUpdated: Some(frame),
    AEGP_RQM_RenderJobItemEnded: Some(done),
    AEGP_RQM_RenderJobItemReportLog: Some(report),
    AEGP_RQM_RenderJobEnded: Some(finish),
};

/// # Safety
/// Called once by the host with a live suite table and plug-in ID.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn GeneralMain(
    basic: *mut ae::SPBasicSuite,
    _: ae::A_long,
    _: ae::A_long,
    id: ae::AEGP_PluginID,
    _: *mut ae::AEGP_GlobalRefcon,
) -> E {
    // SAFETY: the callback block and refcon have process lifetime.
    unsafe {
        with(&*basic, ae::kAEGPRenderQueueMonitorSuite, |r: &R| {
            let e = ask!(
                r,
                AEGP_RegisterListener,
                "start",
                (id, token(), &EVENTS),
                id.to_string()
            );
            if e != 0 {
                return e;
            }
            let e = ask!(
                r,
                AEGP_DeregisterListener,
                "start",
                (id, token()),
                id.to_string()
            );
            if e != 0 {
                return e;
            }
            ask!(
                r,
                AEGP_RegisterListener,
                "again",
                (id, token(), &EVENTS),
                id.to_string()
            )
        })
    }
}
