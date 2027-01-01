//! Test effect for export_facts. Ask for the layer's Shy switch during planning
//! and drawing. Only turn the red input green, blue or cyan when it is on.
#![allow(clippy::unnecessary_cast)]

use after_effects_sys as ae;
use std::ffi::c_void;
use std::sync::Mutex;
use std::time::Instant;

static FIRST: Mutex<Option<Instant>> = Mutex::new(None);

/// # Safety
/// Called only in the frame commands of the test host.
unsafe fn shy(i: &ae::PF_InData) -> bool {
    // SAFETY: BAE supplies both suites for these versions and command.
    unsafe {
        let basic = &*i.pica_basicP;
        let get = basic.AcquireSuite.unwrap();
        let release = basic.ReleaseSuite.unwrap();
        let pf = ae::kAEGPPFInterfaceSuite.as_ptr().cast();
        let layers = ae::kAEGPLayerSuite.as_ptr().cast();
        let v = ae::kAEGPLayerSuiteVersion9 as i32;
        let (mut p, mut l) = (std::ptr::null(), std::ptr::null());
        if get(pf, 1, &mut p) != 0 {
            return false;
        }
        if get(layers, v, &mut l) != 0 {
            release(pf, 1);
            return false;
        }
        let own = &*p.cast::<ae::AEGP_PFInterfaceSuite1>();
        let suite = &*l.cast::<ae::AEGP_LayerSuite9>();
        let (mut layer, mut flags) = (std::ptr::null_mut(), 0);
        let set = own.AEGP_GetEffectLayer.unwrap()(i.effect_ref, &mut layer) == 0
            && suite.AEGP_GetLayerFlags.unwrap()(layer, &mut flags) == 0
            && flags as u32 & ae::AEGP_LayerFlag_SHY as u32 != 0;
        release(layers, v);
        release(pf, 1);
        set
    }
}

/// # Safety
/// BAE passes valid command data and a writable 8-bit output in RENDER.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EffectMain(
    cmd: ae::PF_Cmd,
    input: *mut ae::PF_InData,
    out: *mut ae::PF_OutData,
    _: ae::PF_ParamList,
    output: *mut ae::PF_LayerDef,
    _: *mut c_void,
) -> ae::PF_Err {
    // SAFETY: the host's data is valid for this command. Every row has width ARGB pixels.
    unsafe {
        match cmd as u32 {
            c if c == ae::PF_Cmd_GLOBAL_SETUP as u32 => {
                (*out).my_version = 1 << 19;
                (*out).out_flags =
                    (ae::PF_OutFlag_I_EXPAND_BUFFER | ae::PF_OutFlag_NON_PARAM_VARY) as _;
                (*out).out_flags2 = ae::PF_OutFlag2_I_USE_3D_CAMERA as _;
            }
            c if c == ae::PF_Cmd_PARAMS_SETUP as u32 => (*out).num_params = 1,
            c if c == ae::PF_Cmd_FRAME_SETUP as u32 => {
                let mut first = FIRST.lock().unwrap();
                if !shy(&*input) {
                    first.get_or_insert_with(Instant::now);
                } else if let Some(at) = first.take()
                    && let Some(path) = std::env::var_os("BAE_TEST_REPLAN")
                {
                    let _ = std::fs::write(path, at.elapsed().as_nanos().to_string());
                }
            }
            c if c == ae::PF_Cmd_RENDER as u32 => {
                let i = &*input;
                if !shy(i) {
                    return 1;
                }
                let index = i.current_time / i.time_step.max(1);
                let pixel: [u8; 4] = match index {
                    0 => [255, 0, 255, 0],
                    1 => [255, 0, 0, 255],
                    _ => [255, 0, 255, 255],
                };
                let o = &mut *output;
                for y in 0..o.height as isize {
                    let row = o
                        .data
                        .cast::<[u8; 4]>()
                        .byte_offset(y * o.rowbytes as isize);
                    std::slice::from_raw_parts_mut(row, o.width as usize).fill(pixel);
                }
            }
            _ => {}
        }
    }
    0
}
