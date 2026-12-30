//! Report which of the input and another layer have unavailable channels.
//! The first two bytes of the frame report one answer each.

use std::ffi::c_void;
use std::mem::zeroed;
use std::ptr;

use after_effects_sys as ae;

/// # Safety
/// Called only with the host's pointers for the command.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EffectMain(
    cmd: ae::PF_Cmd,
    input: *mut ae::PF_InData,
    out: *mut ae::PF_OutData,
    _: ae::PF_ParamList,
    output: *mut ae::PF_LayerDef,
    _: *mut c_void,
) -> ae::PF_Err {
    // SAFETY: the command gives the output world and the basic suite, which
    // provides the channel table until released. All out values are local.
    unsafe {
        if cmd as i64 == ae::PF_Cmd_GLOBAL_SETUP as i64 {
            (*out).my_version = 1 << 19;
        }
        if cmd as i64 == ae::PF_Cmd_PARAMS_SETUP as i64 {
            let i = &*input;
            let mut layer: ae::PF_ParamDef = zeroed();
            layer.uu.id = 1;
            layer.param_type = ae::PF_Param_LAYER as _;
            layer.name_do_not_use_directly[0] = b'L' as _;
            (*out).num_params = 2;
            return i.inter.add_param.unwrap()(i.effect_ref, -1, &mut layer);
        }
        if cmd as i64 != ae::PF_Cmd_RENDER as i64 {
            return 0;
        }
        let i = &*input;
        let basic = &*i.pica_basicP;
        let name = ae::kPFChannelSuite1.as_ptr().cast();
        let mut table = ptr::null();
        if basic.AcquireSuite.unwrap()(name, 1, &mut table) != 0 {
            return 1;
        }
        let channels = &*table.cast::<ae::PF_ChannelSuite1>();
        let effect = i.effect_ref;
        let pixels = (*output).data.cast::<u8>();
        for p in 0..=1 {
            let (mut n, mut by_index, mut by_type) = (-1, 7, 7);
            let (mut reference, mut desc) = (zeroed(), zeroed());
            let count = channels.PF_GetLayerChannelCount.unwrap()(effect, p, &mut n);
            let index = channels.PF_GetLayerChannelIndexedRefAndDesc.unwrap()(
                effect,
                p,
                0,
                &mut by_index,
                &mut reference,
                &mut desc,
            );
            let typed = channels.PF_GetLayerChannelTypedRefAndDesc.unwrap()(
                effect,
                p,
                i32::from_be_bytes(*b"BAE?"),
                &mut by_type,
                &mut reference,
                &mut desc,
            );
            let valid = n == 0 && by_index == 0 && by_type == 0 && typed == count;
            *pixels.add(p as usize) = match count {
                0 if valid && index == 9985 => 0,
                e if valid && index == e && e as i64 == ae::PF_Err_INVALID_CALLBACK as i64 => 1,
                _ => 2,
            };
        }
        basic.ReleaseSuite.unwrap()(name, 1);
    }
    0
}
