//! An effect built for a longer handle suite. It can still draw when
//! the extension is unavailable. For BAE's padded tables only.
#![allow(clippy::unnecessary_cast)]
use after_effects_sys as ae;
use std::ffi::c_void;
use std::ptr;

#[repr(C)]
struct Longer<T> {
    prefix: T,
    reserved: [Option<unsafe extern "C" fn() -> ae::PF_Err>; 7],
    next: Option<unsafe extern "C" fn() -> ae::PF_Err>,
}

/// # Safety
/// Run only with BAE's test host. The extra slot is part of the test ABI.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EffectMain(
    cmd: ae::PF_Cmd,
    input: *mut ae::PF_InData,
    out: *mut ae::PF_OutData,
    params: ae::PF_ParamList,
    output: *mut ae::PF_LayerDef,
    _: *mut c_void,
) -> ae::PF_Err {
    // SAFETY: BAE provides the additional slot after each prefix and
    // the layer pointers during RENDER. Release the suite before returning.
    unsafe {
        let i = &*input;
        if cmd as u32 == ae::PF_Cmd_GLOBAL_SETUP as u32 {
            (*out).my_version = 1 << 19;
        } else if cmd as u32 == ae::PF_Cmd_PARAMS_SETUP as u32 {
            let basic = &*i.pica_basicP;
            let name = ae::kPFHandleSuite.as_ptr().cast();
            let version = ae::kPFHandleSuiteVersion1 as i32;
            let mut table = ptr::null();
            let err = basic.AcquireSuite.unwrap()(name, version, &mut table);
            if err != 0 || table.is_null() {
                return 1;
            }
            let handles = &*table.cast::<Longer<ae::PF_HandleSuite1>>();
            if handles.next.is_none() {
                basic.ReleaseSuite.unwrap()(name, version);
                return 1;
            }
            let utils = &*i.utils.cast::<Longer<ae::_PF_UtilCallbacks>>();
            let basic = &*i.pica_basicP.cast::<Longer<ae::SPBasicSuite>>();
            let missing = Some(ae::PF_Err_INVALID_CALLBACK as ae::PF_Err);
            let accepted = [handles.next, handles.next, utils.next, basic.next]
                .into_iter()
                .all(|f| f.map(|call| call()) == missing);
            basic.prefix.ReleaseSuite.unwrap()(name, version);
            if !accepted {
                return 1;
            }
            (*out).num_params = 1;
        } else if cmd as u32 == ae::PF_Cmd_RENDER as u32 {
            let none = ptr::null_mut();
            return (*i.utils).copy.unwrap()(
                i.effect_ref,
                &mut (**params).u.ld,
                output,
                none,
                none,
            );
        }
    }
    0
}
