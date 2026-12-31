//! A single handle over the centre of the composition for a window test.
#![allow(clippy::unnecessary_cast)]

use std::ffi::{c_char, c_void};

use after_effects_sys as ae;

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
            c"Touch Input".as_ptr().cast(),
            c"BAE Touch Input".as_ptr().cast(),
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
/// The host's.
unsafe fn draw(i: &ae::PF_InData, e: &ae::PF_EventExtra) {
    // SAFETY: suites as they are documented.
    unsafe {
        let suite = |name: &std::ffi::CStr, version| {
            let mut suite = std::ptr::null();
            let acquire = (*i.pica_basicP).AcquireSuite.expect("there");
            assert_eq!(acquire(name.as_ptr(), version, &mut suite), 0, "{name:?}");
            suite
        };
        let ui = &*suite(c"PF Effect Custom UI Suite", 2).cast::<ae::PF_EffectCustomUISuite2>();
        let mut on = std::ptr::null_mut();
        ui.PF_GetDrawingReference.expect("there")(e.contextH, &mut on);
        let bot = &*suite(c"DRAWBOT Draw Suite", 1).cast::<ae::DRAWBOT_DrawbotSuite1>();
        let mut surface = std::ptr::null_mut();
        bot.GetSurface.expect("there")(on, &mut surface);
        let paint = &*suite(c"DRAWBOT Surface Suite", 2).cast::<ae::DRAWBOT_SurfaceSuite2>();
        let color = ae::DRAWBOT_ColorRGBA {
            red: 1.0,
            green: 0.0,
            blue: 0.9,
            alpha: 1.0,
        };
        let frame = (*(&raw const e.effect_win).cast::<ae::PF_ItemWindowInfo>()).port_rect;
        let rect = ae::DRAWBOT_RectF32 {
            left: (frame.left as f32 + frame.right as f32) / 2.0 - 20.0,
            top: (frame.top as f32 + frame.bottom as f32) / 2.0 - 20.0,
            width: 40.0,
            height: 40.0,
        };
        paint.PaintRect.expect("there")(surface, &color, &rect);
    }
}

/// # Safety
/// The host's pointers of each command.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EffectMain(
    cmd: ae::PF_Cmd,
    in_data: *mut ae::PF_InData,
    out_data: *mut ae::PF_OutData,
    params: ae::PF_ParamList,
    output: *mut ae::PF_LayerDef,
    extra: *mut c_void,
) -> ae::PF_Err {
    // SAFETY: as the caller says.
    unsafe {
        let (i, o) = (&*in_data, &mut *out_data);
        match cmd as u32 {
            c if c == ae::PF_Cmd_GLOBAL_SETUP as u32 => {
                o.my_version = 1 << 19;
                o.out_flags = ae::PF_OutFlag_CUSTOM_UI as _;
            }
            c if c == ae::PF_Cmd_PARAMS_SETUP as u32 => {
                let mut def: ae::PF_ParamDef = std::mem::zeroed();
                def.uu.id = 1;
                def.param_type = ae::PF_Param_SLIDER as _;
                for (to, from) in def.name_do_not_use_directly.iter_mut().zip(b"Amount") {
                    *to = *from as _;
                }
                let s = &mut def.u.sd;
                (s.valid_max, s.slider_max) = (100, 100);
                let err = i.inter.add_param.unwrap()(i.effect_ref, -1, &mut def);
                if err != 0 {
                    return err;
                }
                let mut ui: ae::PF_CustomUIInfo = std::mem::zeroed();
                ui.events = ae::PF_CustomEFlag_COMP as _;
                o.num_params = 2;
                return i.inter.register_ui.unwrap()(i.effect_ref, &mut ui);
            }
            c if c == ae::PF_Cmd_EVENT as u32 => {
                let e = &mut *extra.cast::<ae::PF_EventExtra>();
                let path = std::path::PathBuf::from(std::env::var_os("BAE_INPUT_LOG").unwrap());
                let note = |text: &str| {
                    use std::io::Write;
                    let mut file = std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(&path)
                        .unwrap();
                    writeln!(file, "{text}").unwrap();
                };
                match e.e_type {
                    t if t == ae::PF_Event_DRAW as ae::PF_EventType => {
                        note("draw");
                        draw(i, e);
                    }
                    t if t == ae::PF_Event_DO_CLICK as ae::PF_EventType => {
                        if path.with_extension("take").exists() {
                            e.evt_out_flags |= ae::PF_EO_HANDLED_EVENT as ae::PF_EventOutFlags;
                            note("took click");
                        } else {
                            note("did not take click");
                        }
                    }
                    t if t == ae::PF_Event_KEYDOWN as ae::PF_EventType => {
                        note(&format!("key {}", e.u.key_down.keycode as u32));
                        e.evt_out_flags |= ae::PF_EO_HANDLED_EVENT as ae::PF_EventOutFlags;
                    }
                    _ => {}
                }
            }
            c if c == ae::PF_Cmd_RENDER as u32 => {
                let none = std::ptr::null_mut();
                return (*i.utils).copy.unwrap()(
                    i.effect_ref,
                    &mut (**params).u.ld,
                    output,
                    none,
                    none,
                );
            }
            _ => {}
        }
    }
    0
}
