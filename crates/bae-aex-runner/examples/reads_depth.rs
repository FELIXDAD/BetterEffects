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
            if matches!(i.time_scale, 8 | 25600) {
                let code = passes(i, suite, [(*output).width, (*output).height]);
                if code != 0 {
                    basic.ReleaseSuite.unwrap()(name, 1);
                    return code;
                }
            }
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

/// AE 26.2.1: eleven scalar passes, then the two vectors. A reversal
/// swaps the adjacent file frames. The integer ID cannot round-trip via f32.
unsafe fn passes(
    input: &ae::PF_InData,
    suite: &ae::PF_ChannelSuite1,
    [width, height]: [i32; 2],
) -> i32 {
    let effect = input.effect_ref;
    let sequence = input.time_scale == 25600;
    // SAFETY: the suite belongs to the live render. Check each sample's layout
    // and the handle before reading, and release it before the next request.
    unsafe {
        let mut count = 0;
        if suite.PF_GetLayerChannelCount.unwrap()(effect, 0, &mut count) != 0 || count != 13 {
            return 8;
        }
        let float = i32::from_be_bytes(*b"FLT4");
        let long = i32::from_be_bytes(*b"LON4");
        let names = [
            "A",
            "B",
            "G",
            "Motion.X",
            "Motion.Y",
            "Normal.X",
            "Normal.Y",
            "Normal.Z",
            "ObjectID",
            "R",
            "Z",
            "Motion.XY",
            "Normal.XYZ",
        ];
        for index in 0..=13 {
            let mut found = 0;
            let mut reference = std::mem::zeroed();
            let mut desc: ae::PF_ChannelDesc = std::mem::zeroed();
            let status = suite.PF_GetLayerChannelIndexedRefAndDesc.unwrap()(
                effect,
                0,
                index,
                &mut found,
                &mut reference,
                &mut desc,
            );
            if index == 13 {
                if status != 9997 || found != 0 {
                    return 9;
                }
                break;
            }
            let name = std::ffi::CStr::from_ptr(desc.name.as_ptr().cast()).to_bytes();
            let ty = if index == 8 { long } else { float };
            let dim = if index == 11 {
                2
            } else if index == 12 {
                3
            } else {
                1
            };
            let semantic = i32::from_be_bytes(if index == 10 { *b"DPTH" } else { *b"UNKN" });
            if status != 0
                || found != 1
                || name != names[index as usize].as_bytes()
                || desc.dimension != dim
                || desc.channel_type != semantic
                || desc.data_type != ty
            {
                return 10 + index;
            }
            if sequence && !matches!(index, 8 | 10..=12) {
                continue;
            }
            let times = if sequence && index <= 10 {
                &[1024, 0, 2048][..]
            } else {
                std::slice::from_ref(&input.current_time)
            };
            for &time in times {
                let mut chunk: ae::PF_ChannelChunk = std::mem::zeroed();
                let get = suite.PF_CheckoutLayerChannel.unwrap()(
                    effect,
                    &mut reference,
                    time,
                    input.time_step,
                    input.time_scale,
                    ty,
                    &mut chunk,
                );
                if get != 0
                    || chunk.widthL != width
                    || chunk.heightL != height
                    || chunk.dimensionL != dim
                    || chunk.row_bytesL != 4 * width * dim
                    || chunk.data_type != ty
                    || chunk.channel_ref.opaque != reference.opaque
                    || chunk.dataH.is_null()
                    || chunk.dataPV.is_null()
                {
                    return 30 + index;
                }
                for sample in 0..(width * height) as usize {
                    for k in 0..dim as usize {
                        let bits = chunk
                            .dataPV
                            .cast::<u32>()
                            .add(sample * dim as usize + k)
                            .read_unaligned();
                        let expected = match index {
                            0 => 1f32.to_bits(),
                            1 | 7 => 0,
                            2 | 5 => 0.5f32.to_bits(),
                            3 => 2f32.to_bits(),
                            4 => (-1f32).to_bits(),
                            6 => (-0.5f32).to_bits(),
                            9 => 0.25f32.to_bits(),
                            8 => {
                                if time == 1024 {
                                    3200 + sample as u32
                                } else {
                                    16_777_217
                                }
                            }
                            10 => {
                                if time == 1024 {
                                    (55.0 + sample as f32).to_bits()
                                } else {
                                    42.5f32.to_bits()
                                }
                            }
                            11 => [2.0f32, -1.0][k].to_bits(),
                            _ => [0.5f32, -0.5, 0.0][k].to_bits(),
                        };
                        if bits != expected {
                            return 50 + index;
                        }
                    }
                }
                if suite.PF_CheckinLayerChannel.unwrap()(effect, &mut reference, &mut chunk) != 0 {
                    return 70 + index;
                }
            }
        }

        for code in [*b"DPTH", *b"NRML", *b"MTVR", *b"OBID", *b"BAE?"] {
            let mut found = 0;
            let mut reference = std::mem::zeroed();
            let mut desc: ae::PF_ChannelDesc = std::mem::zeroed();
            let status = suite.PF_GetLayerChannelTypedRefAndDesc.unwrap()(
                effect,
                0,
                i32::from_be_bytes(code),
                &mut found,
                &mut reference,
                &mut desc,
            );
            let present = code == *b"DPTH";
            if status != 0
                || found != present as ae::PF_Boolean
                || desc.dimension != i32::from(present)
                || reference.opaque.iter().any(|&v| v != 0) != present
            {
                return 90;
            }
        }
        0
    }
}
