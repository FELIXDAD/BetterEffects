//! File modules registered by a general plug-in. Only descriptions leave
//! the runner. A reader's calls, plug-in ID and refcon stay together here.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use after_effects_sys as ae;
use bae_aex_host::ipc::{Depth, FILE_SOUND_BLOCK, FileInfo, FileTime, WORLD_SLACK};
use bae_aex_host::stay::FileFormat;

use crate::aegp::input::Spec;
use crate::host::World;
use crate::{aegp, gaps, general};

// Signed constants on Windows, unsigned on macOS and Linux.
const INPUT: u32 = ae::AEIO_MFlag_INPUT as _;
const OUTPUT: u32 = ae::AEIO_MFlag_OUTPUT as _;
const AUDIO: u32 = ae::AEIO_MFlag_AUDIO as _;
const ALPHA_CONVERTED: i32 = ae::AEIO_DFlags_DID_ALPHA_CONV as _;
const VIDEO: u32 = ae::AEIO_MFlag_VIDEO as _;
const FILE: u32 = ae::AEIO_MFlag_FILE as _;
const STILL: u32 = ae::AEIO_MFlag_STILL as _;
const NO_TIME: u32 = ae::AEIO_MFlag_NO_TIME as _;

mod settings;
mod writer;
pub use settings::{FileImport, MovieAlpha, MoviePicture, MovieSound, MovieSpec, MovieTiming};
pub use writer::Movie;

#[derive(Clone)]
struct Module {
    id: ae::AEGP_PluginID,
    refcon: usize,
    format: FileFormat,
    calls: ae::AEIO_FunctionBlock4,
}

/// All modules from one plug-in file, in registration order.
pub struct Formats {
    modules: Vec<Module>,
    importers: Vec<aegp::fim::Flavor>,
    inputs: BTreeMap<usize, (usize, Spec)>,
}

impl Module {
    fn basic(&self) -> ae::AEIO_BasicData {
        ae::AEIO_BasicData {
            msg_func: Some(message),
            pica_basicP: crate::host::suites(),
            aegp_plug_id: self.id,
            aegp_refconPV: self.refcon as _,
        }
    }
}

// AEIO_MessageFunc returns void. Leave the file callback's result to the module.
unsafe extern "C" fn message(error: ae::A_Err, text: *const ae::A_char) {
    let bytes = if text.is_null() {
        &[][..]
    } else {
        // SAFETY: the module supplies a terminated string for this call.
        unsafe { std::ffi::CStr::from_ptr(text) }.to_bytes()
    };
    let text = crate::host::text(bytes);
    eprintln!("bae-aex-runner: AEIO ({error}): {text:?}");
}

// Both the desktop discovery process and the dedicated I/O process
// start one plug-in. Guest registrations never reach this list.
static STARTING: Mutex<Vec<Module>> = Mutex::new(Vec::new());

pub(crate) fn extension(ext: ae::AEIO_FileExt) -> Option<String> {
    let bytes = ext.extension.map(|b| b as u8);
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    let suffix = &bytes[..end];
    if suffix.is_empty() || !suffix.iter().all(u8::is_ascii_alphanumeric) {
        return None;
    }
    Some(std::str::from_utf8(suffix).ok()?.to_ascii_lowercase())
}

fn describe(info: &ae::AEIO_ModuleInfo) -> Option<FileFormat> {
    let first = usize::try_from(info.num_filetypes).ok()?;
    let end = first + usize::try_from(info.num_extensions).ok()?;
    let used = end + usize::try_from(info.num_clips).ok()?;
    if used > info.read_kinds.len() {
        return None;
    }
    let mut extensions = Vec::new();
    let mut kinds = Vec::new();
    if info.flags & INPUT != 0 {
        for entry in &info.read_kinds[..first] {
            // SAFETY: the first num_filetypes records are the classic file kinds.
            let k = unsafe { entry.mac };
            if k.type_ != 0 {
                kinds.push([k.type_, k.creator]);
            }
        }
        for kind in &info.read_kinds[first..end] {
            // SAFETY: only the middle section of read_kinds contains file
            // extensions. File type and clipboard entries have different tags.
            if let Some(ext) = extension(unsafe { kind.ext })
                && !extensions.contains(&ext)
            {
                extensions.push(ext);
            }
        }
    }
    let name = info.name.map(|c| c as u8);
    let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    Some(FileFormat {
        register6: false,
        index: 0,
        signature: info.sig,
        name: String::from_utf8_lossy(&name[..end]).into_owned(),
        extensions,
        kinds,
        import_modes: 0,
        auxiliary: Vec::new(),
        creates: if info.flags & OUTPUT != 0 {
            extension(info.create_ext)
        } else {
            None
        },
        movie: None,
        // STILL describes the output. AE imported a STILL reader that
        // declared its own timeline as a movie and refused a sequence.
        still_input: info.flags & (INPUT | NO_TIME) == INPUT | NO_TIME,
        flags: [info.flags, info.flags2],
    })
}

// A create suffix alone also describes still, audio-only and incomplete
// registrations. Never publish callback addresses.
fn movie_output(
    info: &ae::AEIO_ModuleInfo,
    calls: &ae::AEIO_FunctionBlock4,
) -> Option<bae_aex_host::stay::MovieOutput> {
    const VIDEO_FILE: u32 = OUTPUT | VIDEO | FILE;
    (info.flags & (VIDEO_FILE | STILL) == VIDEO_FILE
        && calls.AEIO_StartAdding.is_some()
        && calls.AEIO_AddFrame.is_some()
        && calls.AEIO_EndAdding.is_some())
    .then_some(bae_aex_host::stay::MovieOutput {
        max_size: [info.max_width, info.max_height],
        dialog: calls.AEIO_UserOptionsDialog.is_some(),
        depths: calls.AEIO_GetDepths.is_some(),
        audio: info.flags & AUDIO != 0 && calls.AEIO_AddSoundChunk.is_some(),
    })
}

pub(crate) fn register(
    id: ae::AEGP_PluginID,
    refcon: ae::AEGP_IORefcon,
    info: &ae::AEIO_ModuleInfo,
    calls: &ae::AEIO_FunctionBlock4,
) -> ae::A_Err {
    // Registration used only to receive start-up calls. No file to offer.
    if info.sig == 0 && info.flags == 0 {
        return aegp::ok();
    }
    let Some(mut format) = describe(info) else {
        gaps::once(gaps::Key::Text("invalid AEIO counts".into()), || {
            format!(
                "AEGP_RegisterIO: ignored module {:#x} with invalid file kind counts",
                info.sig
            )
        });
        return aegp::ok();
    };
    if format.creates.is_some() {
        format.movie = movie_output(info, calls);
    }
    let mut all = STARTING.lock().unwrap_or_else(PoisonError::into_inner);
    format.index = all.len();
    if all.iter().any(|m| m.format.signature == format.signature) {
        gaps::once(gaps::Key::Text("duplicate AEIO signature".into()), || {
            format!(
                "AEGP_RegisterIO: repeated signature {:#x}, keeping module {}",
                info.sig, format.index
            )
        });
    }
    all.push(Module {
        id,
        refcon: refcon as usize,
        format,
        calls: *calls,
    });
    aegp::ok()
}

/// Once the entry points have returned, no mutex is needed while calling
/// plug-ins. A failed start must not leave callbacks for another start.
pub(crate) fn registered() -> Formats {
    let mut modules = std::mem::take(&mut *STARTING.lock().unwrap_or_else(PoisonError::into_inner));
    let mut importers = aegp::fim::registered(modules.len());
    // The map belongs to this file plug-in, not to one particular InSpec.
    // Send it just once even when the file registers several readers.
    let auxiliary = aegp::input::take_auxiliary();
    if let Some(first) = modules
        .first_mut()
        .map(|m| &mut m.format)
        .or_else(|| importers.first_mut().map(|m| &mut m.format))
    {
        first.auxiliary = auxiliary;
    }
    Formats {
        importers,
        modules,
        inputs: BTreeMap::new(),
    }
}

thread_local! {
    static CLASSIC: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Only for a fresh file process, never for resident command/idle hooks.
pub(crate) fn negotiating(version: i32) -> bool {
    matches!(version, 7 | 8) && CLASSIC.get() && !general::starting_guest()
}

/// Activate only the documented registration path in this dedicated runner.
pub fn start_classic(plugin: &Path) -> Result<Formats, String> {
    let was = CLASSIC.replace(true);
    let result = start(plugin);
    CLASSIC.set(was);
    let mut files = result?;
    for module in &mut files.modules {
        module.format.register6 = true;
    }
    for module in &mut files.importers {
        module.format.register6 = true;
    }
    Ok(files)
}

/// Unlike a resident, this runner returns to the ordinary request loop.
pub fn start(plugin: &Path) -> Result<Formats, String> {
    let result = general::started_as(plugin, false);
    let modules = registered();
    result?;
    if modules.modules.is_empty() && modules.importers.is_empty() {
        return Err("no AEIO modules registered".into());
    }
    Ok(modules)
}

impl Formats {
    /// What BAE can cache and match without starting the plug-in again.
    pub fn descriptions(&self) -> Vec<FileFormat> {
        self.modules
            .iter()
            .map(|m| m.format.clone())
            .chain(self.importers.iter().map(|m| m.format.clone()))
            .collect()
    }

    /// Invoke only a registered importer from this plug-in and this scan.
    pub fn import(
        &self,
        index: usize,
        signature: i32,
        request: &FileImport,
    ) -> Result<std::path::PathBuf, String> {
        let importer = self
            .importers
            .iter()
            .find(|f| f.format.index == index && f.format.signature == signature)
            .ok_or("no such file importer")?;
        let (_, name) = file_name(&request.path)?;
        importer.resolve(request, &name)
    }

    /// Invoke a project-aware callback inside the caller's single transaction.
    pub fn import_project(
        &self,
        index: usize,
        signature: i32,
        request: &FileImport,
        comp: bool,
    ) -> Result<u32, String> {
        let importer = self
            .importers
            .iter()
            .find(|f| f.format.index == index && f.format.signature == signature)
            .ok_or("no such file importer")?;
        let (_, name) = file_name(&request.path)?;
        importer.project(request, &name, comp)
    }

    fn reader(&self, index: usize, signature: i32) -> Result<&Module, String> {
        self.modules
            .get(index)
            .filter(|m| m.format.signature == signature && m.format.flags[0] & INPUT != 0)
            .ok_or_else(|| "no such AEIO reader".into())
    }

    /// The caller selects a candidate by suffix. Only its reader knows
    /// whether the contents really belong to it.
    pub fn verify(&self, index: usize, signature: i32, path: &Path) -> Result<bool, String> {
        let module = self.reader(index, signature)?;
        let verify = module
            .calls
            .AEIO_VerifyFileImportable
            .ok_or("no AEIO_VerifyFileImportable")?;
        let (_, name) = file_name(path)?;
        let mut yes = 0;
        let mut basic = module.basic();
        let _doing = crate::crash::doing("AEIO_VerifyFileImportable");
        // SAFETY: registered by this runner's still-loaded plug-in. The
        // NUL-terminated name and output boolean live through the call.
        let err = unsafe { verify(&mut basic, signature, name.as_ptr(), &mut yes) };
        if err == 0 {
            Ok(yes != 0)
        } else {
            Err(format!("AEIO_VerifyFileImportable failed ({err})"))
        }
    }

    /// Create a spec only for an initialized reader. A second file uses
    /// the same module and a different spec and options handle.
    pub fn open(
        &mut self,
        index: usize,
        signature: i32,
        path: &Path,
    ) -> Result<(usize, FileInfo, bae_aex_host::ipc::FileColor), String> {
        let module = self.reader(index, signature)?;
        let open = module
            .calls
            .AEIO_InitInSpecFromFile
            .ok_or("no AEIO_InitInSpecFromFile")?;
        let (path, name) = file_name(path)?;
        let spec = Spec::new(path);
        let _doing = crate::crash::doing("AEIO_InitInSpecFromFile");
        // SAFETY: the module remains loaded. The file name lives for this
        // call and the spec is registered until after DisposeInSpec.
        let err = unsafe { open(&mut module.basic(), name.as_ptr(), spec.handle()) };
        if err != 0 {
            return Err(format!("AEIO_InitInSpecFromFile failed ({err})"));
        }
        let id = spec.handle() as usize;
        let mut info = spec.info();
        info.stereo_pcm &=
            module.format.flags[0] & AUDIO != 0 && module.calls.AEIO_GetSound.is_some();
        let color = spec.take_color();
        self.inputs.insert(id, (index, spec));
        Ok((id, info, color))
    }

    /// Read a whole 8-bit frame straight into the caller's mapping.
    pub fn draw(
        &self,
        id: usize,
        size: [i32; 2],
        at: FileTime,
        mapping: &mut [u8],
    ) -> Result<(), String> {
        let (index, spec) = self.inputs.get(&id).ok_or("no such AEIO input")?;
        let module = &self.modules[*index];
        let draw = module
            .calls
            .AEIO_DrawSparseFrame
            .ok_or("no AEIO_DrawSparseFrame")?;
        let info = spec.info();
        let len = info.argb_bytes().ok_or("invalid AEIO frame dimensions")?;
        if size != info.size || len + WORLD_SLACK > mapping.len() {
            return Err("AEIO input does not fit the requested world".into());
        }
        let params = full_frame(size, at)?;
        let mut world = World {
            width: size[0] as u32,
            height: size[1] as u32,
            depth: Depth::Eight,
            origin: [0; 2],
            pixels: &mut mapping[..len],
        }
        .layer();
        let mut flags = 0;
        let _doing = crate::crash::doing("AEIO_DrawSparseFrame");
        // SAFETY: the module and its options stay live and the output has
        // the described height and padded stride. Only this call writes it.
        let err = unsafe {
            draw(
                &mut module.basic(),
                spec.handle(),
                &params,
                &mut world,
                &mut flags,
            )
        };
        if err != 0 {
            return Err(format!("AEIO_DrawSparseFrame failed ({err})"));
        }
        if flags & ALPHA_CONVERTED != 0 {
            return Err("unsupported AEIO alpha conversion".into());
        }
        Ok(())
    }

    /// AE 26.2.1 asked for one more pair than it wrote to the sound track.
    /// Keep that pair in the mapping, outside the slice returned to the mixer.
    pub fn sound(
        &self,
        id: usize,
        first: u32,
        count: u32,
        mapping: &mut [u8],
    ) -> Result<(), String> {
        let (index, spec) = self.inputs.get(&id).ok_or("no such AEIO input")?;
        let module = &self.modules[*index];
        let callback = module.calls.AEIO_GetSound.ok_or("no AEIO_GetSound")?;
        if !spec.info().stereo_pcm || module.format.flags[0] & AUDIO == 0 {
            return Err("unsupported AEIO sound format".into());
        }
        if !(1..=FILE_SOUND_BLOCK).contains(&count)
            || first.checked_add(count).is_none()
            || (count as usize + 1) * 4 > mapping.len()
        {
            return Err("invalid AEIO sample range".into());
        }
        let start = ae::A_Time {
            value: first.try_into().map_err(|_| "AEIO sample time overflow")?,
            scale: if first == 0 { 1 } else { 48_000 },
        };
        let pairs = count + 1;
        // Round up on the measured duration clock. The integral sample
        // range remains authoritative even when a tick is fractional.
        let scale = 1 << 25;
        let duration = ae::A_Time {
            value: (u64::from(pairs) * u64::from(scale)).div_ceil(48_000) as i32,
            scale,
        };
        let _doing = crate::crash::doing("AEIO_GetSound");
        // SAFETY: the module and input are live. Each stereo pair takes four
        // bytes and the checked mapping includes the trailing guard pair.
        let err = unsafe {
            callback(
                &mut module.basic(),
                spec.handle(),
                ae::AEIO_SndQuality_HI as _,
                &interrupts(),
                &start,
                &duration,
                first,
                pairs,
                mapping.as_mut_ptr().cast(),
            )
        };
        if err == 0 {
            Ok(())
        } else {
            Err(format!("AEIO_GetSound failed ({err})"))
        }
    }

    /// Let the module release its own private options before removing the spec.
    pub fn close(&mut self, id: usize) -> Result<(), String> {
        let (index, spec) = self.inputs.remove(&id).ok_or("no such AEIO input")?;
        let module = &self.modules[index];
        let mut basic = module.basic();
        let mut result = Ok(());
        for (name, callback) in [
            ("AEIO_CloseSourceFiles", module.calls.AEIO_CloseSourceFiles),
            ("AEIO_DisposeInSpec", module.calls.AEIO_DisposeInSpec),
        ] {
            if let Some(call) = callback {
                let _doing = crate::crash::doing(name);
                // SAFETY: the module and its initialized spec are live here.
                let err = unsafe { call(&mut basic, spec.handle()) };
                if err != 0 {
                    result = Err(format!("{name} failed ({err})"));
                }
            }
        }
        result
    }
}

// The parent watches this process and stops an abandoned read. These
// callbacks do not retain the reader's thread or send progress messages.
unsafe extern "C" fn keep_reading(_: *mut std::ffi::c_void) -> i32 {
    0
}

unsafe extern "C" fn progress(_: *mut std::ffi::c_void, _: i32, _: i32) -> i32 {
    0
}

fn interrupts() -> ae::AEIO_InterruptFuncs {
    ae::AEIO_InterruptFuncs {
        refcon: std::ptr::null_mut(),
        abort0: Some(keep_reading),
        progress0: Some(progress),
    }
}

// AE 26.2.1: original dimensions on both sides of each ratio, an empty
// required region for the full picture, and separate clocks for tr and duration.
fn full_frame(
    [width, height]: [i32; 2],
    at: FileTime,
) -> Result<ae::AEIO_DrawSparseFramePB, String> {
    if at.start.0 < 0 || at.start.1 == 0 || at.duration.0 <= 0 || at.duration.1 == 0 {
        return Err("invalid AEIO frame time".into());
    }
    let time = |(value, scale)| ae::A_Time { value, scale };
    let ratio = |num| ae::A_Ratio {
        num,
        den: num as u32,
    };
    Ok(ae::AEIO_DrawSparseFramePB {
        qual: ae::AEIO_Qual_HIGH as _,
        rs: ae::AEIO_RationalScale {
            x: ratio(width),
            y: ratio(height),
        },
        tr: time(at.start),
        duration: time(at.duration),
        required_region: ae::A_LRect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        inter: interrupts(),
    })
}

fn file_name(path: &Path) -> Result<(&str, Vec<u16>), String> {
    let path = path
        .to_str()
        .filter(|s| !s.contains('\0'))
        .ok_or("invalid file name")?;
    Ok((path, path.encode_utf16().chain([0]).collect()))
}

impl Drop for Formats {
    fn drop(&mut self) {
        while let Some(&id) = self.inputs.keys().next() {
            let _ = self.close(id);
        }
    }
}

#[cfg(test)]
mod draw_tests {
    use super::*;

    #[test]
    fn pulse_sound_request_matches_the_lossless_render_in_ae_26() {
        unsafe extern "C" fn measure(
            _: *mut ae::AEIO_BasicData,
            _: ae::AEIO_InSpecH,
            quality: i32,
            interrupt: *const ae::AEIO_InterruptFuncs,
            start: *const ae::A_Time,
            duration: *const ae::A_Time,
            first: u32,
            count: u32,
            out: *mut std::ffi::c_void,
        ) -> i32 {
            // SAFETY: this test driver supplies both times and space for the guard pair.
            unsafe {
                if quality != 1
                    || interrupt.is_null()
                    || (first, count) != (0, 6001)
                    || ((*start).value, (*start).scale) != (0, 1)
                    || ((*duration).value, (*duration).scale) != (4195004, 33554432)
                {
                    return 1;
                }
                out.cast::<[u8; 4]>().add(6000).write([17; 4]);
            }
            0
        }
        let spec = Spec::new("pulse.b3a");
        let id = spec.handle() as usize;
        // SAFETY: real suite slots, zero-initialized descriptor and optional callbacks.
        let (mut info, mut calls): (ae::AEIO_ModuleInfo, ae::AEIO_FunctionBlock4) = unsafe {
            let io = &*aegp::suite(b"AEGP IO In Suite\0", 8)
                .unwrap()
                .cast::<ae::AEGP_IOInSuite7>();
            io.AEGP_SetInSpecSoundRate.unwrap()(spec.handle(), 48000.);
            io.AEGP_SetInSpecSoundEncoding.unwrap()(spec.handle(), 2);
            io.AEGP_SetInSpecSoundSampleSize.unwrap()(spec.handle(), 2);
            io.AEGP_SetInSpecSoundChannels.unwrap()(spec.handle(), 2);
            std::mem::zeroed()
        };
        info.flags = AUDIO | INPUT;
        calls.AEIO_GetSound = Some(measure);
        let files = Formats {
            importers: Vec::new(),
            modules: vec![Module {
                id: 1,
                refcon: 0,
                format: describe(&info).unwrap(),
                calls,
            }],
            inputs: BTreeMap::from([(id, (0, spec))]),
        };
        let mut bytes = vec![99; 24008];
        assert!(files.sound(id, 0, 6000, &mut bytes[..24003]).is_err());
        files.sound(id, 0, 6000, &mut bytes).unwrap();
        assert_eq!(&bytes[24000..], [17, 17, 17, 17, 99, 99, 99, 99]);
    }

    unsafe extern "C" fn measured(
        _: *mut ae::AEIO_BasicData,
        _: ae::AEIO_InSpecH,
        params: *const ae::AEIO_DrawSparseFramePB,
        world: *mut ae::PF_EffectWorld,
        flags: *mut i32,
    ) -> i32 {
        // SAFETY: this test is called with the runner's borrowed world.
        unsafe {
            let (p, w) = (&*params, &mut *world);
            let r = p.required_region;
            if (p.tr.value, p.tr.scale) != (2, 24)
                || (p.duration.value, p.duration.scale) != (1024, 24576)
                || (p.rs.x.num, p.rs.x.den) != (65, 65)
                || (p.rs.y.num, p.rs.y.den) != (33, 33)
                || [r.left, r.top, r.right, r.bottom] != [0; 4]
                || p.qual != 1
                || p.inter.abort0.is_none()
                || p.inter.progress0.is_none()
                || (w.width, w.height, w.rowbytes, w.world_flags) != (65, 33, 320, 0)
            {
                return 1;
            }
            *flags = 0;
            w.data.byte_add(32 * 320).add(64).write(ae::PF_Pixel {
                alpha: 192,
                red: 0,
                green: 0,
                blue: 255,
            });
        }
        0
    }

    #[test]
    fn full_picture_matches_the_request_for_frame_two_in_ae_26() {
        let spec = Spec::new("three.b3f");
        let id = spec.handle() as usize;
        // SAFETY: the same v8 suite as the opener uses. Blank callback
        // entries are optional. No global registration is needed.
        let (info, mut calls): (ae::AEIO_ModuleInfo, ae::AEIO_FunctionBlock4) = unsafe {
            let suite = aegp::suite(b"AEGP IO In Suite\0", 8).unwrap();
            let io = &*suite.cast::<ae::AEGP_IOInSuite7>();
            assert_eq!(
                io.AEGP_SetInSpecDimensions.unwrap()(spec.handle(), 65, 33),
                0
            );
            std::mem::zeroed()
        };
        calls.AEIO_DrawSparseFrame = Some(measured);
        let files = Formats {
            importers: Vec::new(),
            modules: vec![Module {
                id: 1,
                refcon: 0,
                format: describe(&info).unwrap(),
                calls,
            }],
            inputs: BTreeMap::from([(id, (0, spec))]),
        };
        let at = FileTime {
            start: (2, 24),
            duration: (1024, 24576),
        };
        let mut pixels = vec![37; 320 * 33 + WORLD_SLACK];
        assert!(files.draw(id, [65, 33], at, &mut pixels[1..]).is_err());
        files
            .draw(id, [65, 33], at, &mut pixels)
            .expect("draw frame two");
        let offset = 32 * 320 + 64 * 4;
        assert_eq!(&pixels[offset..offset + 4], &[192, 0, 0, 255]);
        assert!(pixels[offset + 4..].iter().all(|&b| b == 37));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_module_can_report_a_file_error() {
        // SAFETY: empty description and optional callback slots.
        let (info, calls): (ae::AEIO_ModuleInfo, ae::AEIO_FunctionBlock4) =
            unsafe { std::mem::zeroed() };
        let module = Module {
            id: 1,
            refcon: 0,
            format: describe(&info).unwrap(),
            calls,
        };
        let report = module
            .basic()
            .msg_func
            .expect("missing AEIO message callback");
        // SAFETY: the message lives through the call. A number alone is valid too.
        unsafe {
            report(27, c"Invalid movie header".as_ptr());
            report(28, std::ptr::null());
        }
    }

    #[test]
    fn still_outputs_and_numbered_inputs_are_independent_capabilities() {
        // SAFETY: all arrays and kind counts are empty.
        let mut info: ae::AEIO_ModuleInfo = unsafe { std::mem::zeroed() };
        for (flags, still) in [
            (INPUT | FILE | STILL, false),
            (INPUT | FILE | STILL | NO_TIME, true),
            (INPUT | FILE | NO_TIME, true),
            (OUTPUT | FILE | NO_TIME, false),
        ] {
            info.flags = flags;
            assert_eq!(describe(&info).unwrap().still_input, still);
        }
    }

    #[test]
    fn movie_output_needs_all_three_frame_callbacks() {
        unsafe extern "C" fn boundary(
            _: *mut ae::AEIO_BasicData,
            _: ae::AEIO_OutSpecH,
            _: i32,
        ) -> i32 {
            0
        }
        unsafe extern "C" fn add(
            _: *mut ae::AEIO_BasicData,
            _: ae::AEIO_OutSpecH,
            _: i32,
            _: i32,
            _: *const ae::PF_EffectWorld,
            _: *const ae::A_LPoint,
            _: u8,
            _: *mut ae::AEIO_InterruptFuncs,
        ) -> i32 {
            0
        }
        // SAFETY: blank descriptor and optional function table, never invoked.
        let (mut info, mut calls): (ae::AEIO_ModuleInfo, ae::AEIO_FunctionBlock4) =
            unsafe { std::mem::zeroed() };
        info.flags = OUTPUT | FILE | VIDEO;
        info.max_width = 512;
        info.max_height = 128;
        calls.AEIO_StartAdding = Some(boundary);
        calls.AEIO_EndAdding = Some(boundary);
        assert!(movie_output(&info, &calls).is_none());
        calls.AEIO_AddFrame = Some(add);
        assert_eq!(
            movie_output(&info, &calls),
            Some(bae_aex_host::stay::MovieOutput {
                max_size: [512, 128],
                dialog: false,
                depths: false,
                audio: false
            }),
            "writer limits not recorded"
        );
        for flags in [
            INPUT | FILE | VIDEO,
            OUTPUT | FILE,
            OUTPUT | VIDEO,
            OUTPUT | FILE | VIDEO | STILL,
        ] {
            info.flags = flags;
            assert!(movie_output(&info, &calls).is_none());
        }
        info.flags = OUTPUT | FILE | VIDEO;
        calls.AEIO_StartAdding = None;
        assert!(movie_output(&info, &calls).is_none());
        calls.AEIO_StartAdding = Some(boundary);
        calls.AEIO_EndAdding = None;
        assert!(movie_output(&info, &calls).is_none());
    }

    #[test]
    fn only_extensions_between_file_types_and_clips_are_read() {
        // SAFETY: blank module, with the three sections initialized below.
        let mut info: ae::AEIO_ModuleInfo = unsafe { std::mem::zeroed() };
        info.flags = INPUT;
        info.num_filetypes = 1;
        info.num_extensions = 2;
        info.num_clips = 1;
        for (kind, bytes) in info
            .read_kinds
            .iter_mut()
            .zip([*b"bad", *b"B3F", *b"b3f", *b"end"])
        {
            kind.ext = ae::AEIO_FileExt {
                pad: 0,
                extension: bytes.map(|b| b as _),
            };
        }
        let format = describe(&info).unwrap();
        assert_eq!(format.extensions, ["b3f"]);
        assert_eq!(format.creates, None);
        info.num_clips = -1;
        assert!(describe(&info).is_none());
        info.num_clips = 14;
        assert!(describe(&info).is_none());
        // The extension-only probe is intentionally still discoverable.
        info.num_filetypes = 0;
        info.num_clips = 0;
        info.num_extensions = 1;
        info.read_kinds[0] = info.read_kinds[1];
        assert_eq!(describe(&info).unwrap().extensions, ["b3f"]);
    }

    #[test]
    fn keep_starting_after_invalid_counts_and_repeated_signatures() {
        unsafe extern "C" fn verify(
            data: *mut ae::AEIO_BasicData,
            sig: i32,
            _: *const u16,
            yes: *mut u8,
        ) -> i32 {
            // SAFETY: verify supplies the BasicData and writable output for this call.
            unsafe { *yes = u8::from((*data).aegp_plug_id == 3 && sig == 4) };
            0
        }
        // SAFETY: blank module, blank function table with optional callbacks.
        let (mut info, mut calls): (ae::AEIO_ModuleInfo, ae::AEIO_FunctionBlock4) =
            unsafe { std::mem::zeroed() };
        calls.AEIO_VerifyFileImportable = Some(verify);
        info.flags = INPUT;
        info.sig = 4;
        let null = std::ptr::null_mut();
        let first = register(1, null, &info, &calls);
        info.num_clips = -1;
        let invalid = register(2, null, &info, &calls);
        info.num_clips = 0;
        let duplicate = register(3, null, &info, &calls);
        let formats = registered();
        assert_eq!([first, invalid, duplicate], [aegp::ok(); 3]);
        let readers = formats.descriptions();
        assert_eq!(readers.len(), 2);
        assert_eq!([readers[0].index, readers[1].index], [0, 1]);
        assert!(!formats.verify(0, 4, Path::new("one")).unwrap());
        assert!(formats.verify(1, 4, Path::new("two")).unwrap());
    }
}
