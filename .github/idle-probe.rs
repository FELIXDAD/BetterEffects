//! Direct measurement of ExecuteScript's return code and two output handles.
#![allow(clippy::unnecessary_cast)]
#[allow(dead_code)]
#[path = "examiner/log.rs"]
mod log;

use after_effects_sys as ae;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, Ordering};

static BASIC: AtomicPtr<ae::SPBasicSuite> = AtomicPtr::new(ptr::null_mut());
static ID: AtomicI32 = AtomicI32::new(0);
static SEEN: AtomicBool = AtomicBool::new(false);

unsafe fn with<T>(name: &[u8], version: i32, f: impl FnOnce(&T)) {
    let basic = unsafe { &*BASIC.load(Ordering::Acquire) };
    let mut slot = ptr::null();
    let n = name.as_ptr().cast();
    unsafe {
        let code = basic.AcquireSuite.unwrap()(n, version, &mut slot);
        if code == 0 && !slot.is_null() {
            f(&*slot.cast());
            basic.ReleaseSuite.unwrap()(n, version);
        } else {
            log::note(
                "acquire",
                &String::from_utf8_lossy(&name[..name.len() - 1]),
                "setup",
                code,
                "",
            );
        }
    }
}

unsafe fn inspect(mem: &ae::AEGP_MemorySuite1, h: ae::AEGP_MemHandle) -> String {
    if h.is_null() {
        return "none".into();
    }
    let mut size = 0;
    let mut p = ptr::null_mut();
    unsafe {
        let out = if mem.AEGP_GetMemHandleSize.unwrap()(h, &mut size) != 0 {
            "no size".into()
        } else if mem.AEGP_LockMemHandle.unwrap()(h, &mut p) != 0 {
            "not locked".into()
        } else {
            let bytes = if p.is_null() {
                &[][..]
            } else {
                std::slice::from_raw_parts(p.cast::<u8>(), (size as usize).min(300))
            };
            let text = String::from_utf8_lossy(bytes.split(|b| *b == 0).next().unwrap_or_default());
            let answer = format!("{size}:{text:?}");
            mem.AEGP_UnlockMemHandle.unwrap()(h);
            answer
        };
        mem.AEGP_FreeMemHandle.unwrap()(h);
        out
    }
}

unsafe fn ask(when: &str) {
    unsafe {
        with(ae::kAEGPUtilitySuite, 13, |u: &ae::AEGP_UtilitySuite6| {
            with(ae::kAEGPMemorySuite, 1, |m: &ae::AEGP_MemorySuite1| {
                for (name, script) in [
                    ("version", c"app.version"),
                    ("literal", c"'ready'"),
                    ("integer", c"0"),
                    ("boolean", c"false"),
                    ("unicode", c"'\\u754c\\u9762'"),
                    ("empty", c"''"),
                    ("null", c"null"),
                    ("void", c"void 0"),
                    ("exception", c"throw new Error('test 42')"),
                    ("next", c"(function(){return 'ok';})()"),
                ] {
                    let (mut value, mut error) = (ptr::null_mut(), ptr::null_mut());
                    log::at(&format!("{when} {name}"));
                    let id = ID.load(Ordering::Acquire) as ae::AEGP_PluginID;
                    let code = u.AEGP_ExecuteScript.unwrap()(
                        id,
                        script.as_ptr(),
                        0,
                        &mut value,
                        &mut error,
                    );
                    let reply = format!("result={} error={}", inspect(m, value), inspect(m, error));
                    log::note("AEGP_ExecuteScript", name, when, code, &reply);
                }
            });
        });
    }
    log::at(&format!("{when} done"));
}

unsafe extern "C" fn idle(
    _: ae::AEGP_GlobalRefcon,
    _: ae::AEGP_IdleRefcon,
    _: *mut ae::A_long,
) -> ae::A_Err {
    if !SEEN.swap(true, Ordering::AcqRel) {
        unsafe {
            ask("idle");
        }
    }
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn GeneralMain(
    basic: *mut ae::SPBasicSuite,
    _: ae::A_long,
    _: ae::A_long,
    id: ae::AEGP_PluginID,
    _: *mut ae::AEGP_GlobalRefcon,
) -> ae::A_Err {
    BASIC.store(basic, Ordering::Release);
    ID.store(id as i32, Ordering::Release);
    unsafe {
        ask("start");
        with(ae::kAEGPRegisterSuite, 6, |r: &ae::AEGP_RegisterSuite5| {
            let code = r.AEGP_RegisterIdleHook.unwrap()(id, Some(idle), ptr::null_mut());
            log::note("AEGP_RegisterIdleHook", "one shot", "start", code, "");
        });
    }
    0
}
