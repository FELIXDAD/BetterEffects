//! File importers registered at startup. Only plain format descriptions leave
//! the runner. A callback can select one staged source on its own thread.
use std::cell::RefCell;
use std::ffi::c_char;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::{bad, fresh, ok};
use crate::aeio::FileImport;
use after_effects_sys as ae;
use bae_aex_host::stay::FileFormat;

type Options = ae::AE_FIM_ImportOptions;
type Item = ae::AEGP_ItemH;
type Sequence = ae::AEGP_FileSequenceImportOptions;

pub(crate) struct Flavor {
    pub format: FileFormat,
    guest: bool,
    callbacks: [Option<ae::AE_FIM_ImportCallbacks>; 2],
}

thread_local! {
    static STARTING: RefCell<Vec<Flavor>> = const { RefCell::new(Vec::new()) };
    static CURRENT: RefCell<Option<Import>> = const { RefCell::new(None) };
}

pub(crate) fn registered(first: usize) -> Vec<Flavor> {
    let mut entries = STARTING.take();
    entries.retain(|f| {
        !f.guest
            && f.format.import_modes != 0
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
                import_modes: 0,
                auxiliary: Vec::new(),
                creates: None,
                movie: None,
                still_input: false,
                flags: [0; 2],
            },
            guest: crate::general::starting_guest(),
            callbacks: [None; 2],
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
    // AE 26.2.1 rejected 1 with A_Err_PARAMETER and accepted 2 for
    // the default import. Keep 4 independent of that route.
    let slot = match flag {
        2 => 0,
        4 => 1,
        _ => return bad(),
    };
    update(id, |f| {
        f.callbacks[slot] = Some(*calls);
        f.format.import_modes |= 1 << slot;
        ok()
    })
}

struct Import {
    token: usize,
    sequence: Sequence,
    staged: Option<PathBuf>,
    project: bool,
    selected: Option<u32>,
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
        if import.project {
            let Some((id, _)) = super::script::item_of(item) else {
                return bad();
            };
            import.selected = Some(id);
            return ok();
        }
        if import.staged.is_none() || item != import.item() {
            return bad();
        }
        import.selected = Some(0);
        ok()
    })
}

// A file callback cannot silently replace the user's sequence selection.
pub(super) fn accepts(options: Option<&Sequence>) -> bool {
    CURRENT.with_borrow(|active| {
        let Some(import) = active else { return true };
        if import.project {
            return true;
        }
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
        let import = active.as_mut().filter(|v| !v.project)?;
        let Some(path) = file.filter(|_| import.staged.is_none()) else {
            return Some(Err(bad()));
        };
        import.staged = Some(path.into());
        Some(Ok(import.item()))
    })
}

impl Flavor {
    pub fn resolve(&self, request: &FileImport, name: &[u16]) -> Result<PathBuf, String> {
        self.invoke(request, name, None)?
            .staged
            .ok_or_else(|| "no file selected".into())
    }

    pub fn project(&self, request: &FileImport, name: &[u16], comp: bool) -> Result<u32, String> {
        self.invoke(request, name, Some(comp))?
            .selected
            .ok_or_else(|| "no project item selected".into())
    }

    fn invoke(
        &self,
        request: &FileImport,
        name: &[u16],
        project: Option<bool>,
    ) -> Result<Import, String> {
        let callbacks =
            self.callbacks[usize::from(project == Some(true))].ok_or("no import callbacks")?;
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
        // AEGP_FileSequenceImportOptions uses signed 32-bit file numbers.
        // Leave an unrepresentable bound open here. The decoder applies the
        // original 64-bit bounds to the selected sequence, never a wrapped one.
        let bound = |v| i32::try_from(v).unwrap_or(ae::AEGP_ANY_FRAME);
        let (start, end) = request
            .range
            .filter(|_| request.sequence.is_some())
            .map(|(a, b)| (bound(a), bound(b)))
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
            project: project.is_some(),
            selected: None,
        }));
        let _doing = crate::crash::doing("FIM import");
        let destination = super::script::item_handle(super::items::ROOT);
        // SAFETY: the same module owns the function and refcon. For an
        // ordinary import the destination is the live project root folder.
        let error = unsafe {
            call(
                name.as_ptr(),
                token as Options,
                -1,
                destination,
                callbacks.refcon,
            )
        };
        CURRENT
            .take()
            .filter(|v| error == 0 && v.selected.is_some())
            .ok_or_else(|| format!("no imported item selected ({error})"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::{null, null_mut};

    #[test]
    fn import_slots_reject_stale_options_and_keep_distinct_comp_callbacks() {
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
            // AE 26.2.1 rejected a zero flag before registration (68 :: 68).
            // Its dialog is not a recorded numerical callback return value.
            assert_ne!(set(id, 0, &calls), 0);
            assert_eq!(set(id, 1, &calls), 3);
            assert_ne!(set(id, 3, &calls), 0);
            assert_ne!(set(id, 6, &calls), 0);
            // registered() consumes the startup table. Inspect it in place
            // so the valid follow-up addresses the same flavor.
            STARTING.with_borrow(|entries| {
                let f = &entries[(id - 1) as usize];
                assert_eq!(f.format.import_modes, 0);
                assert!(f.callbacks.iter().all(Option::is_none));
            });
            assert_eq!(set(id, 2, &calls), 0);
            calls.refcon = std::ptr::dangling_mut();
            assert_eq!(set(id, 4, &calls), 0);
            let flavors = registered(4);
            assert_eq!(flavors[0].format.import_modes, 3);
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
            assert_eq!(flavors[0].project(&request, &[0], true).unwrap(), 25);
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
        action: i32,
        destination: Item,
        user: ae::AE_FIM_Refcon,
    ) -> i32 {
        if action != -1
            || destination != super::super::script::item_handle(super::super::items::ROOT)
        {
            return bad();
        }
        if !user.is_null() {
            LAST.set(options);
            let item = super::super::script::item_handle(25);
            // SAFETY: this is a project item, not an ordinary staged source.
            return unsafe { set_imported_item(options, item) };
        }
        if !accepts(None) {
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
