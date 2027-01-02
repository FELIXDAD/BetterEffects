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

#[path = "examiner/reader_audio.rs"]
mod audio;

#[path = "examiner/file_import.rs"]
mod file_import;

#[path = "examiner/writer.rs"]
mod writer;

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

/// A plug-in with a documented legacy path. The probe never interprets the
/// records of the newer register suites.
///
/// # Safety
/// The caller supplies the basic suite and ID of this general plug-in.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn LegacyMain(
    basic: *mut ae::SPBasicSuite,
    _: i32,
    _: i32,
    id: i32,
    _: *mut ae::AEGP_GlobalRefcon,
) -> i32 {
    // SAFETY: check availability only. Do not call through an unknown table.
    unsafe {
        let suite = c"AEGP Register Suite".as_ptr();
        for v in [8, 7] {
            let mut out = null();
            if (*basic).AcquireSuite.unwrap()(suite, v, &mut out) == 0 {
                (*basic).ReleaseSuite.unwrap()(suite, v);
                return 0;
            }
        }
        register(basic, id, Probe::Three)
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
    // SAFETY: this entry point is called by the host at start-up.
    unsafe { register(basic, id, Probe::Three) }
}

/// A plug-in with a documented legacy path. The probe never interprets the
/// records of the newer register suites.
///
/// # Safety
/// The caller supplies the basic suite and ID of this general plug-in.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn LegacyMain(
    basic: *mut ae::SPBasicSuite,
    _: i32,
    _: i32,
    id: i32,
    _: *mut ae::AEGP_GlobalRefcon,
) -> i32 {
    // SAFETY: check availability only. Do not call through an unknown table.
    unsafe {
        let suite = c"AEGP Register Suite".as_ptr();
        for v in [8, 7] {
            let mut out = null();
            if (*basic).AcquireSuite.unwrap()(suite, v, &mut out) == 0 {
                (*basic).ReleaseSuite.unwrap()(suite, v);
                return 0;
            }
        }
        register(basic, id, Probe::Three)
    }
}

/// # Safety
/// The test host supplies a live basic suite and the ID for this module.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn AlphaMain(
    basic: *mut ae::SPBasicSuite,
    _: i32,
    _: i32,
    id: i32,
    _: *mut ae::AEGP_GlobalRefcon,
) -> i32 {
    event("AlphaMain", "");
    // SAFETY: the suite remains live through registration.
    unsafe { register(basic, id, Probe::Unlabeled) }
}

/// # Safety
/// The host supplies the live basic suite and the plug-in ID at startup.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn StillMain(
    basic: *mut ae::SPBasicSuite,
    _: i32,
    _: i32,
    id: i32,
    _: *mut ae::AEGP_GlobalRefcon,
) -> i32 {
    // SAFETY: the suite remains live through registration.
    unsafe { register(basic, id, Probe::Still) }
}

unsafe extern "C" fn open_still(data: Basic, path: *const u16, spec: Spec) -> i32 {
    // SAFETY: this is a live input and the host owns the name until we return.
    unsafe { open_movie(data, path, spec, true, true) }
}

enum Probe {
    Still,
    Three,
    Pulse,
    Unlabeled,
}

unsafe fn register(basic: *mut ae::SPBasicSuite, id: i32, probe: Probe) -> i32 {
    // SAFETY: a zeroed descriptor has empty types and no callbacks. The
    // register suite takes a copy before our entry point returns.
    unsafe {
        let Some(s) = acquire::<ae::AEGP_RegisterSuite5>(&*basic, c"AEGP Register Suite", 6) else {
            return BAD;
        };
        if matches!(probe, Probe::Three)
            && let Some(input) = acquire::<Input>(&*basic, c"AEGP IO In Suite", 8)
            && let Some(add) = input.table.AEGP_AddAuxExtMap
        {
            let code = add(
                c"b3x".as_ptr(),
                i32::from_be_bytes(*b"B3ax"),
                i32::from_be_bytes(*b"BAET"),
            );
            log::note(
                "AEGP IO In Suite",
                "AEGP_AddAuxExtMap",
                "GeneralMain",
                code,
                "b3x",
            );
            if code != 0 {
                return code;
            }
        }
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
        calls.AEIO_FlattenOptions = Some(flatten);
        calls.AEIO_InflateOptions = Some(inflate);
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
        let tag = match probe {
            Probe::Still => {
                info.flags = (ae::AEIO_MFlag_INPUT
                    | ae::AEIO_MFlag_FILE
                    | ae::AEIO_MFlag_STILL
                    | ae::AEIO_MFlag_NO_TIME) as _;
                info.create_ext.extension = b"b3s".map(|b| b as _);
                info.read_kinds[1].ext = info.create_ext;
                calls.AEIO_InitInSpecFromFile = Some(open_still);
                "B3fr"
            }
            Probe::Three => "B3fr",
            Probe::Pulse => {
                audio::describe(&mut info, &mut calls);
                "B3au"
            }
            Probe::Unlabeled => {
                info.sig = i32::from_be_bytes(*b"B3na");
                info.name[..9].copy_from_slice(&b"BAE Alpha".map(|b| b as _));
                info.create_kind.type_ = info.sig;
                info.create_ext.extension = b"b3n".map(|b| b as _);
                info.read_kinds[0].mac = info.create_kind;
                info.read_kinds[1].ext = info.create_ext;
                calls.AEIO_InitInSpecFromFile = Some(open_unlabeled);
                "B3na"
            }
        };
        log::at("AEGP_RegisterIO");
        let err = s.table.AEGP_RegisterIO.unwrap()(id, null_mut(), &info, &calls);
        log::note(
            "AEGP Register Suite",
            "AEGP_RegisterIO",
            "GeneralMain",
            err,
            tag,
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

unsafe extern "C" fn verify(data: Basic, sig: i32, path: *const u16, yes: *mut u8) -> i32 {
    // SAFETY: the host supplies the name, output boolean and any callback
    // for this call. The diagnostic is a static, terminated string.
    unsafe {
        *yes = u8::from(read(path).is_some());
        if *yes == 0
            && let Some(report) = data.as_ref().and_then(|basic| basic.msg_func)
        {
            report(BAD, c"Invalid BAE Three header".as_ptr());
        }
        event("VerifyFileImportable", &format!("{sig:08x} {}", *yes));
    }
    0
}

unsafe extern "C" fn open(data: Basic, path: *const u16, spec: Spec) -> i32 {
    // SAFETY: this is the host's live input and file name.
    unsafe { open_movie(data, path, spec, true, false) }
}

unsafe extern "C" fn open_unlabeled(data: Basic, path: *const u16, spec: Spec) -> i32 {
    // SAFETY: this is the host's live input and file name.
    unsafe { open_movie(data, path, spec, false, false) }
}

unsafe fn source_color(data: Basic, io: &Input, spec: Spec, tag: &[u8]) -> Option<i32> {
    // SAFETY: the profile is made and disposed by the same host. The
    // description and the ICC bytes live through the corresponding calls.
    unsafe {
        let err = match tag {
            b"cic1" => io.AEGP_SetInSpecColorSpaceFromCICP?(spec, 1, 13, 0, 1, 8, 1),
            b"cic2" => io.AEGP_SetInSpecColorSpaceFromCICP2?(spec, 9, 16, 9, 0, 10, 0, 0),
            b"icc!" | b"non!" => {
                let colors = acquire::<ae::AEGP_ColorSettingsSuite6>(
                    &*(*data).pica_basicP,
                    c"PF Color Settings Suite",
                    7,
                )?;
                let set = io.AEGP_SetInSpecEmbeddedColorProfile?;
                let assign = io.AEGP_SetInSpecAssignedColorProfile?;
                let free = colors.table.AEGP_DisposeColorProfile?;
                let bytes = bae_model::icc::rgb_profile(
                    "Source",
                    [[0.4, 0.2, 0.1], [0.3, 0.7, 0.1], [0.2, 0.1, 0.7]],
                    &[],
                );
                let mut profile = null_mut();
                let made = colors.table.AEGP_GetNewColorProfileFromICCProfile?(
                    (*data).aegp_plug_id,
                    bytes.len() as i32,
                    bytes.as_ptr().cast(),
                    &mut profile,
                );
                if made != 0 || profile.is_null() {
                    return Some(BAD);
                }
                let changed = if tag == b"icc!" {
                    set(spec, profile, null())
                } else {
                    let desc = [67, 77, 89, 75, 0];
                    let first = set(spec, null_mut(), desc.as_ptr());
                    if first == 0 {
                        assign(spec, profile)
                    } else {
                        first
                    }
                };
                if free(profile) != 0 {
                    return Some(BAD);
                }
                changed
            }
            _ => return Some(0),
        };
        event(
            "SourceColor",
            &format!("tag={} err={err}", String::from_utf8_lossy(tag)),
        );
        Some(err)
    }
}

unsafe fn open_movie(data: Basic, path: *const u16, spec: Spec, labeled: bool, still: bool) -> i32 {
    event("InitInSpecFromFile", "");
    // SAFETY: the host owns spec and path. Only our own locked handle
    // receives the bytes; on success it lives until DisposeInSpec.
    unsafe {
        let Some(bytes) = read(path) else { return BAD };
        input(data, |io, mem| {
            macro_rules! set {
                ($field:ident $(, $arg:expr)*) => {{
                    log::at(stringify!($field));
                    let err = io.$field.unwrap()(spec $(, $arg)*);
                    log::note("AEGP IO In Suite", stringify!($field), "InitInSpecFromFile", err, "");
                    if err != 0 { return err; }
                }};
            }
            set!(AEGP_SetInSpecDimensions, 65, 33);
            set!(AEGP_SetInSpecDepth, 32);
            if still {
                set!(AEGP_SetInSpecStillSequenceNativeFPS, 25 << 16);
            } else {
                set!(AEGP_SetInSpecNativeFPS, (RATE << 16) as i32);
                set!(
                    AEGP_SetInSpecDuration,
                    &ae::A_Time {
                        value: 3,
                        scale: RATE
                    }
                );
            }
            if labeled {
                let mut alpha: ae::AEIO_AlphaLabel = std::mem::zeroed();
                alpha.alpha = ae::AEIO_Alpha_STRAIGHT as _;
                set!(AEGP_SetInSpecAlphaLabel, &alpha);
            } else {
                event("NoAlphaLabel", "depth=32");
            }
            if source_color(data, io, spec, &bytes[4..8]) != Some(0) {
                return BAD;
            }
            // Only the readback fixture asks for these callbacks. Older
            // measurements and ordinary three-frame movies stay unchanged.
            if &bytes[4..8] == b"info" && labeled {
                let (mut width, mut height, mut bits, mut fps, mut size) = (0, 0, 0, 0, 0);
                let mut duration: ae::A_Time = std::mem::zeroed();
                let mut label: ae::AEIO_AlphaLabel = std::mem::zeroed();
                set!(AEGP_GetInSpecDimensions, &mut width, &mut height);
                set!(AEGP_GetInSpecDepth, &mut bits);
                set!(AEGP_GetInSpecNativeFPS, &mut fps);
                set!(AEGP_GetInSpecDuration, &mut duration);
                set!(AEGP_GetInSpecAlphaLabel, &mut label);
                set!(AEGP_SetInSpecSize, bytes.len() as ae::AEIO_FileSize);
                set!(AEGP_GetInSpecSize, &mut size);
                let mut start = ae::A_Time { value: 0, scale: 0 };
                let mut drop = 0;
                set!(
                    AEGP_SetInSpecNativeStartTime,
                    &ae::A_Time {
                        value: 0,
                        scale: 24
                    }
                );
                set!(AEGP_GetInSpecNativeStartTime, &mut start);
                let zero = (start.value, start.scale);
                set!(AEGP_ClearInSpecNativeStartTime);
                let after = io.AEGP_GetInSpecNativeStartTime.unwrap()(spec, &mut start);
                let cleared = (after, start.value, start.scale);
                set!(
                    AEGP_SetInSpecNativeStartTime,
                    &ae::A_Time {
                        value: 37,
                        scale: 24
                    }
                );
                set!(AEGP_GetInSpecNativeStartTime, &mut start);
                set!(AEGP_SetInSpecNativeDisplayDropFrame, 1);
                set!(AEGP_GetInSpecNativeDisplayDropFrame, &mut drop);
                event(
                    "SourceClock",
                    &format!(
                        "zero={zero:?} clear={cleared:?} start={}/{} drop={drop}",
                        start.value, start.scale
                    ),
                );
                if log::is_bae()
                    && (zero != (0, 24)
                        || cleared != (0, 0, 1)
                        || (start.value, start.scale, drop) != (37, 24, 1))
                {
                    return BAD;
                }
                let mut field: ae::FIEL_Label = std::mem::zeroed();
                field.version = ae::FIEL_Label_VERSION as _;
                field.type_ = ae::FIEL_Type_INTERLACED as _;
                field.order = ae::FIEL_Order_UPPER_FIRST as _;
                let mut fields: ae::FIEL_Label = std::mem::zeroed();
                let mut ratio = ae::A_Ratio { num: 0, den: 0 };
                let scale = ae::AEIO_RationalScale {
                    x: ae::A_Ratio { num: 1, den: 2 },
                    y: ae::A_Ratio { num: 1, den: 3 },
                };
                let (mut w, mut h, mut r) = (0, 0, std::mem::zeroed());
                set!(AEGP_SetInSpecHSF, &ae::A_Ratio { num: 4, den: 3 });
                set!(AEGP_GetInSpecHSF, &mut ratio);
                set!(AEGP_SetInSpecInterlaceLabel, &field);
                set!(AEGP_GetInSpecInterlaceLabel, &mut fields);
                set!(
                    AEGP_InSpecGetRationalDimensions,
                    &scale,
                    &mut w,
                    &mut h,
                    &mut r
                );
                let rect = (r.left, r.top, r.right, r.bottom);
                let values = (ratio.num, ratio.den, fields.type_, fields.order);
                event(
                    "SourcePicture",
                    &format!("aspect_fields={values:?} size={w}/{h} rect={rect:?}"),
                );
                if log::is_bae()
                    && (values != (4, 3, field.type_, field.order)
                        || (w, h) != (33, 11)
                        || rect != (0, 0, w, h))
                {
                    return BAD;
                }
                if (width, height, bits, fps) != (65, 33, 32, (RATE << 16) as i32)
                    || (duration.value, duration.scale) != (3, RATE)
                    || label.alpha != ae::AEIO_Alpha_STRAIGHT as u8
                    || size != bytes.len() as ae::AEIO_FileSize
                {
                    return BAD;
                }
            }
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
            attach(data, io, mem, spec, "InitInSpecFromFile", bytes, null_mut())
        })
    }
}

// Both the project copy and the live options contain just the file's 16
// bytes. Their handles have independent lifetimes, even on an undo snapshot.
unsafe fn make(data: Basic, mem: &Memory, bytes: [u8; LENGTH]) -> Result<ae::AEIO_Handle, i32> {
    let mut h = null_mut();
    let mut dst = null_mut();
    // SAFETY: this is a fresh block; only the locked 16 bytes are written.
    unsafe {
        let err = mem.AEGP_NewMemHandle.unwrap()(
            (*data).aegp_plug_id,
            c"BAE Three".as_ptr(),
            LENGTH as _,
            0,
            &mut h,
        );
        if err != 0 {
            return Err(err);
        }
        let mut err = mem.AEGP_LockMemHandle.unwrap()(h, &mut dst);
        if err == 0 {
            dst.cast::<[u8; LENGTH]>().write(bytes);
            err = mem.AEGP_UnlockMemHandle.unwrap()(h);
        }
        if err != 0 {
            mem.AEGP_FreeMemHandle.unwrap()(h);
            return Err(err);
        }
    }
    Ok(h)
}

unsafe fn palette(mem: &Memory, h: ae::AEIO_Handle) -> Result<[u8; LENGTH], i32> {
    let mut size = 0;
    let mut src = null_mut();
    // SAFETY: read only our payload while the checked block is locked.
    unsafe {
        if h.is_null()
            || mem.AEGP_GetMemHandleSize.unwrap()(h, &mut size) != 0
            || size < LENGTH as _
        {
            return Err(BAD);
        }
        let err = mem.AEGP_LockMemHandle.unwrap()(h, &mut src);
        if err != 0 {
            return Err(err);
        }
        let bytes = src.cast::<[u8; LENGTH]>().read();
        let err = mem.AEGP_UnlockMemHandle.unwrap()(h);
        if err != 0 {
            return Err(err);
        }
        if !bytes.starts_with(b"BAE3") {
            return Err(BAD);
        }
        Ok(bytes)
    }
}

unsafe fn attach(
    data: Basic,
    io: &Input,
    mem: &Memory,
    spec: Spec,
    who: &str,
    bytes: [u8; LENGTH],
    flat: ae::AEIO_Handle,
) -> i32 {
    // SAFETY: the input holds our new block on success. A borrowed project
    // handle, if present, is still owned by the caller.
    unsafe {
        let h = match make(data, mem, bytes) {
            Ok(h) => h,
            Err(err) => return err,
        };
        let mut old = null_mut();
        log::at("AEGP_SetInSpecOptionsHandle");
        let err = io.AEGP_SetInSpecOptionsHandle.unwrap()(spec, h.cast(), &mut old);
        log::note(
            "AEGP IO In Suite",
            "AEGP_SetInSpecOptionsHandle",
            who,
            err,
            if old.is_null() { "none" } else { "previous" },
        );
        if err != 0 {
            mem.AEGP_FreeMemHandle.unwrap()(h);
        } else if !old.is_null() && old != flat.cast() {
            mem.AEGP_FreeMemHandle.unwrap()(old.cast());
        }
        err
    }
}

unsafe extern "C" fn flatten(data: Basic, spec: Spec, output: *mut ae::AEIO_Handle) -> i32 {
    event("FlattenOptions", "");
    if output.is_null() {
        return BAD;
    }
    // SAFETY: the host supplies the spec and a writable handle slot.
    unsafe {
        *output = null_mut();
        options(data, spec, "FlattenOptions", |mem, h| {
            if h.is_null() {
                return 0;
            }
            match palette(mem, h).and_then(|b| make(data, mem, b)) {
                Ok(copy) => {
                    *output = copy;
                    0
                }
                Err(err) => err,
            }
        })
    }
}

unsafe extern "C" fn inflate(data: Basic, spec: Spec, flat: ae::AEIO_Handle) -> i32 {
    event("InflateOptions", "");
    // SAFETY: the host lends the flat block; attach creates a new live one.
    unsafe {
        input(data, |io, mem| match palette(mem, flat) {
            Ok(bytes) => attach(data, io, mem, spec, "InflateOptions", bytes, flat),
            Err(err) => err,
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
        let (quality, scale, duration) = (p.qual, p.rs, p.duration);
        let (abort, progress) = (p.inter.abort0.is_some(), p.inter.progress0.is_some());
        let world_flags = w.world_flags;
        let (width, height, stride) = (w.width, w.height, w.rowbytes);
        event(
            "DrawSparseFrame",
            &format!(
                "{}/{} {width}x{height} stride={stride} region={r:?} quality={quality} scale={scale:?} duration={duration:?} abort={abort} progress={progress} flags={world_flags}",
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
            let palette = match palette(mem, h) {
                Ok(bytes) => bytes,
                Err(err) => return err,
            };
            // Only the isolated runner test opts in. No shipped fixture
            // contains this marker. Terminate before replying to the host.
            if index == 2
                && &palette[4..8] == b"STOP"
                && std::env::var_os("BAE_AEX_TEST_CRASH_ON_FRAME").is_some()
            {
                std::process::abort();
            }
            let [red, green, blue, a] = palette.as_chunks::<4>().0[1 + index as usize];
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
#[path = "examiner/reader_options.rs"]
mod reader_options;

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn a_rejected_input_reports_one_diagnostic_and_returns_success() {
        static REPORTS: AtomicU32 = AtomicU32::new(0);
        unsafe extern "C" fn report(err: ae::A_Err, msg: *const ae::A_char) {
            // SAFETY: verify passes a static C string.
            if err == BAD && unsafe { CStr::from_ptr(msg) } == c"Invalid BAE Three header" {
                REPORTS.fetch_add(1, Ordering::Relaxed);
            }
        }
        let mut yes = 1;
        // SAFETY: only msg_func is needed. An empty path cannot open a movie.
        unsafe {
            let mut basic: ae::AEIO_BasicData = std::mem::zeroed();
            basic.msg_func = Some(report);
            assert_eq!(verify(&mut basic, SIG, [0].as_ptr(), &mut yes), 0);
        }
        assert_eq!((yes, REPORTS.load(Ordering::Relaxed)), (0, 1));
    }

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
