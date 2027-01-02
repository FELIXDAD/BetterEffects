//! An import descriptor selects the sibling image with the same stem.
use super::*;

const FIM: &str = "AEGP File Import Manager Suite";
static OWNER: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

fn observed(name: &str, stage: &str, rc: i32) -> i32 {
    log::note(FIM, name, stage, rc, "");
    rc
}

unsafe fn manager<'a>(basic: &'a ae::SPBasicSuite) -> Option<Suite<'a, ae::AEGP_FIMSuite4>> {
    // SAFETY: this name and version designate the fourth import suite.
    unsafe { acquire(basic, c"AEGP File Import Manager Suite", 4) }
}

/// # Safety
/// The host keeps the basic suite and the plug-in live through import.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ImportMain(
    basic: *mut ae::SPBasicSuite,
    _: i32,
    _: i32,
    id: i32,
    _: *mut ae::AEGP_GlobalRefcon,
) -> i32 {
    // SAFETY: registration takes copies of both the extension and the callbacks.
    unsafe {
        let Some(s) = manager(&*basic) else {
            return BAD;
        };
        OWNER.store(id, Ordering::Release);
        let mut flavor = 0;
        let kind = ae::AEIO_FileKind {
            ext: ae::AEIO_FileExt {
                pad: b'.' as _,
                extension: b"b3i".map(|b| b as _),
            },
        };
        let legacy = [*b"B3L1", *b"B3L2"].map(|v| ae::AEIO_FileKind {
            mac: ae::PFILE_FileKind {
                type_: i32::from_be_bytes(v),
                creator: i32::from_be_bytes(*b"BAET"),
            },
        });
        let calls = ae::AE_FIM_ImportCallbacks {
            refcon: basic.cast(),
            verify_cb: Some(verify_import),
            import_cb: Some(import),
        };
        let io = s.table;
        if observed(
            "AEGP_RegisterImportFlavor",
            "startup",
            io.AEGP_RegisterImportFlavor.unwrap()(c"BAE Link".as_ptr(), &mut flavor),
        ) != 0
            || flavor <= 0
            || observed(
                "AEGP_RegisterImportFlavorFileTypes",
                "startup",
                io.AEGP_RegisterImportFlavorFileTypes.unwrap()(
                    flavor,
                    2,
                    legacy.as_ptr(),
                    1,
                    &kind,
                ),
            ) != 0
        {
            return BAD;
        }
        // A stand-alone trial of bit 2 must not repeat the rejected
        // AE registration. In BAE compare the recorded code as well.
        let alternate = !log::is_bae()
            || log::folder()
                .as_ref()
                .is_some_and(|p| p.join("measure-import-two").exists());
        let set = io.AEGP_RegisterImportFlavorImportCallbacks.unwrap();
        if !alternate
            && observed(
                "AEGP_RegisterImportFlavorImportCallbacks",
                "single bit 1",
                set(flavor, 1, &calls),
            ) != 3
        {
            return BAD;
        }
        let code = observed(
            "AEGP_RegisterImportFlavorImportCallbacks",
            "single bit 2",
            set(flavor, 2, &calls),
        );
        if code != 0 {
            return code;
        }
        if !alternate {
            let comp = ae::AE_FIM_ImportCallbacks {
                import_cb: Some(comp_import),
                ..calls
            };
            if observed(
                "AEGP_RegisterImportFlavorImportCallbacks",
                "composition",
                set(flavor, 4, &comp),
            ) != 0
            {
                return BAD;
            }
        }
        register(basic, id, Probe::Still)
    }
}

unsafe extern "C" fn comp_import(
    path: *const u16,
    options: ae::AE_FIM_ImportOptions,
    action: i32,
    item: ae::AEGP_ItemH,
    context: ae::AE_FIM_Refcon,
) -> i32 {
    // SAFETY: this is the live basic suite registered at startup, and all
    // output slots belong to this callback.
    unsafe {
        let basic = &*context.cast::<ae::SPBasicSuite>();
        let Some(s) = manager(basic) else { return BAD };
        let Some(comps) = acquire::<ae::AEGP_CompSuite11>(basic, c"AEGP Comp Suite", 25) else {
            return BAD;
        };
        let name: Vec<u16> = "Imported Link".encode_utf16().chain([0]).collect();
        let aspect = ae::A_Ratio { num: 1, den: 1 };
        let rate = ae::A_Ratio { num: 24, den: 1 };
        let duration = ae::A_Time {
            value: 3,
            scale: 24,
        };
        let (mut made, mut selected) = (null_mut(), null_mut());
        if action != -1
            || item.is_null()
            || comps.table.AEGP_CreateComp.unwrap()(
                item,
                name.as_ptr(),
                65,
                33,
                &aspect,
                &duration,
                &rate,
                &mut made,
            ) != 0
            || comps.table.AEGP_GetItemFromComp.unwrap()(made, &mut selected) != 0
            || selected.is_null()
            || observed(
                "AEGP_SetImportedItem",
                "composition",
                s.table.AEGP_SetImportedItem.unwrap()(options, selected),
            ) != 0
            || read(path).is_some_and(|b| b[4] == b'!')
        {
            return BAD;
        }
        0
    }
}

unsafe extern "C" fn verify_import(path: *const u16, _: ae::AE_FIM_Refcon, yes: *mut u8) -> i32 {
    // SAFETY: the name and the result are supplied by the host.
    unsafe {
        *yes = u8::from(read(path).is_some());
    }
    0
}

unsafe extern "C" fn import(
    path: *const u16,
    options: ae::AE_FIM_ImportOptions,
    action: i32,
    item: ae::AEGP_ItemH,
    context: ae::AE_FIM_Refcon,
) -> i32 {
    // SAFETY: the context is the basic suite passed at startup. The name
    // and the options are borrowed for this callback only.
    unsafe {
        let basic = &*context.cast::<ae::SPBasicSuite>();
        let Some(s) = manager(basic) else { return BAD };
        let Some(f) = acquire::<ae::AEGP_FootageSuite5>(basic, c"AEGP Footage Suite", 11) else {
            return BAD;
        };
        let mut seq: ae::AEGP_FileSequenceImportOptions = std::mem::zeroed();
        let get = s
            .table
            .AEGP_FileSequenceImportOptionsFromFIMImportOptions
            .unwrap();
        let select = s.table.AEGP_SetImportedItem.unwrap();
        let any = ae::AEGP_ANY_FRAME;
        let expected = match read(path).map(|b| b[4]) {
            Some(b'w') => (1, 0, any, any),
            Some(b'a') => (1, 1, any, any),
            Some(b's') => (0, 0, any, any),
            Some(b'e') => (1, 0, i32::MAX, any),
            _ => (1, 0, 2, 3),
        };
        // The negative cases deliberately use invalid handles. They
        // belong only to the isolated compatibility test process.
        if log::is_bae() && get(null_mut(), &mut seq) == 0 {
            return BAD;
        }
        let code = get(options, &mut seq);
        let sequence = (
            seq.all_in_folderB,
            seq.force_alphabeticalB,
            seq.start_frameL,
            seq.end_frameL,
        );
        log::note(
            FIM,
            "AEGP_FileSequenceImportOptionsFromFIMImportOptions",
            "import",
            code,
            &format!("action={action} new={} range={sequence:?}", item.is_null()),
        );
        if code != 0
            || item.is_null()
            || (log::is_bae()
                && (action != -1 || sequence != expected || select(options, null_mut()) == 0))
        {
            return BAD;
        }
        let Some(items) = acquire::<ae::AEGP_ItemSuite9>(
            basic,
            c"AEGP Item Suite",
            ae::kAEGPItemSuiteVersion9 as _,
        ) else {
            return BAD;
        };
        let mut kind = -1;
        let rc = items.table.AEGP_GetItemType.unwrap()(item, &mut kind);
        let folder = kind == ae::AEGP_ItemType_FOLDER as ae::AEGP_ItemType;
        log::note(
            FIM,
            "destination",
            "import",
            rc,
            &format!("folder={folder}"),
        );
        if rc != 0 || !folder {
            return BAD;
        }
        let Some(len) = (4..32768).find(|&n| *path.add(n) == 0) else {
            return BAD;
        };
        let mut target = std::slice::from_raw_parts(path, len - 3).to_vec();
        target.extend("b3s".encode_utf16().chain([0]));
        let mut kept = null_mut();
        let mut added = null_mut();
        let new = f.table.AEGP_NewFootage.unwrap();
        let add = f.table.AEGP_AddFootageToProject.unwrap();
        let owner = OWNER.load(Ordering::Acquire);
        if new(
            owner,
            target.as_ptr(),
            null(),
            &seq,
            0,
            null_mut(),
            &mut kept,
        ) != 0
            || add(kept, item, &mut added) != 0
            || added.is_null()
            || (log::is_bae() && select(null_mut(), added) == 0)
            || observed("AEGP_SetImportedItem", "footage", select(options, added)) != 0
        {
            return BAD;
        }
        if read(path).is_some_and(|b| b[4] == b'!') {
            return BAD;
        }
    }
    0
}
