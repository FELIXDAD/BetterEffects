//! A three-frame movie for measuring AEIO in the two hosts. A .b3f has
//! "BAE3" and three RGBA colours. Left half opaque, right half as stored.
#![allow(clippy::unnecessary_cast)] // Constants differ in signedness on Windows.

use after_effects_sys as ae;
use std::ffi::{CStr, c_void};
use std::io::Read;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, Ordering};

#[allow(dead_code)]
#[path = "examiner/log.rs"]
mod log;

type Basic = *mut ae::AEIO_BasicData;
type Spec = ae::AEIO_InSpecH;
type Input = ae::AEGP_IOInSuite7;
type Memory = ae::AEGP_MemorySuite1;
const SIG: i32 = i32::from_be_bytes(*b"B3fr");
const BAD: i32 = ae::AEIO_Err_PARSING as i32;
const DEFAULT: i32 = ae::AEIO_Err_USE_DFLT_CALLBACK as i32;
const RATE: u32 = 24;
const LENGTH: usize = 16;

fn event(name: &str, value: &str) {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    log::at(name);
    let n = COUNT.fetch_add(1, Ordering::Relaxed);
    log::note("AEIO", name, &n.to_string(), 0, value);
}

struct Suite<'a, T> {
    basic: &'a ae::SPBasicSuite,
    name: &'static CStr,
    version: i32,
    table: &'a T,
}

impl<T> Drop for Suite<'_, T> {
    fn drop(&mut self) {
        // SAFETY: this is the acquisition made below, still in its callback.
        unsafe {
            self.basic.ReleaseSuite.unwrap()(self.name.as_ptr(), self.version);
        }
    }
}

unsafe fn acquire<'a, T>(
    basic: &'a ae::SPBasicSuite,
    name: &'static CStr,
    version: i32,
) -> Option<Suite<'a, T>> {
    let mut ptr = null();
    // SAFETY: the caller selects T for this exact suite and version.
    unsafe {
        let err = basic.AcquireSuite?(name.as_ptr(), version, &mut ptr);
        log::note(
            "AcquireSuite",
            name.to_str().ok()?,
            &version.to_string(),
            err as i32,
            "",
        );
        if err != 0 {
            return None;
        }
        Some(Suite {
            basic,
            name,
            version,
            table: ptr.cast::<T>().as_ref()?,
        })
    }
}

unsafe fn input(data: Basic, f: impl FnOnce(&Input, &Memory) -> i32) -> i32 {
    // SAFETY: host-provided basic suite, retained only for this call.
    unsafe {
        let basic = &*(*data).pica_basicP;
        let Some(io) = acquire::<Input>(basic, c"AEGP IO In Suite", 8) else {
            return BAD;
        };
        let Some(mem) = acquire::<Memory>(basic, c"AEGP Memory Suite", 1) else {
            return BAD;
        };
        f(io.table, mem.table)
    }
}

/// # Safety
/// Called at start-up by a host with a live basic suite and plug-in ID.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn GeneralMain(
    basic: *mut ae::SPBasicSuite,
    _: i32,
    _: i32,
    id: i32,
    _: *mut ae::AEGP_GlobalRefcon,
) -> i32 {
    event("GeneralMain", "");
    // SAFETY: a zeroed descriptor has empty types and no callbacks. The
    // register suite takes a copy before our entry point returns.
    unsafe {
        let Some(s) = acquire::<ae::AEGP_RegisterSuite5>(&*basic, c"AEGP Register Suite", 6) else {
            return BAD;
        };
        let mut info: ae::AEIO_ModuleInfo = std::mem::zeroed();
        info.sig = SIG;
        info.name[..9].copy_from_slice(&b"BAE Three".map(|b| b as _));
        info.flags = (ae::AEIO_MFlag_INPUT | ae::AEIO_MFlag_FILE | ae::AEIO_MFlag_VIDEO) as _;
        info.max_width = 65;
        info.max_height = 33;
        // Probe both Macintosh file kinds and file-name matching. An
        // extension alone registered successfully but never reached verify
        // on AE 26.2.1 / arm64.
        info.num_filetypes = 1;
        info.num_extensions = 1;
        info.create_kind = ae::PFILE_FileKind {
            type_: SIG,
            creator: i32::from_be_bytes(*b"BAET"),
        };
        info.create_ext = ae::AEIO_FileExt {
            pad: b'.' as _,
            extension: b"b3f".map(|b| b as _),
        };
        info.read_kinds[0].mac = info.create_kind;
        info.read_kinds[1].ext = info.create_ext;
        let mut calls: ae::AEIO_FunctionBlock4 = std::mem::zeroed();
        calls.AEIO_VerifyFileImportable = Some(verify);
        calls.AEIO_InitInSpecFromFile = Some(open);
        calls.AEIO_GetInSpecInfo = Some(describe);
        calls.AEIO_CountUserData = Some(count);
        calls.AEIO_InqNextFrameTime = Some(next);
        calls.AEIO_DrawSparseFrame = Some(draw);
        calls.AEIO_GetDimensions = Some(dimensions);
        calls.AEIO_GetActiveExtent = Some(extent);
        calls.AEIO_GetTime = Some(time);
        calls.AEIO_GetDuration = Some(duration);
        calls.AEIO_SynchInSpec = Some(sync);
        calls.AEIO_CloseSourceFiles = Some(close);
        calls.AEIO_DisposeInSpec = Some(dispose);
        log::at("AEGP_RegisterIO");
        let err = s.table.AEGP_RegisterIO.unwrap()(id, null_mut(), &info, &calls);
        log::note(
            "AEGP Register Suite",
            "AEGP_RegisterIO",
            "GeneralMain",
            err,
            "B3fr",
        );
        err
    }
}

// These callbacks explicitly request the host's default processing.
macro_rules! host_default {
    ($name:ident, $event:literal, $($arg:ty),+) => {
        unsafe extern "C" fn $name(_: Basic, _: Spec, $(_: $arg),+) -> i32 {
            event($event, "default");
            DEFAULT
        }
    };
}
host_default!(
    dimensions,
    "GetDimensions",
    *const ae::AEIO_RationalScale,
    *mut i32,
    *mut i32
);
host_default!(
    extent,
    "GetActiveExtent",
    *const ae::A_Time,
    *mut ae::A_LRect
);
host_default!(time, "GetTime", *mut ae::A_Time);
host_default!(duration, "GetDuration", *mut ae::A_Time);
host_default!(sync, "SynchInSpec", *mut u8);

unsafe fn read(path: *const u16) -> Option<[u8; LENGTH]> {
    if path.is_null() {
        return None;
    }
    // SAFETY: the host supplies a terminated UTF-16 file name.
    let path = unsafe {
        let len = (0..32768).find(|&n| *path.add(n) == 0)?;
        String::from_utf16(std::slice::from_raw_parts(path, len)).ok()?
    };
    let mut bytes = [0; LENGTH];
    let mut file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() != LENGTH as u64 {
        return None;
    }
    file.read_exact(&mut bytes).ok()?;
    bytes.starts_with(b"BAE3").then_some(bytes)
}

unsafe extern "C" fn verify(_: Basic, sig: i32, path: *const u16, yes: *mut u8) -> i32 {
    // SAFETY: input file name and output boolean of this call.
    unsafe {
        *yes = u8::from(read(path).is_some());
        event("VerifyFileImportable", &format!("{sig:08x} {}", *yes));
    }
    0
}

unsafe extern "C" fn open(data: Basic, path: *const u16, spec: Spec) -> i32 {
    event("InitInSpecFromFile", "");
    // SAFETY: the host owns spec and path. Only our own locked handle
    // receives the bytes; on success it lives until DisposeInSpec.
    unsafe {
        let Some(bytes) = read(path) else { return BAD };
        input(data, |io, mem| {
            macro_rules! set {
                ($field:ident, $($arg:expr),+) => {{
                    log::at(stringify!($field));
                    let err = io.$field.unwrap()(spec, $($arg),+);
                    log::note("AEGP IO In Suite", stringify!($field), "InitInSpecFromFile", err, "");
                    if err != 0 { return err; }
                }};
            }
            set!(AEGP_SetInSpecDimensions, 65, 33);
            set!(AEGP_SetInSpecDepth, 32);
            set!(AEGP_SetInSpecNativeFPS, (RATE << 16) as i32);
            set!(
                AEGP_SetInSpecDuration,
                &ae::A_Time {
                    value: 3,
                    scale: RATE
                }
            );
            let mut alpha: ae::AEIO_AlphaLabel = std::mem::zeroed();
            alpha.alpha = ae::AEIO_Alpha_STRAIGHT as _;
            set!(AEGP_SetInSpecAlphaLabel, &alpha);
            let mut filename = null_mut();
            log::at("AEGP_GetInSpecFilePath");
            let err = io.AEGP_GetInSpecFilePath.unwrap()(spec, &mut filename);
            log::note(
                "AEGP IO In Suite",
                "AEGP_GetInSpecFilePath",
                "InitInSpecFromFile",
                err,
                if filename.is_null() { "none" } else { "handle" },
            );
            if err == 0 && !filename.is_null() {
                mem.AEGP_FreeMemHandle.unwrap()(filename);
            }
            let mut h = null_mut();
            let err = mem.AEGP_NewMemHandle.unwrap()(
                (*data).aegp_plug_id,
                c"BAE Three".as_ptr(),
                LENGTH as _,
                0,
                &mut h,
            );
            if err != 0 {
                return err;
            }
            let mut dst = null_mut();
            let mut err = mem.AEGP_LockMemHandle.unwrap()(h, &mut dst);
            if err == 0 {
                dst.cast::<[u8; LENGTH]>().write(bytes);
                err = mem.AEGP_UnlockMemHandle.unwrap()(h);
            }
            if err == 0 {
                let mut old = null_mut();
                log::at("AEGP_SetInSpecOptionsHandle");
                err = io.AEGP_SetInSpecOptionsHandle.unwrap()(spec, h.cast(), &mut old);
                log::note(
                    "AEGP IO In Suite",
                    "AEGP_SetInSpecOptionsHandle",
                    "InitInSpecFromFile",
                    err,
                    if old.is_null() { "none" } else { "previous" },
                );
                if err == 0 && !old.is_null() {
                    mem.AEGP_FreeMemHandle.unwrap()(old.cast());
                }
            }
            if err != 0 {
                mem.AEGP_FreeMemHandle.unwrap()(h);
            }
            err
        })
    }
}

unsafe extern "C" fn describe(_: Basic, _: Spec, text: *mut ae::AEIO_Verbiage) -> i32 {
    event("GetInSpecInfo", "");
    // SAFETY: the verbiage is a writable record, including the terminating NUL.
    unsafe {
        let v = &mut *text;
        v.type_[..10].copy_from_slice(&b"BAE Three\0".map(|b| b as _));
    }
    0
}

unsafe extern "C" fn count(_: Basic, _: Spec, kind: u32, max: u32, n: *mut u32) -> i32 {
    event("CountUserData", &format!("{kind} {max}"));
    // SAFETY: output count of this call.
    unsafe { *n = 0 };
    0
}

unsafe extern "C" fn next(
    _: Basic,
    _: Spec,
    _: *const ae::A_Time,
    dir: ae::AEIO_TimeDir,
    _: *mut u8,
    _: *mut ae::A_Time,
) -> i32 {
    event("InqNextFrameTime", &dir.to_string());
    DEFAULT
}

unsafe extern "C" fn close(_: Basic, _: Spec) -> i32 {
    event("CloseSourceFiles", "");
    0
}

unsafe fn options(
    data: Basic,
    spec: Spec,
    who: &str,
    f: impl FnOnce(&Memory, ae::AEGP_MemHandle) -> i32,
) -> i32 {
    // SAFETY: the handle is the one attached to this spec in open().
    unsafe {
        input(data, |io, mem| {
            let mut h: *mut c_void = null_mut();
            log::at("AEGP_GetInSpecOptionsHandle");
            let err = io.AEGP_GetInSpecOptionsHandle.unwrap()(spec, &mut h);
            log::note(
                "AEGP IO In Suite",
                "AEGP_GetInSpecOptionsHandle",
                who,
                err,
                if h.is_null() { "none" } else { "handle" },
            );
            if err != 0 {
                return err;
            }
            f(mem, h.cast())
        })
    }
}

unsafe extern "C" fn dispose(data: Basic, spec: Spec) -> i32 {
    event("DisposeInSpec", "");
    // SAFETY: last call with this spec, releasing our private options.
    unsafe {
        options(data, spec, "DisposeInSpec", |mem, h| {
            if h.is_null() {
                0
            } else {
                mem.AEGP_FreeMemHandle.unwrap()(h)
            }
        })
    }
}

unsafe extern "C" fn draw(
    data: Basic,
    spec: Spec,
    params: *const ae::AEIO_DrawSparseFramePB,
    world: *mut ae::PF_EffectWorld,
    flags: *mut ae::AEIO_DrawingFlags,
) -> i32 {
    // SAFETY: borrowed request and 8-bit destination with host stride.
    unsafe {
        let (p, w) = (&*params, &mut *world);
        let t = p.tr;
        let r = p.required_region;
        let (width, height, stride) = (w.width, w.height, w.rowbytes);
        event(
            "DrawSparseFrame",
            &format!(
                "{}/{} {width}x{height} stride={stride} region={r:?}",
                t.value, t.scale
            ),
        );
        if t.scale == 0 || t.value < 0 {
            return ae::AEIO_Err_INVALID_TIME as _;
        }
        let index = t.value as u64 * RATE as u64 / t.scale as u64;
        if index >= 3 {
            return ae::AEIO_Err_INVALID_TIME as _;
        }
        if w.data.is_null()
            || width <= 0
            || height <= 0
            || width > stride / 4
            || w.world_flags & ae::PF_WorldFlag_DEEP as i32 != 0
        {
            return ae::AEIO_Err_BAD_BMWORLD as _;
        }
        *flags = 0;
        options(data, spec, "DrawSparseFrame", |mem, h| {
            let mut size = 0;
            if h.is_null()
                || mem.AEGP_GetMemHandleSize.unwrap()(h, &mut size) != 0
                || size < LENGTH as _
            {
                return BAD;
            }
            let mut ptr = null_mut();
            let err = mem.AEGP_LockMemHandle.unwrap()(h, &mut ptr);
            if err != 0 {
                return err;
            }
            let palette = ptr.cast::<[[u8; 4]; 4]>().read();
            let err = mem.AEGP_UnlockMemHandle.unwrap()(h);
            if err != 0 {
                return err;
            }
            let [red, green, blue, a] = palette[1 + index as usize];
            let clipped = r.right > r.left && r.bottom > r.top;
            for y in 0..height {
                if clipped && !(r.top..r.bottom).contains(&y) {
                    continue;
                }
                let row = w.data.byte_add(y as usize * stride as usize);
                for x in 0..width {
                    if clipped && !(r.left..r.right).contains(&x) {
                        continue;
                    }
                    let alpha = if x < width / 2 { 255 } else { a };
                    row.add(x as usize).write(ae::PF_Pixel {
                        alpha,
                        red,
                        green,
                        blue,
                    });
                }
            }
            0
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn verification_reads_the_header_and_checks_all_three_colours() {
        let file = std::env::temp_dir().join(format!("三帧-{}.b3f", std::process::id()));
        let path: Vec<u16> = file.to_str().unwrap().encode_utf16().chain([0]).collect();
        let check = || {
            let mut yes = 2;
            // SAFETY: verify only reads the terminated name and writes yes.
            unsafe {
                assert_eq!(verify(null_mut(), SIG, path.as_ptr(), &mut yes), 0);
            }
            yes
        };
        let mut f = std::fs::File::create_new(&file).unwrap();
        f.write_all(b"BAE3").unwrap();
        let short = check();
        f.write_all(&[0x80; 12]).unwrap();
        let good = check();
        drop(f);
        std::fs::write(&file, [0; LENGTH]).unwrap();
        let wrong = check();
        std::fs::remove_file(file).unwrap();
        assert_eq!((short, good, wrong), (0, 1, 0));
    }
}
