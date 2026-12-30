//! BAE's registration test effect. Advertise a renderer and tracker through
//! the runner's register suite. The test only installs it in its own folder.

use std::ffi::c_void;
use std::ptr;

use after_effects_sys as ae;

unsafe extern "C" fn render(
    _: *const ae::PR_InData,
    _: ae::PR_GlobalContextH,
    _: ae::PR_InstanceContextH,
    _: ae::PR_RenderContextH,
    _: ae::PR_GlobalDataH,
    _: ae::PR_InstanceDataH,
    _: ae::PR_RenderDataH,
) -> ae::A_Err {
    ae::PF_Err_INVALID_CALLBACK as _
}

unsafe extern "C" fn track(_: ae::PT_TrackingContextPtr) -> ae::A_Err {
    ae::PF_Err_INVALID_CALLBACK as _
}

unsafe extern "C" fn import(
    _: *const ae::A_UTF16Char,
    _: ae::AE_FIM_ImportOptions,
    _: ae::AE_FIM_SpecialAction,
    _: ae::AEGP_ItemH,
    _: ae::AE_FIM_Refcon,
) -> ae::A_Err {
    ae::PF_Err_INVALID_CALLBACK as _
}

/// # Safety
/// The host's pointers for their respective commands.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EffectMain(
    cmd: ae::PF_Cmd,
    input: *mut ae::PF_InData,
    out: *mut ae::PF_OutData,
    _: ae::PF_ParamList,
    _: *mut ae::PF_LayerDef,
    _: *mut c_void,
) -> ae::PF_Err {
    // SAFETY: the basic suite and the published tables, held until released.
    unsafe {
        if cmd as i64 == ae::PF_Cmd_PARAMS_SETUP as i64 {
            (*out).num_params = 1;
        }
        if cmd as i64 != ae::PF_Cmd_GLOBAL_SETUP as i64 {
            return 0;
        }
        (*out).my_version = 1 << 19;
        let basic = &*(*input).pica_basicP;
        let mut table = ptr::null();
        let acquire = basic.AcquireSuite.unwrap();
        let release = basic.ReleaseSuite.unwrap();
        let utility = ae::kAEGPUtilitySuite.as_ptr().cast();
        if acquire(utility, 13, &mut table) != 0 {
            return 1;
        }
        let u = &*table.cast::<ae::AEGP_UtilitySuite6>();
        let name = c"Test Registration".as_ptr();
        let mut id = 0;
        let result = u.AEGP_RegisterWithAEGP.unwrap()(ptr::null_mut(), name, &mut id);
        release(utility, 13);
        if result != 0 {
            return result;
        }
        let suite = ae::kAEGPRegisterSuite.as_ptr().cast();
        if acquire(suite, 6, &mut table) != 0 {
            return 1;
        }
        let s = &*table.cast::<ae::AEGP_RegisterSuite5>();
        let mut renderer: ae::PR_ArtisanEntryPoints = std::mem::zeroed();
        renderer.render_func = Some(render);
        let mut tracker: ae::PT_TrackerEntryPoints = std::mem::zeroed();
        tracker.track_func = Some(track);
        let v = ae::A_Version {
            majorS: 1,
            minorS: 0,
        };
        macro_rules! register {
            ($f:ident, $entries:expr) => {{
                let f = s.$f.unwrap();
                let bad = f(v, v, id, ptr::null_mut(), name, name, ptr::null_mut());
                let answer = f(v, v, id, ptr::null_mut(), name, name, $entries);
                eprintln!("answer {} {bad} {answer}", stringify!($f));
            }};
        }
        register!(AEGP_RegisterArtisan, &mut renderer);
        register!(AEGP_RegisterInteractiveArtisan, &mut renderer);
        register!(AEGP_RegisterTracker, &tracker);
        release(suite, 6);

        let suite = ae::kAEGPFIMSuite.as_ptr().cast();
        if acquire(suite, 4, &mut table) != 0 {
            return 1;
        }
        let s = &*table.cast::<ae::AEGP_FIMSuite4>();
        let register = s.AEGP_RegisterImportFlavor.unwrap();
        let (mut first, mut other) = (-1, -1);
        let a = register(c"Test Files".as_ptr(), &mut first);
        let b = register(c"More Files".as_ptr(), &mut other);
        let distinct = first > 0 && other > 0 && first != other;
        eprintln!("answer AEGP_RegisterImportFlavor {a} {b} {distinct}");
        let ext = ae::AEIO_FileKind {
            ext: ae::AEIO_FileExt {
                pad: 0,
                extension: (*b"bae").map(|c| c as _),
            },
        };
        let types = s.AEGP_RegisterImportFlavorFileTypes.unwrap();
        let bad = types(-1, 0, ptr::null(), 1, &ext);
        let valid = types(first, 0, ptr::null(), 1, &ext);
        eprintln!("answer AEGP_RegisterImportFlavorFileTypes {bad} {valid}");
        let missing = types(other, 0, ptr::null(), 1, ptr::null());
        eprintln!("missing extension {missing}");
        let table = ae::AE_FIM_ImportCallbacks {
            refcon: ptr::null_mut(),
            import_cb: Some(import),
            verify_cb: None,
        };
        let callbacks = s.AEGP_RegisterImportFlavorImportCallbacks.unwrap();
        let bad = callbacks(first, 0, ptr::null());
        let valid = callbacks(first, 0, &table);
        eprintln!("answer AEGP_RegisterImportFlavorImportCallbacks {bad} {valid}");
        release(suite, 4);
    }
    0
}
