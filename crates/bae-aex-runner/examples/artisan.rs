//! Dual renderer probe for AE and the isolated BAE runner. Events are
//! observations, not a prescribed ordering of the host's calls.
#![allow(clippy::unnecessary_cast)] // SDK integer constants vary by platform.

use after_effects_sys as ae;
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

#[allow(dead_code)]
#[path = "examiner/log.rs"]
mod log;

type In = *const ae::PR_InData;
type Global = ae::PR_GlobalContextH;
type Instance = ae::PR_InstanceContextH;
type Render = ae::PR_RenderContextH;
type Handle = ae::PR_Handle;
const BAD: i32 = ae::A_Err_PARAMETER as i32;
static SCENE: u8 = 0;
static VIEW: u8 = 1;

fn number<T>(handle: *mut T) -> usize {
    if handle.is_null() {
        return 0;
    }
    // Preserve equality within a run without writing process addresses.
    static IDS: Mutex<Vec<usize>> = Mutex::new(Vec::new());
    let mut ids = IDS.lock().unwrap_or_else(|e| e.into_inner());
    let value = handle as usize;
    if let Some(i) = ids.iter().position(|v| *v == value) {
        return i + 1;
    }
    ids.push(value);
    ids.len()
}

fn event(mode: &str, action: &str, error: i32, value: impl std::fmt::Display) {
    static SERIAL: AtomicUsize = AtomicUsize::new(0);
    let at = SERIAL.fetch_add(1, Ordering::Relaxed);
    log::note(mode, action, &at.to_string(), error, &value.to_string());
}

unsafe fn mode(input: In) -> &'static str {
    // SAFETY: the host lends the input record for this callback.
    let tag = unsafe { (*input).aegp_refconPV };
    if tag == (&raw const VIEW).cast_mut().cast() {
        "view"
    } else if tag == (&raw const SCENE).cast_mut().cast() {
        "scene"
    } else {
        "unknown"
    }
}

macro_rules! slot {
    ($entry:expr) => {{
        let Some(method) = $entry else { return BAD };
        method
    }};
}

unsafe fn suite<T>(
    basic: *const ae::SPBasicSuite,
    name: &'static [u8],
    version: i32,
    visit: impl FnOnce(&T) -> i32,
) -> i32 {
    // SAFETY: the caller pairs T with this name and version. The suite
    // stays acquired for the visit and is not retained across callbacks.
    unsafe {
        let Some(basic) = basic.as_ref() else {
            return BAD;
        };
        let (Some(get), Some(release)) = (basic.AcquireSuite, basic.ReleaseSuite) else {
            return BAD;
        };
        let mut table = null();
        let err = get(name.as_ptr().cast(), version, &mut table);
        if err != 0 {
            return err as i32;
        }
        let result = table.cast::<T>().as_ref().map_or(BAD, visit);
        release(name.as_ptr().cast(), version);
        result
    }
}

/// # Safety
/// Called as a general plug-in with a live basic suite and plug-in ID.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn GeneralMain(
    basic: *mut ae::SPBasicSuite,
    _: i32,
    _: i32,
    id: i32,
    _: *mut ae::AEGP_GlobalRefcon,
) -> i32 {
    // SAFETY: both registration entries take the same layout. The callback
    // table is copied during registration. Keys and tags are static.
    unsafe {
        suite::<ae::AEGP_RegisterSuite5>(basic, ae::kAEGPRegisterSuite, 6, |io| {
            let api = ae::A_Version {
                majorS: ae::PR_ARTISAN_API_VERSION_MAJOR as i16,
                minorS: ae::PR_ARTISAN_API_VERSION_MINOR as i16,
            };
            let own = ae::A_Version {
                majorS: 1,
                minorS: 3,
            };
            // The one-shot viewer probe pairs both registrations by match name.
            // Normal runner tests also exercise separate names from one provider.
            let paired = log::folder()
                .as_ref()
                .is_some_and(|p| p.join("pair-view").is_file());
            for (method, key, label, tag, role) in [
                (
                    io.AEGP_RegisterArtisan,
                    c"BAE Test Scene",
                    c"BAE Scene",
                    &SCENE,
                    "scene",
                ),
                (
                    io.AEGP_RegisterInteractiveArtisan,
                    if paired {
                        c"BAE Test Scene"
                    } else {
                        c"BAE Test View"
                    },
                    c"BAE View",
                    &VIEW,
                    "view",
                ),
            ] {
                let Some(register) = method else {
                    event(role, "Register", BAD, "missing");
                    continue;
                };
                let mut calls: ae::PR_ArtisanEntryPoints = std::mem::zeroed();
                calls.global_setup_func0 = Some(start);
                calls.global_setdown_func0 = Some(stop);
                calls.setup_instance_func0 = Some(open);
                calls.setdown_instance_func0 = Some(close);
                calls.flatten_instance_func0 = Some(flatten);
                calls.do_instance_dialog_func0 = Some(options);
                calls.global_do_about_func0 = Some(about);
                calls.frame_setup_func0 = Some(begin);
                calls.frame_setdown_func0 = Some(end);
                calls.render_func = Some(draw);
                calls.query_func0 = Some(query);
                log::at(role);
                let error = register(
                    api,
                    own,
                    id,
                    std::ptr::from_ref(tag).cast_mut().cast(),
                    key.as_ptr(),
                    label.as_ptr(),
                    &mut calls,
                );
                event(role, "Register", error, id);
            }
            // Keep the other entry observable even if one registration failed.
            0
        })
    }
}

// Observe ancestry and private handles separately. Never make one suite
// result a precondition for the renderer to continue.
unsafe fn inspect(p: In, g: Global, i: Instance, r: Render, q: ae::PR_QueryContextH) {
    // SAFETY: all supplied contexts are borrowed from the current callback.
    unsafe {
        let role = mode(p);
        let code = suite::<ae::AEGP_ArtisanUtilSuite1>(
            (*p).pica_basicP,
            ae::kAEGPArtisanUtilSuite,
            1,
            |io| {
                macro_rules! read {
                    ($slot:ident, $key:expr) => {{
                        let mut handle = null_mut();
                        let code = slot!(io.$slot)($key, &mut handle);
                        event(role, stringify!($slot), code, number(handle));
                    }};
                }
                read!(AEGP_GetGlobalContextFromInstanceContext, i);
                read!(AEGP_GetGlobalData, g);
                read!(AEGP_GetInstanceData, i);
                if !r.is_null() {
                    read!(AEGP_GetInstanceContextFromRenderContext, r);
                    read!(AEGP_GetRenderData, r);
                }
                if !q.is_null() {
                    read!(AEGP_GetInstanceContextFromQueryContext, q);
                }
                0
            },
        );
        if code != 0 {
            event(role, "ArtisanUtil", code, number(i));
        }
    }
}

unsafe extern "C" fn start(p: In, g: Global, out: *mut Handle) -> i32 {
    // SAFETY: the probe owns no private data. The host supplies the output.
    unsafe {
        let Some(out) = out.as_mut() else { return BAD };
        *out = null_mut();
        event(mode(p), "GlobalSetup", 0, number(g));
    }
    0
}

unsafe extern "C" fn stop(p: In, g: Global, _: Handle) -> i32 {
    // SAFETY: host input is live throughout the callback.
    event(unsafe { mode(p) }, "GlobalSetdown", 0, number(g));
    0
}

// Odd length makes any outer size header and padding observable in an AEP.
const INITIAL: [u8; 9] = *b"BAE3DR01\0";
type Marker = [u8; INITIAL.len()];

unsafe fn access(p: In, h: Handle, edit: impl FnOnce(&mut Marker)) -> i32 {
    if h.is_null() {
        return BAD;
    }
    // SAFETY: the owner provides a valid handle. Check the size and keep
    // the pointer inside the lock. The marker has byte alignment.
    unsafe {
        suite::<ae::AEGP_MemorySuite1>((*p).pica_basicP, ae::kAEGPMemorySuite, 1, |mem| {
            let mut size = 0;
            let code = slot!(mem.AEGP_GetMemHandleSize)(h, &mut size);
            event(mode(p), "BlockSize", code, size);
            if code != 0 || size as usize != INITIAL.len() {
                return BAD;
            }
            let mut addr = null_mut();
            let unlock = slot!(mem.AEGP_UnlockMemHandle);
            let code = slot!(mem.AEGP_LockMemHandle)(h, &mut addr);
            if code != 0 {
                return code;
            }
            if let Some(marker) = addr.cast::<Marker>().as_mut() {
                edit(marker);
                event(mode(p), "Marker", 0, format!("{marker:?}"));
            }
            let code = unlock(h);
            if addr.is_null() { BAD } else { code }
        })
    }
}

unsafe fn copy(p: In, from: Handle, out: *mut Handle) -> i32 {
    // SAFETY: the caller provides an output slot. Never return the input
    // handle itself, which remains owned by the caller.
    unsafe {
        let Some(out) = out.as_mut() else { return BAD };
        *out = null_mut();
        let mut bytes = INITIAL;
        if !from.is_null() {
            let code = access(p, from, |b| bytes = *b);
            if code != 0 {
                return code;
            }
        }
        suite::<ae::AEGP_MemorySuite1>((*p).pica_basicP, ae::kAEGPMemorySuite, 1, |mem| {
            let mut h = null_mut();
            let free = slot!(mem.AEGP_FreeMemHandle);
            let code = slot!(mem.AEGP_NewMemHandle)(
                (*p).aegp_plug_id,
                c"BAE Renderer".as_ptr(),
                INITIAL.len() as _,
                0,
                &mut h,
            );
            if code != 0 {
                return code;
            }
            let code = access(p, h, |b| *b = bytes);
            if code == 0 {
                *out = h;
            } else {
                free(h);
            }
            code
        })
    }
}

unsafe extern "C" fn about(p: In, g: Global, _: Handle) -> i32 {
    // SAFETY: borrowed host input.
    event(unsafe { mode(p) }, "About", 0, number(g));
    0
}

unsafe extern "C" fn options(
    p: In,
    _: Global,
    i: Instance,
    _: Handle,
    data: Handle,
    out: *mut ae::PR_DialogResult,
) -> i32 {
    // SAFETY: a private instance handle and the host's decision slot.
    unsafe {
        let Some(out) = out.as_mut() else { return BAD };
        *out = ae::PR_DialogResult_NO_CHANGE as _;
        if mode(p) == "view" {
            return 0;
        }
        let code = access(p, data, |b| b[8] ^= 1);
        if code == 0 {
            *out = ae::PR_DialogResult_CHANGE_MADE as _;
        }
        event(mode(p), "Options", code, number(i));
        code
    }
}

unsafe extern "C" fn open(
    p: In,
    g: Global,
    i: Instance,
    _: Handle,
    flags: ae::PR_InstanceFlags,
    flat: Handle,
    out: *mut Handle,
) -> i32 {
    // SAFETY: the host supplies a writable slot and a live input.
    unsafe {
        let code = copy(p, flat, out);
        inspect(p, g, i, null_mut(), null_mut());
        event(
            mode(p),
            "InstanceSetup",
            code,
            format!("{} {} {flags} flat={}", number(g), number(i), number(flat)),
        );
        code
    }
}

unsafe extern "C" fn close(p: In, _: Global, i: Instance, _: Handle, data: Handle) -> i32 {
    // SAFETY: dispose only the instance copy, never the saved block.
    unsafe {
        let code =
            suite::<ae::AEGP_MemorySuite1>((*p).pica_basicP, ae::kAEGPMemorySuite, 1, |mem| {
                slot!(mem.AEGP_FreeMemHandle)(data)
            });
        event(mode(p), "InstanceSetdown", code, number(i));
        code
    }
}

unsafe extern "C" fn flatten(
    p: In,
    _: Global,
    i: Instance,
    _: Handle,
    data: Handle,
    out: *mut Handle,
) -> i32 {
    // SAFETY: copy the state into a separate host-owned memory handle.
    unsafe {
        let code = copy(p, data, out);
        event(mode(p), "Flatten", code, number(i));
        code
    }
}

unsafe extern "C" fn begin(
    p: In,
    _: Global,
    i: Instance,
    r: Render,
    _: Handle,
    _: Handle,
    out: *mut Handle,
) -> i32 {
    // SAFETY: only the host's output slot is written.
    unsafe {
        let Some(out) = out.as_mut() else { return BAD };
        *out = null_mut();
        event(
            mode(p),
            "FrameSetup",
            0,
            format!("{} {}", number(i), number(r)),
        );
    }
    0
}

unsafe extern "C" fn end(
    p: In,
    _: Global,
    _: Instance,
    r: Render,
    _: Handle,
    _: Handle,
    _: Handle,
) -> i32 {
    // SAFETY: the host keeps p live until this function returns.
    event(unsafe { mode(p) }, "FrameSetdown", 0, number(r));
    0
}

unsafe extern "C" fn move_to(x: f64, y: f64) {
    event("view", "Move", 0, format!("{x},{y}"));
}

unsafe extern "C" fn line_to(x: f64, y: f64) {
    event("view", "Line", 0, format!("{x},{y}"));
}

unsafe extern "C" fn pen_size(x: f64, y: f64) {
    event("view", "Pen", 0, format!("{x},{y}"));
}

unsafe extern "C" fn fore_color(value: *const ae::A_Color) {
    // SAFETY: the host lends a color during this callback.
    if let Some(c) = unsafe { value.as_ref() } {
        event(
            "view",
            "Color",
            0,
            format!("{},{},{},{}", c.red, c.green, c.blue, c.alpha),
        );
    }
}

unsafe fn inspect_window(
    io: &ae::AEGP_QueryXformSuite2,
    q: ae::PR_QueryContextH,
    kind: u32,
) -> i32 {
    // SAFETY: all outputs are writable and the private marker outlives the session.
    unsafe {
        let marker = (&raw const VIEW).cast_mut().cast();
        let mut window = null_mut();
        let code = slot!(io.AEGP_QueryWindowRef)(q, &mut window);
        event("view", "Window", code, number(window));
        let has_window = code == 0 && !window.is_null();
        let mut previous = null_mut();
        let get = slot!(io.AEGP_QueryGetData)(q, 0, &mut previous);
        event("view", "GetData", get, number(previous));
        let set = slot!(io.AEGP_QuerySetData)(q, 0, marker);
        event("view", "SetData", set, number(marker));
        let mut same = null_mut();
        if set == 0 {
            let code = slot!(io.AEGP_QueryGetData)(q, 0, &mut same);
            event("view", "DataAfterSet", code, number(same));
            if code == 0 && same != marker {
                return BAD;
            }
        }
        let mut same = null_mut();
        if kind == ae::PR_QueryType_INTERACTIVE_WINDOW_CLEAR as u32 {
            let mut bounds = std::mem::zeroed();
            let code = slot!(io.AEGP_QueryWindowClear)(q, &mut same, &mut bounds);
            event(
                "view",
                "Clear",
                code,
                format!("{} {bounds:?}", number(same)),
            );
            if has_window && same != window {
                return BAD;
            }
            return code;
        }
        if kind == ae::PR_QueryType_INTERACTIVE_WINDOW_FROZEN_PROXY as u32 {
            let mut on = 0;
            let code = slot!(io.AEGP_QueryFrozenProxy)(q, &mut on);
            event("view", "Frozen", code, on);
            return code;
        }
        if kind == ae::PR_QueryType_INTERACTIVE_DRAW_PROCS as u32 {
            let mut procs: ae::PR_InteractiveDrawProcs = std::mem::zeroed();
            procs.move_to_func = Some(move_to);
            procs.line_to_func = Some(line_to);
            procs.pen_size_func = Some(pen_size);
            procs.fore_color_func = Some(fore_color);
            let code = slot!(io.AEGP_QueryDrawProcs)(q, &mut procs);
            event("view", "DrawProcs", code, number(window));
            return code;
        }
        if kind == ae::PR_QueryType_PREPARE_FOR_LINE_DRAWING as u32 {
            let (mut rect, mut origin, mut scale) =
                (std::mem::zeroed(), std::mem::zeroed(), std::mem::zeroed());
            let code = slot!(io.AEGP_QueryPrepareForLineDrawing)(
                q,
                &mut same,
                &mut rect,
                &mut origin,
                &mut scale,
            );
            let (w, h) = (rect.right, rect.bottom);
            event(
                "view",
                "Prepare",
                code,
                format!("{w},{h} {},{} {},{}", origin.x, origin.y, scale.x, scale.y),
            );
            if has_window && same != window {
                return BAD;
            }
            return code;
        }
        if kind == ae::PR_QueryType_UNPREPARE_FOR_LINE_DRAWING as u32 {
            let code = slot!(io.AEGP_QueryUnprepareForLineDrawing)(q, &mut same);
            event("view", "Unprepare", code, number(same));
            if has_window && same != window {
                return BAD;
            }
            return code;
        }
        if kind == ae::PR_QueryType_INTERACTIVE_SWAP_BUFFER as u32 {
            let mut dst = null_mut();
            let code = slot!(io.AEGP_QuerySwapBuffer)(q, &mut same, &mut dst);
            event("view", "Swap", code, number(dst));
            if (has_window && same != window) || dst.is_null() {
                return BAD;
            }
            return code;
        }
        0
    }
}

unsafe extern "C" fn query(
    p: In,
    g: Global,
    i: Instance,
    q: ae::PR_QueryContextH,
    kind: ae::PR_QueryType,
    _: Handle,
    _: Handle,
) -> i32 {
    // SAFETY: host input and query context live through this visit only.
    unsafe {
        let role = mode(p);
        event(
            role,
            "Query",
            0,
            format!("{} {} {kind}", number(i), number(q)),
        );
        inspect(p, g, i, null_mut(), q);
        if kind != ae::PR_QueryType_TRANSFORM as ae::PR_QueryType {
            if role == "view" {
                return suite::<ae::AEGP_QueryXformSuite2>(
                    (*p).pica_basicP,
                    ae::kAEGPQueryXformSuite,
                    4,
                    |io| inspect_window(io, q, kind),
                );
            }
            return 0;
        }
        suite::<ae::AEGP_QueryXformSuite2>((*p).pica_basicP, ae::kAEGPQueryXformSuite, 4, |io| {
            let (mut src, mut dst) = (0, 0);
            let mut matrix = std::mem::zeroed();
            macro_rules! read {
                ($slot:ident) => {{
                    let mut value = std::mem::zeroed();
                    let code = slot!(io.$slot)(q, &mut value);
                    event(role, stringify!($slot), code, format!("{value:?}"));
                }};
            }
            read!(AEGP_QueryXformGetComp);
            read!(AEGP_QueryXformGetLayer);
            read!(AEGP_QueryXformGetCamera);
            read!(AEGP_QueryXformGetTransformTime);
            read!(AEGP_QueryXformGetViewTime);
            let a = slot!(io.AEGP_QueryXformGetSrcType)(q, &mut src);
            let b = slot!(io.AEGP_QueryXformGetDstType)(q, &mut dst);
            let c = slot!(io.AEGP_QueryXformGetXform)(q, &mut matrix);
            event(
                role,
                "Transform",
                c,
                format!("src={src} dst={dst} err={a},{b} {matrix:?}"),
            );
            if c != 0 {
                return c;
            }
            // The test can supply its own transform. Never echo AE's empty
            // result: attempting to decompose it produces error 17::45.
            let values = matrix.mat;
            if log::folder()
                .as_ref()
                .is_some_and(|p| p.join("identity").is_file())
            {
                matrix.mat = [
                    [1., 0., 0., 0.],
                    [0., 1., 0., 0.],
                    [0., 0., 1., 0.],
                    [0., 0., 0., 1.],
                ];
            } else if values == [[0.; 4]; 4] {
                event(role, "NoTransform", 0, number(q));
                return 0;
            }
            let err = slot!(io.AEGP_QueryXformSetXform)(q, &mut matrix);
            event(role, "ReturnTransform", err, number(q));
            err
        })
    }
}

unsafe fn inspect_view(
    basic: *const ae::SPBasicSuite,
    io: &ae::AEGP_CanvasSuite8,
    r: Render,
) -> i32 {
    // SAFETY: exact outputs borrowed during this interactive render.
    unsafe {
        macro_rules! read {
            ($name:ident, $($arg:expr),+) => {{
                let code = slot!(io.$name)(r, $($arg),+);
                event("view", stringify!($name), code, number(r));
                code
            }};
        }
        let mut window = null_mut();
        read!(AEGP_GetPlatformWindowRef, &mut window);
        let (mut sx, mut sy, mut x, mut y) = (0., 0., 0, 0);
        let mut rect = std::mem::zeroed();
        let mut fallow = std::mem::zeroed();
        read!(AEGP_GetViewportScale, &mut sx, &mut sy);
        read!(AEGP_GetViewportOrigin, &mut x, &mut y);
        read!(AEGP_GetViewportRect, &mut rect);
        read!(AEGP_GetFallowColor, &mut fallow);
        let mut last = null_mut();
        let cached = read!(AEGP_GetInteractiveCachedBuffer, &mut last);
        if cached == 0 && !last.is_null() {
            let code = suite::<ae::AEGP_WorldSuite3>(basic, ae::kAEGPWorldSuite, 3, |w| {
                let (mut width, mut height, mut depth) = (0, 0, 0);
                let dims = slot!(w.AEGP_GetSize)(last, &mut width, &mut height);
                let kind = slot!(w.AEGP_GetType)(last, &mut depth);
                event(
                    "view",
                    "CachedSize",
                    dims,
                    format!("{width}x{height} type={depth} err={kind}"),
                );
                if dims != 0 || kind != 0 || width <= 0 || height <= 0 {
                    return BAD;
                }
                macro_rules! first {
                    ($get:ident, $ty:ty) => {{
                        let mut addr = null_mut();
                        let result = slot!(w.$get)(last, &mut addr);
                        if result != 0 || addr.is_null() {
                            return BAD;
                        }
                        let pixel = std::ptr::read_unaligned(addr.cast::<[$ty; 4]>());
                        event("view", "CachedPixel", result, format!("{pixel:?}"));
                        result
                    }};
                }
                match depth as u32 {
                    1 => first!(AEGP_GetBaseAddr8, u8),
                    2 => first!(AEGP_GetBaseAddr16, u16),
                    3 => first!(AEGP_GetBaseAddr32, f32),
                    _ => BAD,
                }
            });
            event("view", "ReadCached", code, number(last));
        }
        event(
            "view",
            "Viewport",
            0,
            format!(
                "{} {sx},{sy} {x},{y} {rect:?} {fallow:?} cached={}",
                number(window),
                number(last)
            ),
        );
        let (mut on, mut width, mut height, mut channel, mut stops, mut cms, mut key) =
            (0, 0, 0, 0, 0., 0, 0);
        let (mut a, mut b) = (std::mem::zeroed(), std::mem::zeroed());
        read!(AEGP_GetInteractiveCheckerboard, &mut on);
        read!(AEGP_GetInteractiveCheckerboardSize, &mut width, &mut height);
        read!(AEGP_GetInteractiveCheckerboardColors, &mut a, &mut b);
        read!(AEGP_GetInteractiveDisplayChannel, &mut channel);
        read!(AEGP_GetInteractiveExposure, &mut stops);
        read!(AEGP_GetColorTransform, &mut cms, &mut key, null_mut());
        event(
            "view",
            "Display",
            0,
            format!("{on} {width} {height} {a:?} {b:?} {channel} {stops} {cms} {key}"),
        );
        if window.is_null() || sx <= 0. || sy <= 0. || width == 0 || height == 0 {
            return BAD;
        }
        0
    }
}

unsafe extern "C" fn draw(
    p: In,
    g: Global,
    i: Instance,
    r: Render,
    _: Handle,
    instance: Handle,
    _: Handle,
) -> i32 {
    // A texture request can re-enter this renderer. Do not recurse into
    // checkouts on the nested draw, even when the host changes threads.
    static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if BUSY.swap(true, Ordering::AcqRel) {
        return ae::PF_Interrupt_CANCEL as i32;
    }
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            BUSY.store(false, Ordering::Release);
        }
    }
    let _reset = Reset;
    // SAFETY: all suites and worlds are borrowed only during this render.
    unsafe {
        let role = mode(p);
        let basic = (*p).pica_basicP;
        inspect(p, g, i, r, null_mut());
        event(role, "Render", 0, format!("{} {}", number(i), number(r)));
        // Only the isolated runner tests supply these private option blocks.
        // Never inject a fault when a real application hosts this probe.
        // A plug-in sees the compatibility path from current_exe() on
        // Windows and macOS. Check the real invocation and runner marker.
        #[cfg(any(windows, target_os = "macos"))]
        let program = std::env::args_os()
            .next()
            .map(std::path::PathBuf::from)
            .filter(|_| {
                #[cfg(windows)]
                let marker = "BAE_AEX_ENDS_WITH";
                #[cfg(target_os = "macos")]
                let marker = "BAE_AEX_PROGRESS";
                std::env::var_os(marker).is_some()
            });
        #[cfg(not(any(windows, target_os = "macos")))]
        let program = std::env::current_exe().ok();
        if program
            .is_some_and(|path| path.file_stem() == Some(std::ffi::OsStr::new("bae-aex-runner")))
        {
            let mut marker = INITIAL;
            if access(p, instance, |b| marker = *b) == 0 {
                match &marker {
                    b"TEST-EXIT" => std::process::exit(81),
                    b"TEST-WAIT" => std::thread::sleep(std::time::Duration::from_secs(8)),
                    _ => {}
                }
            }
        }
        let result = suite::<ae::AEGP_CanvasSuite8>(basic, ae::kAEGPCanvasSuite, 14, |io| {
            let (mut bins, mut count) = (0, 0);
            let mut time = std::mem::zeroed();
            let mut step = std::mem::zeroed();
            let mut roi = std::mem::zeroed();
            let b = slot!(io.AEGP_GetNumBinsToRender)(r, &mut bins);
            let n = slot!(io.AEGP_GetNumLayersToRender)(r, &mut count);
            let t = slot!(io.AEGP_GetCompRenderTime)(r, &mut time, &mut step);
            let e = slot!(io.AEGP_GetROI)(r, &mut roi);
            event(role, "Bins", b, bins);
            let mut initial = -1;
            let code = slot!(io.AEGP_GetBinType)(r, &mut initial);
            event(role, "InitialBinType", code, initial);
            let work = slot!(io.AEGP_ReportArtisanProgress)(r, 0, 1);
            event(role, "Progress", work, 0);
            if work == ae::PF_Interrupt_CANCEL as i32 {
                return work;
            }
            event(role, "Layers", n, count);
            event(role, "Time", t, format!("{time:?} {step:?}"));
            event(role, "ROI", e, format!("{roi:?}"));
            let (mut field, mut blank) = (-1, 0);
            let f = slot!(io.AEGP_GetFieldRender)(r, &mut field);
            event(role, "Field", f, field);
            let empty = slot!(io.AEGP_IsBlankCanvas)(r, &mut blank);
            event(role, "Blank", empty, blank);
            let sample = time;
            if t == 0 && sample.scale > 0 {
                let mut selected = null_mut();
                let code =
                    suite::<ae::AEGP_CameraSuite2>(basic, ae::kAEGPCameraSuite, 2, |camera| {
                        slot!(camera.AEGP_GetCamera)(r, &sample, &mut selected)
                    });
                event(role, "AEGP_GetCamera", code, number(selected));
            }
            let shutter = slot!(io.AEGP_GetCompShutterTime)(r, &mut time, &mut step);
            event(role, "Shutter", shutter, format!("{time:?} {step:?}"));
            let mut ds = std::mem::zeroed();
            let code = slot!(io.AEGP_GetRenderDownsampleFactor)(r, &mut ds);
            event(role, "Downsample", code, format!("{ds:?}"));
            if code == 0 {
                let mut other = ae::AEGP_DownsampleFactor { xS: 3, yS: 2 };
                let changed = slot!(io.AEGP_SetRenderDownsampleFactor)(r, &mut other);
                event(role, "SetDownsample", changed, format!("{other:?}"));
                if changed == 0 {
                    let check = slot!(io.AEGP_GetRenderDownsampleFactor)(r, &mut other);
                    event(role, "ChangedDownsample", check, format!("{other:?}"));
                    let restored = slot!(io.AEGP_SetRenderDownsampleFactor)(r, &mut ds);
                    event(role, "RestoreDownsample", restored, format!("{ds:?}"));
                    if restored != 0 {
                        return restored;
                    }
                }
            }
            if n == 0 {
                for index in 0..count {
                    let mut layer = null_mut();
                    let code = slot!(io.AEGP_GetNthLayerContextToRender)(r, index, &mut layer);
                    event(role, "Layer", code, format!("{index} {}", number(layer)));
                    if code == 0 && !layer.is_null() {
                        macro_rules! read {
                            ($f:ident $(, $arg:expr)*) => {{
                                let mut value = std::mem::zeroed();
                                let code = slot!(io.$f)(r, layer, $($arg,)* &mut value);
                                event(role, stringify!($f), code, format!("{value:?}"));
                            }};
                        }
                        read!(AEGP_GetTopLayerFromLayerContext);
                        read!(AEGP_GetTrackMatteContext);
                        read!(AEGP_ArtisanMustRenderAsLayer);
                        read!(AEGP_GetNumberOfSoftwareEffects);
                        let mut top = null_mut();
                        let mut part = -1;
                        let sub = slot!(io.AEGP_GetLayerAndSubLayerFromLayerContext)(
                            r, layer, &mut top, &mut part,
                        );
                        event(role, "Sublayer", sub, format!("{} {part}", number(top)));
                        if t == 0 {
                            read!(AEGP_GetRenderLayerToWorldXform, &sample);
                            read!(AEGP_GetRenderLayerToWorldXform2D3D, &sample, 1);
                            read!(AEGP_GetRenderLayerBounds, &sample);
                            read!(AEGP_GetRenderOpacity, &sample);
                            read!(AEGP_IsRenderLayerActive, &sample);
                            read!(AEGP_MapCompToLayerTime, &sample);
                        }
                        let mut handle = null_mut();
                        let result = slot!(io.AEGP_GetLayerFromLayerContext)(r, layer, &mut handle);
                        event(role, "LayerHandle", result, number(handle));
                        if result == 0
                            && !handle.is_null()
                            && log::folder()
                                .as_ref()
                                .is_some_and(|p| p.join("textures").exists())
                        {
                            for request in ["Generated", "PlacedReceipt", "TextureReceipt"] {
                                let mut receipt = null_mut();
                                let mut image = null_mut();
                                let code = match request {
                                    "Generated" => slot!(io.AEGP_GenerateRenderReceipt)(
                                        r,
                                        layer,
                                        -1,
                                        &mut receipt,
                                    ),
                                    "PlacedReceipt" => slot!(io.AEGP_RenderLayerPlusWithReceipt)(
                                        r,
                                        handle,
                                        layer,
                                        0,
                                        &mut receipt,
                                        &mut image,
                                    ),
                                    _ => slot!(io.AEGP_RenderTextureWithReceipt)(
                                        r,
                                        layer,
                                        0,
                                        -1,
                                        null_mut(),
                                        null_mut(),
                                        null_mut(),
                                        &mut receipt,
                                        &mut image,
                                    ),
                                };
                                event(role, request, code, number(receipt));
                                if code != 0 {
                                    continue;
                                }
                                if !image.is_null() {
                                    let release = slot!(io.AEGP_DisposeTexture)(r, layer, image);
                                    event(role, "ReturnReceiptPixels", release, request);
                                }
                                if !receipt.is_null() {
                                    let mut status = 0;
                                    let check = slot!(io.AEGP_CheckRenderReceipt)(
                                        r,
                                        layer,
                                        receipt,
                                        1,
                                        -1,
                                        &mut status,
                                    );
                                    event(role, "ReceiptStatus", check, status);
                                    let release = slot!(io.AEGP_DisposeRenderReceipt)(receipt);
                                    event(role, "DisposeReceipt", release, request);
                                }
                            }
                            for whole in [false, true] {
                                let mut image = null_mut();
                                let code = if whole {
                                    slot!(io.AEGP_RenderLayerPlus)(r, handle, layer, 0, &mut image)
                                } else {
                                    slot!(io.AEGP_RenderTexture)(
                                        r,
                                        layer,
                                        0,
                                        null_mut(),
                                        null_mut(),
                                        null_mut(),
                                        &mut image,
                                    )
                                };
                                let name = if whole { "Whole" } else { "Texture" };
                                event(role, name, code, number(image));
                                if code == 0 && !image.is_null() {
                                    let mut pixel = [0u8; 4];
                                    let sample = suite::<ae::AEGP_WorldSuite3>(
                                        basic,
                                        ae::kAEGPWorldSuite,
                                        3,
                                        |w| {
                                            let mut addr = null_mut();
                                            let mut kind = 0;
                                            let code = slot!(w.AEGP_GetType)(image, &mut kind);
                                            if code != 0 || kind != 1 {
                                                return BAD;
                                            }
                                            let code = slot!(w.AEGP_GetBaseAddr8)(image, &mut addr);
                                            if code == 0 && !addr.is_null() {
                                                pixel = std::ptr::read_unaligned(addr.cast());
                                            }
                                            code
                                        },
                                    );
                                    event(role, "InputPixel", sample, format!("{name} {pixel:?}"));
                                    let release = slot!(io.AEGP_DisposeTexture)(r, layer, image);
                                    event(role, "Release", release, name);
                                }
                            }
                            let mut id = 0;
                            let err = suite::<ae::AEGP_LayerSuite9>(
                                basic,
                                ae::kAEGPLayerSuite,
                                15,
                                |layers| slot!(layers.AEGP_GetLayerID)(handle, &mut id),
                            );
                            event(role, "LayerID", err, id);
                        }
                    }
                }
            }
            let mut world = null_mut();
            let result = if role == "view" {
                let view = inspect_view(basic, io, r);
                let code = slot!(io.AEGP_GetInteractiveBuffer)(r, &mut world);
                event("view", "AEGP_GetInteractiveBuffer", code, number(world));
                if code != 0 { code } else { view }
            } else {
                let mut comp = null_mut();
                let code = slot!(io.AEGP_GetCompToRender)(r, &mut comp);
                event(role, "Comp", code, number(comp));
                if code != 0 {
                    return code;
                }
                slot!(io.AEGP_GetCompDestinationBuffer)(r, comp, &mut world)
            };
            event(role, "Target", result, number(world));
            if result != 0 {
                return result;
            }
            if world.is_null() {
                return BAD;
            }
            let drawn = suite::<ae::AEGP_WorldSuite3>(basic, ae::kAEGPWorldSuite, 3, |w| {
                paint(w, world, role)
            });
            // Inspect other bins only after sampling and drawing the initial one.
            if b == 0 {
                for index in 0..bins {
                    let chosen = slot!(io.AEGP_SetNthBin)(r, index);
                    event(role, "SelectBin", chosen, index);
                    if chosen == 0 {
                        let mut kind = -1;
                        let code = slot!(io.AEGP_GetBinType)(r, &mut kind);
                        event(role, "BinType", code, kind);
                        let mut layers = 0;
                        let code = slot!(io.AEGP_GetNumLayersToRender)(r, &mut layers);
                        event(role, "BinLayers", code, layers);
                    }
                }
            }
            if n == 0 && count > 0 {
                let code = slot!(io.AEGP_SetArtisanLayerProgress)(r, count, count);
                event(role, "LayerProgress", code, count);
                if code == ae::PF_Interrupt_CANCEL as i32 {
                    return code;
                }
            }
            let work = slot!(io.AEGP_ReportArtisanProgress)(r, 1, 1);
            event(role, "Progress", work, 1);
            if work == ae::PF_Interrupt_CANCEL as i32 {
                work
            } else {
                drawn
            }
        });
        event(role, "Rendered", result, number(r));
        result
    }
}

unsafe fn paint(w: &ae::AEGP_WorldSuite3, world: ae::AEGP_WorldH, role: &str) -> i32 {
    let (mut width, mut height, mut row, mut kind) = (0, 0, 0, 0);
    // SAFETY: all outputs are writable and the host lent this destination
    // through the render call. Respect the byte stride and do not fill padding.
    unsafe {
        let dims = slot!(w.AEGP_GetSize)(world, &mut width, &mut height);
        let stride = slot!(w.AEGP_GetRowBytes)(world, &mut row);
        let depth = slot!(w.AEGP_GetType)(world, &mut kind);
        event(
            role,
            "World",
            dims,
            format!("{width}x{height} stride={row} type={kind} err={stride},{depth}"),
        );
        if dims != 0 || stride != 0 || depth != 0 || width <= 0 || height <= 0 {
            return BAD;
        }
        macro_rules! fill {
            ($get:ident,$one:expr,$zero:expr) => {{
                let mut addr = null_mut();
                let err = slot!(w.$get)(world, &mut addr);
                if err != 0 {
                    return err;
                }
                let pixel = if role == "view" {
                    [$one, $zero, $zero, $one]
                } else {
                    [$one, $zero, $one, $zero]
                };
                let size = std::mem::size_of_val(&pixel);
                let Ok(stride) = usize::try_from(row) else {
                    return BAD;
                };
                if addr.is_null()
                    || width as usize > stride / size
                    || stride
                        .checked_mul(height as usize)
                        .is_none_or(|n| n > isize::MAX as usize)
                {
                    return BAD;
                }
                for y in 0..height as usize {
                    let start = addr.byte_add(y * stride);
                    for x in 0..width as usize {
                        std::ptr::write_unaligned(start.byte_add(x * size).cast(), pixel);
                    }
                }
            }};
        }
        match kind as u32 {
            1 => fill!(AEGP_GetBaseAddr8, 255u8, 0),
            2 => fill!(AEGP_GetBaseAddr16, 32768u16, 0),
            3 => fill!(AEGP_GetBaseAddr32, 1.0f32, 0.0),
            _ => return BAD,
        }
    }
    0
}
