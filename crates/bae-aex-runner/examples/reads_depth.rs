//! A test effect that copies the depth pass into an 8-bit grey image.
#![allow(clippy::unnecessary_cast)]
use after_effects_sys as ae;
use std::ffi::{c_char, c_void};

/// # Safety
/// Called by an AE host.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PluginDataEntryFunction2(
    to: ae::PF_PluginDataPtr,
    has_effect: ae::PF_PluginDataCB2,
    _suites: *mut ae::SPBasicSuite,
    _host: *const c_char,
    _version: *const c_char,
) -> ae::PF_Err {
    let has_effect = has_effect.expect("a host has it");
    // SAFETY: the host's callback, with texts that stay.
    let err = unsafe {
        has_effect(
            to,
            c"Reads Depth".as_ptr().cast(),
            c"BAE Reads Depth".as_ptr().cast(),
            c"BAE".as_ptr().cast(),
            c"EffectMain".as_ptr().cast(),
            i32::from_be_bytes(*b"eFKT") as ae::A_long,
            13,
            28,
            0,
            c"".as_ptr().cast(),
        )
    };
    err as ae::PF_Err
}

/// # Safety
/// The host supplies command inputs and a writable ARGB8 output for RENDER.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EffectMain(
    cmd: ae::PF_Cmd,
    input: *mut ae::PF_InData,
    out: *mut ae::PF_OutData,
    _: ae::PF_ParamList,
    output: *mut ae::PF_LayerDef,
    _: *mut c_void,
) -> ae::PF_Err {
    // SAFETY: all inputs are borrowed just for this command. Channel samples
    // are read only before returning the checkout to the host.
    unsafe {
        if cmd as u32 == ae::PF_Cmd_GLOBAL_SETUP as u32 {
            (*out).my_version = 1 << 19;
            (*out).out_flags = ae::PF_OutFlag_NON_PARAM_VARY as _;
        } else if cmd as u32 == ae::PF_Cmd_PARAMS_SETUP as u32 {
            (*out).num_params = 1;
        } else if cmd as u32 == ae::PF_Cmd_RENDER as u32 {
            let i = &*input;
            let basic = &*i.pica_basicP;
            let name = ae::kPFChannelSuite1.as_ptr().cast();
            let mut p = std::ptr::null();
            if basic.AcquireSuite.unwrap()(name, 1, &mut p) != 0 || p.is_null() {
                return 1;
            }
            let suite = &*p.cast::<ae::PF_ChannelSuite1>();
            let depth = i32::from_be_bytes(*b"DPTH");
            let float = i32::from_be_bytes(*b"FLT4");
            let mut found = 0;
            let mut reference = std::mem::zeroed();
            let mut desc: ae::PF_ChannelDesc = std::mem::zeroed();
            let mut chunk: ae::PF_ChannelChunk = std::mem::zeroed();
            let lookup = suite.PF_GetLayerChannelTypedRefAndDesc.unwrap()(
                i.effect_ref,
                0,
                depth,
                &mut found,
                &mut reference,
                &mut desc,
            );
            if lookup != 0
                || found == 0
                || desc.channel_type != depth
                || desc.data_type != float
                || desc.dimension != 1
            {
                basic.ReleaseSuite.unwrap()(name, 1);
                return 2;
            }
            if suite.PF_CheckoutLayerChannel.unwrap()(
                i.effect_ref,
                &mut reference,
                i.current_time,
                i.time_step,
                i.time_scale,
                float,
                &mut chunk,
            ) != 0
            {
                basic.ReleaseSuite.unwrap()(name, 1);
                return 3;
            }
            let image = &mut *output;
            let valid = chunk.widthL == image.width
                && chunk.heightL == image.height
                && chunk.row_bytesL == 4 * image.width
                && chunk.channel_ref.opaque == reference.opaque
                && !chunk.dataH.is_null()
                && !chunk.dataPV.is_null();
            if valid {
                for y in 0..image.height as usize {
                    let row = image.data.cast::<u8>().add(y * image.rowbytes as usize);
                    let src = chunk.dataPV.cast::<u8>().add(y * chunk.row_bytesL as usize);
                    for x in 0..image.width as usize {
                        let value = src.add(x * 4).cast::<f32>().read_unaligned() as u8;
                        row.add(x * 4)
                            .cast::<[u8; 4]>()
                            .write([255, value, value, value]);
                    }
                }
            }
            let rc =
                suite.PF_CheckinLayerChannel.unwrap()(i.effect_ref, &mut reference, &mut chunk);
            basic.ReleaseSuite.unwrap()(name, 1);
            if !valid || rc != 0 {
                return 4;
            }
        }
        0
    }
}
