//! A preview effect which waits for cancellation on its first frame, then copies input.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use after_effects_sys as ae;

/// # Safety
/// The host's pointers for their respective commands.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EffectMain(
    cmd: ae::PF_Cmd,
    input: *mut ae::PF_InData,
    out: *mut ae::PF_OutData,
    params: ae::PF_ParamList,
    output: *mut ae::PF_LayerDef,
    _: *mut c_void,
) -> ae::PF_Err {
    static FIRST: AtomicBool = AtomicBool::new(true);
    static CLEANED: AtomicBool = AtomicBool::new(false);
    // SAFETY: the render command keeps both worlds and the effect reference alive
    // through the join. The worker only polls the host's interrupt callback.
    unsafe {
        if cmd as i64 == ae::PF_Cmd_PARAMS_SETUP as i64 {
            (*out).num_params = 1;
        }
        if cmd as i64 != ae::PF_Cmd_RENDER as i64 {
            return 0;
        }
        let i = &*input;
        let abort = i.inter.abort.unwrap();
        if FIRST.swap(false, Ordering::Relaxed) {
            let utils = &*i.utils;
            let scratch = utils.host_new_handle.unwrap()(4);
            if scratch.is_null() {
                return ae::PF_Err_OUT_OF_MEMORY as _;
            }
            let effect = i.effect_ref as usize;
            let polled = std::thread::spawn(move || {
                let start = Instant::now();
                loop {
                    let err = abort(effect as ae::PF_ProgPtr);
                    if err != 0 || start.elapsed() >= Duration::from_secs(2) {
                        return err;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            })
            .join()
            .unwrap();
            // A cancellation must still allow the plug-in to finish its work
            // with host resources before returning from the frame.
            let bytes = utils.host_lock_handle.unwrap()(scratch).cast::<u8>();
            if !bytes.is_null() {
                bytes.write(1);
                utils.host_unlock_handle.unwrap()(scratch);
            }
            utils.host_dispose_handle.unwrap()(scratch);
            if bytes.is_null() || polled != abort(i.effect_ref) {
                return ae::PF_Err_INTERNAL_STRUCT_DAMAGED as _;
            }
            CLEANED.store(polled == ae::PF_Interrupt_CANCEL as _, Ordering::Release);
            return polled;
        }
        if !CLEANED.load(Ordering::Acquire) {
            return ae::PF_Err_INTERNAL_STRUCT_DAMAGED as _;
        }
        let err = abort(i.effect_ref);
        if err != 0 {
            return err;
        }
        let none = std::ptr::null_mut();
        (*i.utils).copy.unwrap()(i.effect_ref, &mut (**params).u.ld, output, none, none)
    }
}
