//! Entry point for the source interpretation and item sound probes.
use after_effects_sys as ae;

/// # Safety
/// Called by the host with the structures for each command.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EffectMain(
    cmd: ae::PF_Cmd,
    input: *mut ae::PF_InData,
    output: *mut ae::PF_OutData,
    _: ae::PF_ParamList,
    dst: *mut ae::PF_LayerDef,
    _: *mut std::ffi::c_void,
) -> ae::PF_Err {
    // SAFETY: a conventional 8-bit effect writing only active row pixels.
    unsafe {
        match cmd as u32 {
            c if c == ae::PF_Cmd_GLOBAL_SETUP as u32 => (*output).my_version = 1 << 19,
            c if c == ae::PF_Cmd_PARAMS_SETUP as u32 => (*output).num_params = 1,
            c if c == ae::PF_Cmd_RENDER as u32 => {
                let pixel = super::probe(&*input).unwrap_or([255, 0, 0, 255]);
                let dst = &mut *dst;
                for y in 0..dst.height as isize {
                    let row = dst
                        .data
                        .cast::<u8>()
                        .offset(y * dst.rowbytes as isize)
                        .cast::<[u8; 4]>();
                    std::slice::from_raw_parts_mut(row, dst.width as usize).fill(pixel);
                }
            }
            _ => {}
        }
    }
    0
}

macro_rules! with_suite {
    ($basic:expr, $suite:ty, $key:expr, $ver:expr, $name:ident, $body:expr) => {{
        let key = $key.as_ptr().cast();
        let mut at = std::ptr::null();
        if ($basic).AcquireSuite?(key, $ver as _, &mut at) != 0 || at.is_null() {
            return None;
        }
        let $name = &*at.cast::<$suite>();
        let result = (|| $body)();
        ($basic).ReleaseSuite?(key, $ver as _);
        result
    }};
}

pub(super) use with_suite;
