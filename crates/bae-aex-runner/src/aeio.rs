//! File modules registered by a general plug-in. Only descriptions leave
//! the runner. A reader's calls, plug-in ID and refcon stay together here.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use after_effects_sys as ae;
use bae_aex_host::ipc::FileInfo;
use bae_aex_host::stay::FileFormat;

use crate::aegp::input::Spec;
use crate::{aegp, gaps, general};

// Signed constants on Windows, unsigned on macOS and Linux.
const INPUT: u32 = ae::AEIO_MFlag_INPUT as _;
const OUTPUT: u32 = ae::AEIO_MFlag_OUTPUT as _;

struct Module {
    id: ae::AEGP_PluginID,
    refcon: usize,
    format: FileFormat,
    calls: ae::AEIO_FunctionBlock4,
}

/// All modules from one plug-in file, in registration order.
pub struct Formats {
    modules: Vec<Module>,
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

fn extension(ext: ae::AEIO_FileExt) -> Option<String> {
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
    if info.flags & INPUT != 0 {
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
        index: 0,
        signature: info.sig,
        name: String::from_utf8_lossy(&name[..end]).into_owned(),
        extensions,
        creates: if info.flags & OUTPUT != 0 {
            extension(info.create_ext)
        } else {
            None
        },
        flags: [info.flags, info.flags2],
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
    let modules = std::mem::take(&mut *STARTING.lock().unwrap_or_else(PoisonError::into_inner));
    Formats {
        modules,
        inputs: BTreeMap::new(),
    }
}

/// Unlike a resident, this runner returns to the ordinary request loop.
pub fn start(plugin: &Path) -> Result<Formats, String> {
    let result = general::started_as(plugin, false);
    let modules = registered();
    result?;
    if modules.modules.is_empty() {
        return Err("no AEIO modules registered".into());
    }
    Ok(modules)
}

impl Formats {
    /// What BAE can cache and match without starting the plug-in again.
    pub fn descriptions(&self) -> Vec<FileFormat> {
        self.modules.iter().map(|m| m.format.clone()).collect()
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
    ) -> Result<(usize, FileInfo), String> {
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
        let info = spec.info();
        self.inputs.insert(id, (index, spec));
        Ok((id, info))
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
