//! File importers registered at startup. Only plain format descriptions leave
//! the runner. A callback can select one staged source on its own thread.
use std::cell::RefCell;
use std::ffi::c_char;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::{bad, fresh, ok};
use after_effects_sys as ae;
use bae_aex_host::ipc::FileImport;
use bae_aex_host::stay::FileFormat;

type Options = ae::AE_FIM_ImportOptions;
type Item = ae::AEGP_ItemH;
type Sequence = ae::AEGP_FileSequenceImportOptions;

pub(crate) struct Flavor {
    pub format: FileFormat,
    guest: bool,
    callbacks: Option<ae::AE_FIM_ImportCallbacks>,
}

thread_local! {
    static STARTING: RefCell<Vec<Flavor>> = const { RefCell::new(Vec::new()) };
    static CURRENT: RefCell<Option<Import>> = const { RefCell::new(None) };
}

pub(crate) fn registered(first: usize) -> Vec<Flavor> {
    let mut entries = STARTING.take();
    entries.retain(|f| {
        !f.guest
            && f.callbacks.is_some()
            && (!f.format.extensions.is_empty() || !f.format.kinds.is_empty())
    });
    for (i, entry) in entries.iter_mut().enumerate() {
        entry.format.index = first + i;
    }
    entries
}

pub(super) unsafe extern "C" fn import_flavor(name: *const c_char, out: *mut i32) -> ae::A_Err {
    // SAFETY: the plug-in lends the terminated name and a writable ID.
    let (Some(name), Some(out)) = (unsafe { super::idle::name(name.cast(), false) }, unsafe {
        fresh(out)
    }) else {
        return bad();
    };
    STARTING.with_borrow_mut(|entries| {
        *out = entries.len() as i32 + 1;
        entries.push(Flavor {
            format: FileFormat {
                index: 0,
                signature: *out,
                name,
                extensions: Vec::new(),
                kinds: Vec::new(),
                auxiliary: Vec::new(),
                creates: None,
                movie: None,
                flags: [0; 2],
            },
            guest: crate::general::starting_guest(),
            callbacks: None,
        });
        ok()
    })
}

fn update(id: i32, set: impl FnOnce(&mut Flavor) -> ae::A_Err) -> ae::A_Err {
    STARTING.with_borrow_mut(|entries| {
        let Some(f) = entries.get_mut((id as usize).wrapping_sub(1)) else {
            return bad();
        };
        if f.guest != crate::general::starting_guest() {
            return bad();
        }
        set(f)
    })
}

pub(super) unsafe extern "C" fn flavor_types(
    id: i32,
    kinds: i32,
    mac: *const ae::AEIO_FileKind,
    n: i32,
    exts: *const ae::AEIO_FileKind,
) -> ae::A_Err {
    if !(0..=256).contains(&n)
        || (n > 0 && exts.is_null())
        || !(0..=256).contains(&kinds)
        || (kinds > 0 && mac.is_null())
    {
        return bad();
    }
    update(id, |f| {
        let mut matched = false;
        for i in 0..kinds as usize {
            // SAFETY: the first array contains exactly kinds classic records.
            let k = unsafe { (*mac.add(i)).mac };
            if k.type_ != 0 {
                matched = true;
                let code = [k.type_, k.creator];
                if !f.format.kinds.contains(&code) {
                    f.format.kinds.push(code);
                }
            }
        }
        for i in 0..n as usize {
            // SAFETY: the host receives n extension entries in the second array.
            if let Some(ext) = crate::aeio::extension(unsafe { (*exts.add(i)).ext }) {
                matched = true;
                if !f.format.extensions.contains(&ext) {
                    f.format.extensions.push(ext);
                }
            }
        }
        if matched {
            ok()
        } else {
            crate::gaps::refused_for(
                ae::PF_Err_INVALID_CALLBACK as ae::A_Err,
                "AEGP_RegisterImportFlavorFileTypes: no supported extension or file kind",
            )
        }
    })
}

pub(super) unsafe extern "C" fn flavor_callbacks(
    id: i32,
    flag: i32,
    callbacks: *const ae::AE_FIM_ImportCallbacks,
) -> ae::A_Err {
    // SAFETY: the plug-in supplies this record only for registration.
    let Some(calls) = (unsafe { callbacks.as_ref() }) else {
        return bad();
    };
    if calls.import_cb.is_none() {
        return bad();
    }
    // A comp needs a project transaction, not one source. Do not publish it
    // or accidentally replace the footage callback for this flavor.
    update(id, |f| match flag {
        0 => {
            f.callbacks = Some(*calls);
            ok()
        }
        2 => crate::gaps::refused_for(
            ae::PF_Err_INVALID_CALLBACK as ae::A_Err,
            "AEGP_RegisterImportFlavorImportCallbacks: comp import unavailable",
        ),
        _ => bad(),
    })
}

struct Import {
    token: usize,
    sequence: Sequence,
    staged: Option<PathBuf>,
    selected: bool,
}

impl Import {
    fn item(&self) -> Item {
        (self.token + 1) as Item
    }
}

fn current(options: Options, call: impl FnOnce(&mut Import) -> ae::A_Err) -> ae::A_Err {
    CURRENT.with_borrow_mut(|active| {
        let Some(import) = active.as_mut().filter(|v| v.token == options as usize) else {
            return bad();
        };
        call(import)
    })
}

pub(super) unsafe extern "C" fn sequence_options(
    options: Options,
    out: *mut Sequence,
) -> ae::A_Err {
    // SAFETY: output belongs to the calling plug-in.
    let Some(out) = (unsafe { fresh(out) }) else {
        return bad();
    };
    current(options, |import| {
        *out = import.sequence;
        ok()
    })
}

pub(super) unsafe extern "C" fn set_imported_item(options: Options, item: Item) -> ae::A_Err {
    current(options, |import| {
        if import.staged.is_none() || item != import.item() {
            return bad();
        }
        import.selected = true;
        ok()
    })
}

// A file callback cannot silently replace the user's sequence selection.
pub(super) fn accepts(options: Option<&Sequence>) -> bool {
    CURRENT.with_borrow(|active| {
        let Some(import) = active else { return true };
        let s = import.sequence;
        match options.filter(|o| o.all_in_folderB != 0) {
            None => s.all_in_folderB == 0,
            Some(o) => {
                s.all_in_folderB != 0
                    && o.force_alphabeticalB == s.force_alphabeticalB
                    && o.start_frameL == s.start_frameL
                    && o.end_frameL == s.end_frameL
            }
        }
    })
}

// None outside an import leaves the existing project command path untouched.
pub(super) fn stage(file: Option<&str>) -> Option<Result<Item, ae::A_Err>> {
    CURRENT.with_borrow_mut(|active| {
        let import = active.as_mut()?;
        let Some(path) = file.filter(|_| import.staged.is_none()) else {
            return Some(Err(bad()));
        };
        import.staged = Some(path.into());
        Some(Ok(import.item()))
    })
}

impl Flavor {
    pub fn resolve(&self, request: &FileImport, name: &[u16]) -> Result<PathBuf, String> {
        let callbacks = self.callbacks.ok_or("no import callbacks")?;
        let call = callbacks.import_cb.ok_or("no file import")?;
        if let Some(verify) = callbacks.verify_cb {
            let _doing = crate::crash::doing("FIM verify");
            let mut yes = 0;
            // SAFETY: registered by this loaded module. Name and result live through verification.
            let error = unsafe { verify(name.as_ptr(), callbacks.refcon, &mut yes) };
            if error != 0 || yes == 0 {
                return Err(format!("file not accepted ({error})"));
            }
        }
        if CURRENT.with_borrow(Option::is_some) {
            return Err("nested import".into());
        }
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        let token = NEXT.fetch_add(2, Ordering::Relaxed);
        let (start, end) = request
            .range
            .unwrap_or((ae::AEGP_ANY_FRAME, ae::AEGP_ANY_FRAME));
        CURRENT.set(Some(Import {
            token,
            sequence: Sequence {
                all_in_folderB: request.sequence.is_some().into(),
                force_alphabeticalB: request.sequence.unwrap_or(false).into(),
                start_frameL: start,
                end_frameL: end,
            },
            staged: None,
            selected: false,
        }));
        let _doing = crate::crash::doing("FIM import");
        // SAFETY: the same module owns the function and refcon. For an ordinary
        // import there is no special action or existing destination item.
        let error = unsafe {
            call(
                name.as_ptr(),
                token as Options,
                -1,
                std::ptr::null_mut(),
                callbacks.refcon,
            )
        };
        CURRENT
            .take()
            .filter(|v| error == 0 && v.selected)
            .and_then(|v| v.staged)
            .ok_or_else(|| format!("no imported footage selected ({error})"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::{null, null_mut};

    #[test]
    fn import_slots_reject_stale_options_and_keep_footage_after_refusing_comp() {
        let suite = super::super::register::import_suite(4)
            .unwrap()
            .cast::<ae::AEGP_FIMSuite4>();
        let mut id = 0;
        // SAFETY: this is v4. All output slots are writable and the callback
        // is live throughout the test.
        unsafe {
            let io = &*suite;
            let kinds = io.AEGP_RegisterImportFlavorFileTypes.unwrap();
            let set = io.AEGP_RegisterImportFlavorImportCallbacks.unwrap();
            let ext = ae::AEIO_FileKind {
                ext: ae::AEIO_FileExt {
                    pad: b'.' as _,
                    extension: b"xyz".map(|b| b as _),
                },
            };
            assert_eq!(
                io.AEGP_RegisterImportFlavor.unwrap()(c"Test".as_ptr(), &mut id),
                0
            );
            assert_ne!(kinds(0, 0, null(), 1, &ext), 0);
            assert_ne!(kinds(id, 0, null(), 1, null()), 0);
            let unsupported = ae::PF_Err_INVALID_CALLBACK as i32;
            let classic = ae::AEIO_FileKind {
                mac: ae::PFILE_FileKind {
                    type_: 5,
                    creator: 3,
                },
            };
            assert_eq!(kinds(id, 1, &classic, 0, null()), 0);
            assert_ne!(kinds(id, 257, &classic, 0, null()), 0);
            assert_eq!(kinds(id, 0, null(), 1, &ext), 0);
            let mut calls = ae::AE_FIM_ImportCallbacks {
                refcon: null_mut(),
                verify_cb: None,
                import_cb: Some(select),
            };
            assert_eq!(set(id, 0, &calls), 0);
            calls.refcon = std::ptr::dangling_mut();
            assert_eq!(set(id, 2, &calls), unsupported);
            let flavors = registered(4);
            assert_eq!(flavors[0].format.index, 4);
            assert_eq!(flavors[0].format.kinds, [[5, 3]]);
            let request = FileImport {
                path: "link.xyz".into(),
                sequence: None,
                range: None,
            };
            assert_eq!(
                flavors[0].resolve(&request, &[0]).unwrap(),
                PathBuf::from("still.png")
            );
            assert!(stage(Some("other")).is_none());
            let mut seq: Sequence = std::mem::zeroed();
            assert_ne!(
                io.AEGP_FileSequenceImportOptionsFromFIMImportOptions
                    .unwrap()(LAST.get(), &mut seq),
                0
            );
            assert_ne!(io.AEGP_SetImportedItem.unwrap()(LAST.get(), null_mut()), 0);
        }
    }

    thread_local! {
        static LAST: std::cell::Cell<Options> = const { std::cell::Cell::new(null_mut()) };
    }

    unsafe extern "C" fn select(
        _: *const u16,
        options: Options,
        _: i32,
        _: Item,
        user: ae::AE_FIM_Refcon,
    ) -> i32 {
        if !user.is_null() || !accepts(None) {
            return bad();
        }
        LAST.set(options);
        let Some(Ok(item)) = stage(Some("still.png")) else {
            return bad();
        };
        // SAFETY: these are the matched handles of this import.
        unsafe { set_imported_item(options, item) }
    }
}
