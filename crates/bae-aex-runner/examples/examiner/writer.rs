//! Output probe. Only explicit, fresh files in the measurement directory.
//! The original input format is not registered here.
use super::*;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

type Out = ae::AEIO_OutSpecH;
type Output = ae::AEGP_IOOutSuite6;
type Stream = BufWriter<std::fs::File>;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Trial {
    Normal,
    Failure,
    Cancel,
    Default,
}
static SEQUENCE: Mutex<Option<(usize, Trial)>> = Mutex::new(None);

// Correlate Flush with Dispose without logging any host addresses.
fn number(value: usize) -> usize {
    static IDS: Mutex<Vec<usize>> = Mutex::new(Vec::new());
    if value == 0 {
        return 0;
    }
    let mut ids = IDS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(i) = ids.iter().position(|&id| id == value) {
        return i + 1;
    }
    ids.push(value);
    ids.len()
}
static WRITING: Mutex<Option<(usize, Stream)>> = Mutex::new(None);
const SIG_OUT: i32 = i32::from_be_bytes(*b"B3ow");
const SUITE: &str = "AEGP IO Out Suite";
const INITIAL: [u8; LENGTH] = *b"BAE3cell\0\0\0\0\0\0\0\0";

/// # Safety
/// Called at start-up with a live basic suite and the registering plug-in ID.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn WriterMain(
    basic: *mut ae::SPBasicSuite,
    _: i32,
    _: i32,
    id: i32,
    _: *mut ae::AEGP_GlobalRefcon,
) -> i32 {
    event("WriterMain", "");
    // SAFETY: the register suite copies the descriptor and callback table.
    unsafe {
        let Some(s) = acquire::<ae::AEGP_RegisterSuite5>(&*basic, c"AEGP Register Suite", 6) else {
            return BAD;
        };
        let mut info: ae::AEIO_ModuleInfo = std::mem::zeroed();
        info.name[..9].copy_from_slice(&b"BAE Cells".map(|b| b as _));
        info.sig = SIG_OUT;
        info.flags = (ae::AEIO_MFlag_OUTPUT
            | ae::AEIO_MFlag_FILE
            | ae::AEIO_MFlag_VIDEO
            | ae::AEIO_MFlag_AUDIO) as _;
        info.max_width = 256;
        info.max_height = 256;
        info.create_kind = ae::PFILE_FileKind {
            type_: SIG_OUT,
            creator: i32::from_be_bytes(*b"BAET"),
        };
        info.create_ext = ae::AEIO_FileExt {
            pad: b'.' as _,
            extension: b"b3o".map(|b| b as _),
        };
        let mut f = callbacks();
        if log::is_bae()
            && log::folder()
                .as_ref()
                .is_some_and(|p| p.join("no-flush").is_file())
        {
            f.AEIO_Flush = None;
        }
        log::at("AEGP_RegisterIO");
        let err = s.table.AEGP_RegisterIO.unwrap()(id, null_mut(), &mut info, &mut f);
        log::note(
            "AEGP Register Suite",
            "AEGP_RegisterIO",
            "WriterMain",
            err,
            "B3ow",
        );
        err
    }
}

pub(super) fn callbacks() -> ae::AEIO_FunctionBlock4 {
    // SAFETY: zero represents empty optional callback slots.
    let mut f: ae::AEIO_FunctionBlock4 = unsafe { std::mem::zeroed() };
    f.AEIO_InitOutputSpec = Some(init);
    f.AEIO_GetFlatOutputOptions = Some(flatten_output);
    f.AEIO_DisposeOutputOptions = Some(release);
    f.AEIO_UserOptionsDialog = Some(choose);
    f.AEIO_GetOutputInfo = Some(info);
    f.AEIO_OutputInfoChanged = Some(changed);
    f.AEIO_GetDepths = Some(depths);
    f.AEIO_GetOutputSuffix = Some(suffix);
    f.AEIO_SetOutputFile = Some(set_file);
    f.AEIO_WriteLabels = Some(write_labels);
    f.AEIO_GetSizes = Some(sizes);
    f.AEIO_StartAdding = Some(start);
    f.AEIO_AddFrame = Some(add);
    f.AEIO_AddSoundChunk = Some(add_sound);
    f.AEIO_EndAdding = Some(end);
    f.AEIO_Flush = Some(flush);
    f
}

macro_rules! host_default {
    ($name:ident, $event:literal, $($arg:ty),+) => {
        unsafe extern "C" fn $name(_:Basic, _:Out, $(_: $arg),+) ->i32 {
            event($event,"default");
            DEFAULT
        }
    };
}

host_default!(suffix, "GetOutputSuffix", *mut std::ffi::c_char);
host_default!(set_file, "SetOutputFile", *const u16);
host_default!(write_labels, "WriteLabels", *mut i32);
host_default!(sizes, "GetSizes", *mut u64, *mut u64);

unsafe extern "C" fn depths(_: Basic, _: Out, bits: *mut i32) -> i32 {
    event("GetDepths", "");
    // SAFETY: the host supplies a writable slot for the depth mask.
    let Some(bits) = (unsafe { bits.as_mut() }) else {
        return BAD;
    };
    *bits = (ae::AEIO_SupportedDepthFlags_DEPTH_24 | ae::AEIO_SupportedDepthFlags_DEPTH_32) as _;
    if log::is_bae()
        && log::folder()
            .as_ref()
            .is_some_and(|p| p.join("rgb-only").exists())
    {
        *bits = ae::AEIO_SupportedDepthFlags_DEPTH_24 as _;
    }
    0
}

unsafe extern "C" fn info(_: Basic, _: Out, text: *mut ae::AEIO_Verbiage) -> i32 {
    event("GetOutputInfo", "");
    // SAFETY: the output is three fixed character arrays. Leave their tails zero.
    unsafe {
        let Some(text) = text.as_mut() else {
            return BAD;
        };
        *text = std::mem::zeroed();
        text.name[..9].copy_from_slice(&b"BAE Cells".map(|b| b as _));
        text.type_[..4].copy_from_slice(&b"ARGB".map(|b| b as _));
        text.sub_type[..5].copy_from_slice(&b"8-bit".map(|b| b as _));
    }
    0
}

unsafe fn output(data: Basic, f: impl FnOnce(&Output, &Memory) -> i32) -> i32 {
    // SAFETY: both suites remain borrowed only for this callback.
    unsafe {
        let basic = &*(*data).pica_basicP;
        let Some(io) = acquire::<Output>(basic, c"AEGP IO Out Suite", 9) else {
            return BAD;
        };
        let Some(mem) = acquire::<Memory>(basic, c"AEGP Memory Suite", 1) else {
            return BAD;
        };
        f(io.table, mem.table)
    }
}

unsafe fn with_options(
    data: Basic,
    spec: Out,
    who: &str,
    f: impl FnOnce(&Output, &Memory, ae::AEIO_Handle, [u8; LENGTH]) -> i32,
) -> i32 {
    // SAFETY: read the host's borrowed options only while the handle is locked.
    unsafe {
        output(data, |io, mem| {
            let mut handle = null_mut();
            log::at("AEGP_GetOutSpecOptionsHandle");
            let err = io.AEGP_GetOutSpecOptionsHandle.unwrap()(spec, &mut handle);
            log::note(
                SUITE,
                "AEGP_GetOutSpecOptionsHandle",
                who,
                err,
                if handle.is_null() { "none" } else { "handle" },
            );
            if err != 0 {
                return err;
            }
            let h: ae::AEIO_Handle = handle.cast();
            let bytes = if h.is_null() {
                INITIAL
            } else {
                match palette(mem, h) {
                    Ok(bytes) if bytes[..8] == INITIAL[..8] => bytes,
                    _ => return BAD,
                }
            };
            event(
                who,
                &format!(
                    "choice={} spec={} handle={}",
                    bytes[8],
                    number(spec as usize),
                    number(h as usize)
                ),
            );
            f(io, mem, h, bytes)
        })
    }
}

// Only the explicitly armed second test kit can change negotiated audio.
// BAE uses its own explicit test switch, never the AE kit's mode file.
fn mode() -> Option<String> {
    let path = log::folder().as_ref()?.join(if log::is_bae() {
        "audio-test-mode"
    } else {
        "mode.txt"
    });
    let value = std::fs::read_to_string(path).ok()?;
    let value = value.trim();
    (matches!(value, "normal" | "init" | "changed" | "timing")
        || (log::is_bae() && matches!(value, "float" | "invalid")))
    .then(|| value.to_owned())
}

unsafe fn confirmed_output(data: Basic, io: &Output, mem: &Memory, spec: Out) -> Option<()> {
    // SAFETY: query only the current output and return the path allocation
    // to the same host. Queue and module references are borrowed.
    unsafe {
        let basic = &*(*data).pica_basicP;
        let items = acquire::<ae::AEGP_RQItemSuite4>(basic, c"AEGP Render Queue Item Suite", 5)?;
        let modules =
            acquire::<ae::AEGP_OutputModuleSuite4>(basic, c"AEGP Output Module Suite", 4)?;
        let (mut item, mut module) = (null_mut(), null_mut());
        let err = io.AEGP_GetOutSpecOutputModule?(spec, &mut item, &mut module);
        if err != 0 || module.is_null() || item.is_null() {
            event("ConfirmedOutput", &format!("missing={err}"));
            return None;
        }
        let mut count = 0;
        if items.table.AEGP_GetNumOutputModulesForRQItem?(item, &mut count) != 0
            || !(1..=1024).contains(&count)
        {
            return None;
        }
        let mut place = -1;
        for i in 0..count {
            let mut found = null_mut();
            if modules.table.AEGP_GetOutputModuleByIndex?(item, i, &mut found) == 0
                && found == module
            {
                place = i;
                break;
            }
        }
        let mut path = null_mut();
        let free = mem.AEGP_FreeMemHandle?;
        if modules.table.AEGP_GetOutputFilePath?(item, module, &mut path) != 0 || path.is_null() {
            return None;
        }
        let name = filename(mem, path);
        free(path);
        let name = name?;
        event(
            "ConfirmedOutput",
            &format!(
                "count={count} index={place} file={}",
                name.file_name()?.to_str()?
            ),
        );
    }
    Some(())
}

unsafe fn output_color(data: Basic, io: &Output, spec: Out) -> Option<()> {
    // SAFETY: all results are local. Dispose each returned profile exactly
    // once using the same host's Color Settings suite.
    unsafe {
        let cs = acquire::<ae::AEGP_ColorSettingsSuite6>(
            &*(*data).pica_basicP,
            c"PF Color Settings Suite",
            7,
        )?;
        let dispose = cs.table.AEGP_DisposeColorProfile?;
        let (mut embed, mut valid, mut rgb) = (0, 0, 0);
        let (mut p, mut t, mut m, mut full) = (-1, -1, -1, -1);
        let mut profile = null_mut();
        let c = io.AEGP_GetOutSpecColorSpaceAsCICPIfCompatible?(
            spec, &mut p, &mut t, &mut m, &mut full, &mut valid,
        );
        let e = io.AEGP_GetOutSpecShouldEmbedICCProfile?(spec, &mut embed);
        let n = io.AEGP_GetNewOutSpecColorProfile?((*data).aegp_plug_id, spec, &mut profile);
        let (r, d) = if n == 0 && !profile.is_null() {
            let r = cs
                .table
                .AEGP_IsRGBColorProfile
                .map_or(BAD, |query| query(profile, &mut rgb));
            (r, dispose(profile))
        } else {
            (-1, -1)
        };
        event(
            "OutputColor",
            &format!(
                "icc={embed} rgb={rgb} cicp={p}/{t}/{m}/{full} valid={valid} errors={c},{e},{n},{r},{d}"
            ),
        );
    }
    Some(())
}

unsafe fn picture(io: &Output, spec: Out) -> Option<()> {
    // SAFETY: all writable records live for the callback. Only our private
    // test host is asked to change them, and we restore the initial values.
    unsafe {
        let (mut aspect, mut label, mut poster) =
            (std::mem::zeroed(), std::mem::zeroed(), std::mem::zeroed());
        let (mut drop, mut missing, mut pull, mut fps) = (0, 0, 0, 0);
        let errors = [
            io.AEGP_GetOutSpecHSF?(spec, &mut aspect),
            io.AEGP_GetOutSpecInterlaceLabel?(spec, &mut label),
            io.AEGP_GetOutSpecPosterTime?(spec, &mut poster),
            io.AEGP_GetOutSpecIsDropFrame?(spec, &mut drop),
            io.AEGP_GetOutSpecIsMissing?(spec, &mut missing),
            io.AEGP_GetOutSpecPullDown?(spec, &mut pull),
            io.AEGP_GetOutSpecFPS?(spec, &mut fps),
        ];
        let fields = (
            label.signature,
            label.version,
            label.type_,
            label.order,
            label.reserved,
        );
        event(
            "Picture",
            &format!(
                "aspect={}/{} drop={drop} missing={missing} pull={pull} poster={}/{} fields={fields:?} errors={errors:?}",
                aspect.num, aspect.den, poster.value, poster.scale
            ),
        );
        if errors != [0; 7] {
            return None;
        }
        if log::is_bae() {
            let other = ae::A_Ratio { num: 11, den: 10 };
            let mut field = label;
            field.type_ = ae::FIEL_Type_INTERLACED as _;
            let (mut aspect2, mut field2, mut fps2) = (aspect, label, 0);
            let results = [
                io.AEGP_SetOutSpecHSF?(spec, &other),
                io.AEGP_SetOutSpecInterlaceLabel?(spec, &field),
                io.AEGP_SetOutSpecNativeFPS?(spec, 25 << 16),
                io.AEGP_GetOutSpecHSF?(spec, &mut aspect2),
                io.AEGP_GetOutSpecInterlaceLabel?(spec, &mut field2),
                io.AEGP_GetOutSpecFPS?(spec, &mut fps2),
                io.AEGP_SetOutSpecHSF?(spec, &aspect),
                io.AEGP_SetOutSpecInterlaceLabel?(spec, &label),
                io.AEGP_SetOutSpecNativeFPS?(spec, fps),
            ];
            if results != [0; 9]
                || (aspect2.num, aspect2.den, field2.type_, fps2) != (11, 10, field.type_, 25 << 16)
            {
                return None;
            }
        }
        Some(())
    }
}

// The timing probe compares the live spec through each suite's own layout.
// On AE it only reads. On BAE it also writes back the same values.
unsafe fn revisions(data: Basic, spec: Out, mem: &Memory, path: &Path) -> Option<()> {
    // SAFETY: each table is acquired at its declared revision. All writable
    // arguments are callback-local and each path handle is released once.
    unsafe {
        let basic = &*(*data).pica_basicP;
        let old = acquire::<ae::AEGP_IOOutSuite4>(basic, c"AEGP IO Out Suite", 7)?;
        let mid = acquire::<ae::AEGP_IOOutSuite5>(basic, c"AEGP IO Out Suite", 8)?;
        let new = acquire::<ae::AEGP_IOOutSuite6>(basic, c"AEGP IO Out Suite", 9)?;
        macro_rules! read {
            ($io:expr, $version:literal) => {{
                let io = $io;
                let (mut h, mut flag, mut options) = (null_mut(), 1, null_mut());
                let (mut w, mut height, mut fps, mut depth, mut still, mut first) = (0,0,0,0,1,0);
                let (mut label, mut duration) = (std::mem::zeroed(),std::mem::zeroed());
                let (mut rate, mut count, mut kind, mut bytes) = (0.,0,0,0);
                let codes = [
                    io.AEGP_GetOutSpecOptionsHandle?(spec, &mut options),
                    io.AEGP_GetOutSpecDimensions?(spec, &mut w, &mut height),
                    io.AEGP_GetOutSpecFPS?(spec, &mut fps),
                    io.AEGP_GetOutSpecDepth?(spec, &mut depth),
                    io.AEGP_GetOutSpecAlphaLabel?(spec, &mut label),
                    io.AEGP_GetOutSpecDuration?(spec, &mut duration),
                    io.AEGP_GetOutSpecIsStill?(spec, &mut still),
                    io.AEGP_GetOutSpecStartFrame?(spec, &mut first),
                    io.AEGP_GetOutSpecSoundRate?(spec, &mut rate),
                    io.AEGP_GetOutSpecSoundChannels?(spec, &mut count),
                    io.AEGP_GetOutSpecSoundEncoding?(spec, &mut kind),
                    io.AEGP_GetOutSpecSoundSampleSize?(spec, &mut bytes),
                    io.AEGP_GetOutSpecFilePath?(spec, &mut h, &mut flag),
                ];
                let same = if h.is_null() { false } else {
                    let p = filename(mem, h);
                    mem.AEGP_FreeMemHandle?(h);
                    p.as_deref() == Some(path)
                };
                let (n,d) = (duration.value, duration.scale);
                let id = number(options as usize);
                let picture = format!("path={same}/{flag} option={id} {w}x{height} fps={fps} depth={depth} label={label:?} duration={n}/{d} still={still} first={first} audio={rate}/{count}/{kind}/{bytes}");
                event("OutRead", &format!("v{} {picture} errors={codes:?}", $version));
                if !same || options.is_null() || codes != [0;13] {return None;}
                if log::is_bae() {
                    let mut old = null_mut();
                    let changes = [
                        io.AEGP_SetOutSpecOptionsHandle?(spec,options,&mut old),
                        io.AEGP_SetOutSpecDepth?(spec,depth),
                        io.AEGP_SetOutSpecAlphaLabel?(spec,&label),
                        io.AEGP_SetOutSpecSoundRate?(spec,rate),
                        io.AEGP_SetOutSpecSoundEncoding?(spec,kind),
                        io.AEGP_SetOutSpecSoundSampleSize?(spec,bytes),
                        io.AEGP_SetOutSpecSoundChannels?(spec,count),
                    ];
                    if changes != [0;7] || old != options { return None; }
                }
                picture
            }};
        }
        let a = read!(old.table, 7);
        let b = read!(mid.table, 8);
        let c = read!(new.table, 9);
        let mut start = std::mem::zeroed();
        let mut step = std::mem::zeroed();
        let times = [
            mid.table.AEGP_GetOutSpecStartTime?(spec, &mut start),
            mid.table.AEGP_GetOutSpecFrameTime?(spec, &mut step),
        ];
        let (x, y, z, t) = (start.value, start.scale, step.value, step.scale);
        event(
            "OutClock",
            &format!("v8 start={x}/{y} step={z}/{t} errors={times:?}"),
        );
        (a == b && b == c && times == [0; 2]).then_some(())
    }
}

unsafe fn inspect_duration(data: Basic, spec: Out, stage: &str) {
    if mode().as_deref() != Some("timing") {
        return;
    }
    // SAFETY: timing is only probed inside a live output callback. The BAE
    // test changes the settings copy so the render copy has to inherit it.
    unsafe {
        output(data, |io, _| {
            let mut length = ae::A_Time {
                value: -1,
                scale: 1,
            };
            let code = io.AEGP_GetOutSpecDuration.unwrap()(spec, &mut length);
            let (n, d) = (length.value, length.scale);
            log::note(
                SUITE,
                "AEGP_GetOutSpecDuration",
                stage,
                code,
                &format!("{n}/{d}"),
            );
            if stage == "changed"
                && (log::is_bae()
                    || log::folder()
                        .as_ref()
                        .is_some_and(|p| p.join("measure-setters").exists())
                        && log::first("measure-duration"))
            {
                let one = ae::A_Time {
                    value: 1001,
                    scale: 24000,
                };
                let code = io.AEGP_SetOutSpecDuration.unwrap()(spec, &one);
                log::note(SUITE, "AEGP_SetOutSpecDuration", stage, code, "1001/24000");
                let rc = io.AEGP_GetOutSpecDuration.unwrap()(spec, &mut length);
                log::note(
                    SUITE,
                    "AEGP_GetOutSpecDuration",
                    "after setter",
                    rc,
                    &format!("{length:?}"),
                );
            }
            0
        });
    }
}

unsafe fn inspect_sound(io: &Output, spec: Out, stage: &str) -> Option<(i16, i16)> {
    let mode = mode()?;
    let id = number(spec as usize);
    if mode == "timing" {
        // SAFETY: all four outputs are local to this callback on the live spec.
        unsafe {
            let (mut still, mut first) = (1, 0);
            let (mut start, mut step) = (std::mem::zeroed(), std::mem::zeroed());
            let errors = [
                io.AEGP_GetOutSpecIsStill?(spec, &mut still),
                io.AEGP_GetOutSpecStartFrame?(spec, &mut first),
                io.AEGP_GetOutSpecStartTime?(spec, &mut start),
                io.AEGP_GetOutSpecFrameTime?(spec, &mut step),
            ];
            let (a, b, c, d) = (start.value, start.scale, step.value, step.scale);
            event(
                "Timing",
                &format!(
                    "spec={id} stage={stage} still={still} first={first} start={a}/{b} step={c}/{d} errors={errors:?}"
                ),
            );
        }
    }
    let read = |tag: &str| {
        let (mut rate, mut channels, mut encoding, mut bytes) = (0.0, 0, 0, 0);
        // SAFETY: the live spec is borrowed from the callback. These are
        // four independent, correctly typed v9 scalar outputs.
        let status = unsafe {
            [
                io.AEGP_GetOutSpecSoundRate?(spec, &mut rate),
                io.AEGP_GetOutSpecSoundChannels?(spec, &mut channels),
                io.AEGP_GetOutSpecSoundEncoding?(spec, &mut encoding),
                io.AEGP_GetOutSpecSoundSampleSize?(spec, &mut bytes),
            ]
        };
        event(
            "SoundLayout",
            &format!(
                "spec={id} mode={mode} stage={stage} {tag} rate={rate} channels={channels} encoding={encoding} bytes={bytes} errors={status:?}"
            ),
        );
        (status == [0; 4]).then_some((channels, bytes))
    };
    let before = read("before");
    if stage == "changed" && matches!(mode.as_str(), "float" | "invalid") {
        // SAFETY: BAE-only tests, on the same live output as the two getters.
        unsafe {
            io.AEGP_SetOutSpecSoundEncoding?(spec, 3);
            io.AEGP_SetOutSpecSoundSampleSize?(spec, if mode == "float" { 4 } else { 2 });
        }
        return read("after");
    }
    if mode != stage {
        return before;
    }
    // Protect against setters that synchronously re-enter OutputInfoChanged.
    static SETTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if SETTING.swap(true, Ordering::AcqRel) {
        return before;
    }
    if let (Some(rate), Some(channels)) =
        (io.AEGP_SetOutSpecSoundRate, io.AEGP_SetOutSpecSoundChannels)
    {
        log::at("SetOutSpecSoundRate");
        // SAFETY: the experiment asks only for 44100 Hz and mono.
        let r = unsafe { rate(spec, 44100.0) };
        log::at("SetOutSpecSoundChannels");
        // SAFETY: the same spec remains live through this call.
        let c = unsafe { channels(spec, 1) };
        event(
            "ChangeSound",
            &format!("spec={id} stage={stage} rate44100={r} mono={c}"),
        );
    }
    let after = read("after");
    SETTING.store(false, Ordering::Release);
    after
}

unsafe extern "C" fn init(data: Basic, spec: Out, interacted: *mut u8) -> i32 {
    // SAFETY: the output owns the new block after a successful exchange.
    unsafe {
        if let Some(flag) = interacted.as_mut() {
            *flag = 0;
        }
        with_options(data, spec, "InitOutputSpec", |io, mem, h, bytes| {
            inspect_duration(data, spec, "init");
            let _ = inspect_sound(io, spec, "init");
            if !h.is_null() {
                return 0;
            }
            let h = match make(data, mem, bytes) {
                Ok(h) => h,
                Err(e) => return e,
            };
            let mut old = null_mut();
            log::at("AEGP_SetOutSpecOptionsHandle");
            let err = io.AEGP_SetOutSpecOptionsHandle.unwrap()(spec, h.cast(), &mut old);
            log::note(
                SUITE,
                "AEGP_SetOutSpecOptionsHandle",
                "InitOutputSpec",
                err,
                if old.is_null() { "none" } else { "previous" },
            );
            if err != 0 {
                mem.AEGP_FreeMemHandle.unwrap()(h);
            }
            err
        })
    }
}

unsafe extern "C" fn flatten_output(data: Basic, spec: Out, out: *mut ae::AEIO_Handle) -> i32 {
    // SAFETY: the caller takes ownership of an independent flat copy.
    unsafe {
        let Some(out) = out.as_mut() else {
            return BAD;
        };
        *out = null_mut();
        with_options(
            data,
            spec,
            "GetFlatOutputOptions",
            |_, mem, _, bytes| match make(data, mem, bytes) {
                Ok(h) => {
                    *out = h;
                    0
                }
                Err(e) => e,
            },
        )
    }
}

unsafe extern "C" fn release(data: Basic, h: *mut c_void) -> i32 {
    event(
        "DisposeOutputOptions",
        &format!("handle={}", number(h as usize)),
    );
    if h.is_null() {
        return 0;
    }
    // SAFETY: this is the last callback for the options allocated by this module.
    unsafe {
        let Some(mem) = acquire::<Memory>(&*(*data).pica_basicP, c"AEGP Memory Suite", 1) else {
            return BAD;
        };
        mem.table.AEGP_FreeMemHandle.unwrap()(h.cast())
    }
}

unsafe extern "C" fn choose(
    data: Basic,
    spec: Out,
    sample: *const ae::PF_EffectWorld,
    changed: *mut u8,
) -> i32 {
    event(
        "UserOptionsDialog",
        if sample.is_null() {
            "no sample"
        } else {
            "sample"
        },
    );
    // A native dialog only in the opt-in BAE window test on Windows.
    #[cfg(windows)]
    if log::is_bae() && std::env::var_os("BAE_CELLS_WINDOW").is_some() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{IDOK, MB_OKCANCEL, MessageBoxW};
        let title = windows_sys::w!("BAE Cells");
        let body = windows_sys::w!("Use alternate cell order?");
        // SAFETY: the two strings live through the modal call.
        if unsafe { MessageBoxW(null_mut(), body, title, MB_OKCANCEL) } != IDOK {
            return ae::AEIO_Err_USER_CANCEL as _;
        }
    }
    // SAFETY: change only byte eight of the validated options while locked.
    unsafe {
        if let Some(flag) = changed.as_mut() {
            *flag = 0;
        }
        with_options(data, spec, "UserOptionsDialog", |_, mem, h, bytes| {
            if h.is_null() {
                return BAD;
            }
            let mut p = null_mut();
            let err = mem.AEGP_LockMemHandle.unwrap()(h, &mut p);
            if err != 0 {
                return err;
            }
            p.cast::<u8>().add(8).write(bytes[8] ^ 1);
            let err = mem.AEGP_UnlockMemHandle.unwrap()(h);
            if err == 0
                && let Some(flag) = changed.as_mut()
            {
                *flag = 1;
            }
            err
        })
    }
}

unsafe extern "C" fn changed(data: Basic, spec: Out) -> i32 {
    event("OutputInfoChanged", "");
    // SAFETY: all output slots are writable for the duration of their calls.
    unsafe {
        output(data, |io, _| {
            macro_rules! ask {
                ($name:ident, $($arg:ident),+) => {{
                    $(let mut $arg = std::mem::zeroed();)+
                    log::at(stringify!($name));
                    let err = io.$name.unwrap()(spec,$(&mut $arg),+);
                    log::note(SUITE,stringify!($name),"OutputInfoChanged",err,&format!("{:?}",($($arg,)+)));
                }};
            }
            ask!(AEGP_GetOutSpecDimensions, width, height);
            ask!(AEGP_GetOutSpecFPS, fps);
            ask!(AEGP_GetOutSpecDuration, duration);
            ask!(AEGP_GetOutSpecDepth, depth);
            ask!(AEGP_GetOutSpecAlphaLabel, alpha);
            // A one-shot, explicit measurement on a live options copy.
            // Reapply the values the host supplied, and read each back
            // before the next change. No fabricated handles or layouts.
            if log::folder()
                .as_ref()
                .is_some_and(|p| p.join("measure-setters").exists())
                && log::first("measure-setters")
            {
                macro_rules! readback {
                    ($get:ident, $set:ident, $($borrow:tt)?) => {{
                        let mut v = std::mem::zeroed();
                        let get = io.$get.unwrap();
                        if get(spec, &mut v) == 0 {
                            log::at(stringify!($set));
                            let prior = format!("{v:?}");
                            let err = io.$set.unwrap()(spec, $($borrow)? v);
                            let read = get(spec, &mut v);
                            log::note(SUITE, stringify!($set), "OutputInfoChanged", err, &format!("{prior} read={read} {v:?}"));
                        }
                    }};
                }
                readback!(AEGP_GetOutSpecHSF, AEGP_SetOutSpecHSF, &);
                readback!(AEGP_GetOutSpecInterlaceLabel, AEGP_SetOutSpecInterlaceLabel, &);
                readback!(AEGP_GetOutSpecFPS, AEGP_SetOutSpecNativeFPS,);
                readback!(AEGP_GetOutSpecDepth, AEGP_SetOutSpecDepth,);
                readback!(AEGP_GetOutSpecAlphaLabel, AEGP_SetOutSpecAlphaLabel, &);
                readback!(AEGP_GetOutSpecSoundRate, AEGP_SetOutSpecSoundRate,);
                readback!(AEGP_GetOutSpecSoundEncoding, AEGP_SetOutSpecSoundEncoding,);
                readback!(
                    AEGP_GetOutSpecSoundSampleSize,
                    AEGP_SetOutSpecSoundSampleSize,
                );
                readback!(AEGP_GetOutSpecSoundChannels, AEGP_SetOutSpecSoundChannels,);
            }
            inspect_duration(data, spec, "changed");
            let _ = inspect_sound(io, spec, "changed");
            0
        })
    }
}

unsafe fn filename(mem: &Memory, handle: ae::AEGP_MemHandle) -> Option<PathBuf> {
    let mut size = 0;
    let mut ptr = null_mut();
    // SAFETY: the suite owns this bounded UTF-16 block until the caller
    // releases it. Copy the path before unlocking, even on a malformed path.
    unsafe {
        if mem.AEGP_GetMemHandleSize.unwrap()(handle, &mut size) != 0
            || !(2..=65536).contains(&size)
            || mem.AEGP_LockMemHandle.unwrap()(handle, &mut ptr) != 0
        {
            return None;
        }
        let words = std::slice::from_raw_parts(ptr.cast::<u16>(), size as usize / 2);
        let path = words
            .iter()
            .position(|&w| w == 0)
            .and_then(|n| String::from_utf16(&words[..n]).ok());
        mem.AEGP_UnlockMemHandle.unwrap()(handle);
        path.map(PathBuf::from)
    }
}

fn trial(folder: &Path, path: &Path) -> Option<Trial> {
    if path.parent()? != folder {
        return None;
    }
    match path.file_name()?.to_str()? {
        "stereo.b3o" | "mono.b3o" | "init.b3o" | "changed.b3o" | "straight.b3o" | "premul.b3o"
            if mode().is_some() =>
        {
            Some(Trial::Normal)
        }
        "cells.b3o" => Some(Trial::Normal),
        "failed.b3o" => Some(Trial::Failure),
        "cancel.b3o" => Some(Trial::Cancel),
        "cells (rendering).b3o" if log::is_bae() => Some(Trial::Normal),
        "failed (rendering).b3o" if log::is_bae() => Some(Trial::Failure),
        "default (rendering).b3o" if log::is_bae() => Some(Trial::Default),
        _ => None,
    }
}

fn create(folder: &Path, path: &Path, bytes: [u8; LENGTH]) -> std::io::Result<Stream> {
    trial(folder, path).ok_or(std::io::ErrorKind::InvalidInput)?;
    let mut file = BufWriter::new(std::fs::File::create_new(path)?);
    file.write_all(&bytes)?;
    Ok(file)
}

unsafe extern "C" fn start(data: Basic, spec: Out, flags: i32) -> i32 {
    event("StartAdding", &flags.to_string());
    let Some(folder) = log::folder() else {
        return BAD;
    };
    // SAFETY: the path handle is returned for this call and freed after decoding.
    unsafe {
        with_options(data, spec, "StartAdding", |io, mem, _, bytes| {
            if mode().is_some() {
                inspect_duration(data, spec, "start");
                let _ = inspect_sound(io, spec, "start");
                let (mut bits, mut alpha) = (0, std::mem::zeroed());
                let d = io.AEGP_GetOutSpecDepth.unwrap()(spec, &mut bits);
                let a = io.AEGP_GetOutSpecAlphaLabel.unwrap()(spec, &mut alpha);
                event(
                    "RenderLabel",
                    &format!(
                        "spec={} depth={bits} alpha={alpha:?} errors={d},{a}",
                        number(spec as usize)
                    ),
                );
            }
            let (mut h, mut reserved) = (null_mut(), 0);
            log::at("AEGP_GetOutSpecFilePath");
            let err = io.AEGP_GetOutSpecFilePath.unwrap()(spec, &mut h, &mut reserved);
            log::note(
                SUITE,
                "AEGP_GetOutSpecFilePath",
                "StartAdding",
                err,
                &format!("present={} reserved={reserved}", !h.is_null()),
            );
            if err != 0 {
                return err;
            }
            if h.is_null() {
                return BAD;
            }
            let path = filename(mem, h);
            mem.AEGP_FreeMemHandle.unwrap()(h);
            let Some(path) = path else {
                return BAD;
            };
            if mode().as_deref() == Some("timing") {
                event(
                    "PictureReadback",
                    if picture(io, spec).is_some() {
                        "match"
                    } else {
                        "different"
                    },
                );
                let _ = confirmed_output(data, io, mem, spec);
                let _ = output_color(data, io, spec);
                let same = revisions(data, spec, mem, &path).is_some();
                event("OutRevisions", if same { "match" } else { "different" });
            }
            let mut active = WRITING
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if active.is_some() {
                return BAD;
            }
            match create(folder, &path, bytes) {
                Ok(file) => {
                    *active = Some((spec as usize, file));
                    let case = trial(folder, &path);
                    *SEQUENCE
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner) =
                        case.map(|case| (spec as usize, case));
                    event(
                        "Sequence",
                        &format!("spec={} case={case:?}", number(spec as usize)),
                    );
                    0
                }
                Err(e) => {
                    event("Create", &format!("{:?}", e.kind()));
                    BAD
                }
            }
        })
    }
}

unsafe fn write_pixels(
    file: &mut impl Write,
    index: i32,
    world: &ae::PF_EffectWorld,
) -> std::io::Result<()> {
    let (w, h, row) = (world.width, world.height, world.rowbytes);
    if !(1..=256).contains(&w)
        || !(1..=256).contains(&h)
        || row < 4 * w
        || world.data.is_null()
        || world.world_flags & ae::PF_WorldFlag_DEEP as i32 != 0
    {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    for value in [index, w, h] {
        file.write_all(&value.to_le_bytes())?;
    }
    for y in 0..h {
        // SAFETY: only the visible ARGB pixels of each borrowed 8-bit row.
        let pixels = unsafe {
            std::slice::from_raw_parts(
                world.data.cast::<u8>().add(y as usize * row as usize),
                w as usize * 4,
            )
        };
        file.write_all(pixels)?;
    }
    Ok(())
}

// Only runner tests inject short periods of no CPU and no I/O. The
// standalone AE probe never looks for these files.
fn delay(stage: &str) {
    if !log::is_bae() {
        return;
    }
    let Some(folder) = log::folder() else { return };
    let Ok(value) = std::fs::read_to_string(folder.join(stage)) else {
        return;
    };
    let Ok(ms) = value.trim().parse::<u64>() else {
        return;
    };
    event("Sleep", stage);
    std::thread::sleep(std::time::Duration::from_millis(ms.min(2000)));
}

unsafe extern "C" fn add(
    data: Basic,
    spec: Out,
    index: i32,
    frames: i32,
    world: *const ae::PF_EffectWorld,
    origin: *const ae::A_LPoint,
    compressed: u8,
    interrupt: *mut ae::AEIO_InterruptFuncs,
) -> i32 {
    if index == 0 {
        // SAFETY: the first frame borrows a live spec.
        unsafe { inspect_duration(data, spec, "first") };
    }
    if index == 0
        && *SEQUENCE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            == Some((spec as usize, Trial::Cancel))
    {
        event("StopWindow", "10 seconds");
        // SAFETY: the interrupt hooks are borrowed only during this callback.
        if let Some(hooks) = unsafe { interrupt.as_ref() }
            && let Some(stop) = hooks.abort0
        {
            for _ in 0..200 {
                std::thread::sleep(std::time::Duration::from_millis(50));
                // SAFETY: the host supplied this hook and its matching refcon.
                let result = unsafe { stop(hooks.refcon) };
                if result != 0 {
                    event("Interrupted", &result.to_string());
                    return result;
                }
            }
        }
        event("CancelFallback", "AEIO_Err_USER_CANCEL");
        return ae::AEIO_Err_USER_CANCEL as _;
    }
    if compressed != 0 {
        return BAD;
    }
    delay("frame-ms");
    // SAFETY: the host lends the uncompressed frame and optional origin for this call.
    let Some(w) = (unsafe { world.as_ref() }) else {
        return BAD;
    };
    let (width, height, stride) = (w.width, w.height, w.rowbytes);
    event(
        "AddFrame",
        &format!(
            "{index}/{frames} {width}x{height} stride={stride} origin={} interrupt={}",
            !origin.is_null(),
            !interrupt.is_null()
        ),
    );
    let mut active = WRITING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((_, file)) = active.as_mut().filter(|(id, _)| *id == spec as usize) else {
        return BAD;
    };
    // SAFETY: the caller keeps the frame alive until this callback returns.
    unsafe { write_pixels(file, index, w) }.map_or(BAD, |_| 0)
}

unsafe extern "C" fn add_sound(
    data: Basic,
    spec: Out,
    start: *const ae::A_Time,
    count: u32,
    pcm: *const std::ffi::c_void,
) -> i32 {
    event("AddSoundChunk", &count.to_string());
    if mode().is_some() {
        if start.is_null() || pcm.is_null() || !(1..=192000).contains(&count) {
            return BAD;
        }
        // SAFETY: start and pcm are AE's borrowed inputs. Inspect only the
        // first few bytes, without assuming that samples means stereo pairs.
        return unsafe {
            output(data, |io, _| {
                let layout = inspect_sound(io, spec, "block");
                let (time, scale) = ((*start).value, (*start).scale);
                let n = (count as usize).min(16);
                let prefix = std::slice::from_raw_parts(pcm.cast::<u8>(), n);
                event(
                    "Block",
                    &format!(
                        "spec={} start={time}/{scale} count={count} layout={layout:?} first={prefix:?}",
                        number(spec as usize)
                    ),
                );
                0
            })
        };
    }
    if start.is_null() || pcm.is_null() || !(1..=48000).contains(&count) {
        return BAD;
    }
    // SAFETY: the suite, time and interleaved samples belong to this call only.
    unsafe {
        output(data, |io, _| {
            let (mut rate, mut encoding, mut bytes, mut channels) = (0.0, 0, 0, 0);
            if io.AEGP_GetOutSpecSoundRate.unwrap()(spec, &mut rate) != 0
                || io.AEGP_GetOutSpecSoundEncoding.unwrap()(spec, &mut encoding) != 0
                || io.AEGP_GetOutSpecSoundSampleSize.unwrap()(spec, &mut bytes) != 0
                || io.AEGP_GetOutSpecSoundChannels.unwrap()(spec, &mut channels) != 0
                || (rate, encoding, bytes, channels) != (48000.0, 2, 2, 2)
                || (*start).scale == 0
            {
                return BAD;
            }
            let mut active = WRITING
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some((_, file)) = active.as_mut().filter(|(id, _)| *id == spec as usize) else {
                return BAD;
            };
            let bytes = std::slice::from_raw_parts(pcm.cast::<u8>(), count as usize * 4);
            let first = (i64::from((*start).value) * 48000 / i64::from((*start).scale)) as i32;
            file.write_all(&first.to_le_bytes())
                .and_then(|_| file.write_all(&count.to_le_bytes()))
                .and_then(|_| file.write_all(bytes))
                .map_or(BAD, |_| 0)
        })
    }
}

unsafe extern "C" fn end(data: Basic, spec: Out, flags: i32) -> i32 {
    // SAFETY: the spec remains live until disposal.
    unsafe { inspect_duration(data, spec, "end") };
    event("EndAdding", &flags.to_string());
    delay("finish-ms");
    let mut active = WRITING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((_, mut file)) = active.take_if(|(id, _)| *id == spec as usize) else {
        return BAD;
    };
    file.flush().map_or(BAD, |_| 0)
}

unsafe extern "C" fn flush(data: Basic, spec: Out) -> i32 {
    if data.is_null() {
        return BAD;
    }
    let sequence = SEQUENCE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take_if(|(id, _)| *id == spec as usize);
    let case = sequence.map(|(_, case)| case);
    let result = match case {
        Some(Trial::Failure) => BAD,
        Some(Trial::Default) => DEFAULT,
        _ => 0,
    };
    let mut handle = null_mut();
    // SAFETY: inspect only whether the output still has a handle. Never
    // lock, free, change or clear it, even on the deliberate failure.
    let get = unsafe {
        inspect_duration(data, spec, "flush");
        output(data, |io, _| {
            io.AEGP_GetOutSpecOptionsHandle.unwrap()(spec, &mut handle)
        })
    };
    event(
        "Flush",
        &format!(
            "spec={} case={case:?} get={get} handle={} result={result}",
            number(spec as usize),
            number(handle as usize)
        ),
    );
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writer_rgba8_reads_three_frames_from_the_same_shared_world() {
        use bae_aex_host::ipc::{Depth, WORLD_SLACK};
        use bae_aex_host::pixel::rgba8_into_argb;
        use bae_ipc::shm::Shm;

        let (width, height) = (64, 34);
        let stride = Depth::Eight.row_bytes(width);
        let len = stride * height as usize;
        let mut shm = Shm::create(len + WORLD_SLACK).unwrap();
        shm.map[len..].fill(0xdd);
        let mut encoded = Vec::new();
        // SAFETY: the mapping outlives all three synchronous calls. It holds
        // every visible row and the extra space required by the runner.
        unsafe {
            let mut world: ae::PF_EffectWorld = std::mem::zeroed();
            world.width = width as i32;
            world.height = height as i32;
            world.rowbytes = stride as i32;
            for (index, channel) in [0, 2, 1].into_iter().enumerate() {
                let mut rgba = [0; 4];
                rgba[channel] = 255;
                rgba[3] = 255;
                let rows = rgba.repeat(len / 4);
                rgba8_into_argb([width, height], stride, &rows, stride, &mut shm.map).unwrap();
                world.data = shm.map.as_mut_ptr().cast();
                write_pixels(&mut encoded, index as i32, &world).unwrap();
            }
        }
        assert!(shm.map[len..].iter().all(|&b| b == 0xdd));
        assert_eq!(encoded.len(), 3 * (12 + len));
        for (frame, (index, pixel)) in encoded.chunks_exact(12 + len).zip([
            (0i32, [255, 255, 0, 0]),
            (1, [255, 0, 0, 255]),
            (2, [255, 0, 255, 0]),
        ]) {
            assert_eq!(frame[..4], index.to_le_bytes());
            assert_eq!(frame[4..8], width.to_le_bytes());
            assert_eq!(frame[8..12], height.to_le_bytes());
            assert!(frame[12..].chunks_exact(4).all(|p| p == pixel));
        }
    }

    #[test]
    fn output_probe_flush_after_end_preserves_pixels_and_rejects_reuse() {
        let mut pixels = [
            11u8, 12, 13, 14, 55, 66, 77, 88, 21, 22, 23, 24, 55, 66, 77, 88,
        ];
        let folder = std::env::temp_dir().join(format!("bae-cell-probe-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let path = folder.join("cells.b3o");
        assert!(create(&folder, &folder.join("wrong.b3o"), INITIAL).is_err());
        let calls = callbacks();
        assert!(
            calls.AEIO_UserOptionsDialog.is_some() && calls.AEIO_GetFlatOutputOptions.is_some()
        );
        // SAFETY: this mock descriptor points to two 8-byte rows. Neither
        // callback uses basic data. The local stream owns only the test file.
        unsafe {
            let mut world: ae::PF_EffectWorld = std::mem::zeroed();
            world.width = 1;
            world.height = 2;
            world.rowbytes = 8;
            world.data = pixels.as_mut_ptr().cast();
            let file = create(&folder, &path, INITIAL).unwrap();
            *WRITING.lock().unwrap() = Some((0, file));
            let add = calls.AEIO_AddFrame.expect("missing writer callback");
            assert_eq!(
                add(null_mut(), null_mut(), 2, 3, &world, null(), 0, null_mut()),
                0
            );
            assert_eq!(calls.AEIO_EndAdding.unwrap()(null_mut(), null_mut(), 0), 0);
            let flush = calls.AEIO_Flush.expect("missing AEIO_Flush");
            let closed = std::fs::read(&path).unwrap();
            assert_eq!(flush(null_mut(), null_mut()), BAD);
            assert_eq!(std::fs::read(&path).unwrap(), closed);
            assert_ne!(
                add(null_mut(), null_mut(), 2, 3, &world, null(), 0, null_mut()),
                0
            );
        }
        assert!(create(&folder, &path, INITIAL).is_err());
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[..16], &INITIAL);
        assert_eq!(&bytes[28..], &[11, 12, 13, 14, 21, 22, 23, 24]);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(folder).unwrap();
    }
}
