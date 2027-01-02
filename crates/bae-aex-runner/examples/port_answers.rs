//! Ask the host about its ports, titles and event flags. No window creation.
use after_effects_sys as ae;
use std::ffi::c_void;

#[allow(dead_code)]
#[path = "examiner/log.rs"]
mod log;

unsafe fn ask(e: &ae::PF_EventExtra) {
    // SAFETY: contextH is the handle of this event. Only read the active
    // arm of the window union during a draw.
    unsafe {
        if e.contextH.is_null() || (*e.contextH).is_null() {
            return;
        }
        let window = (**e.contextH).w_type;
        let mut row = format!("flags={}", e.evt_in_flags);
        if e.e_type as i64 == ae::PF_Event_DRAW as i64 {
            let frame = if window == ae::PF_Window_EFFECT as _ {
                let w = &e.effect_win;
                row.push_str(&format!(" area={} title_offset={}", w.area, w.horiz_offset));
                w.current_frame
            } else {
                let port = (&raw const e.effect_win).cast::<ae::PF_ItemWindowInfo>();
                (*port).port_rect
            };
            row.push_str(&format!(
                " rect={},{},{},{}",
                frame.left, frame.top, frame.right, frame.bottom
            ));
        }
        log::note(
            "PF_EventExtra",
            &window.to_string(),
            &e.e_type.to_string(),
            0,
            &row,
        );
    }
}

/// # Safety
/// Standard effect arguments from the host, valid through this command.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EffectMain(
    cmd: ae::PF_Cmd,
    input: *mut ae::PF_InData,
    out: *mut ae::PF_OutData,
    params: ae::PF_ParamList,
    output: *mut ae::PF_LayerDef,
    extra: *mut c_void,
) -> ae::PF_Err {
    // SAFETY: setup has a writable output and render supplies the input
    // layer and the copy callback for this command.
    unsafe {
        if cmd as i64 == ae::PF_Cmd_GLOBAL_SETUP as i64 {
            (*out).my_version = 1 << 19;
            (*out).out_flags = ae::PF_OutFlag_CUSTOM_UI as _;
        } else if cmd as i64 == ae::PF_Cmd_PARAMS_SETUP as i64 {
            let i = &*input;
            let mut d: ae::PF_ParamDef = std::mem::zeroed();
            d.uu.id = 1;
            d.param_type = ae::PF_Param_NO_DATA;
            d.ui_flags = ae::PF_PUI_TOPIC as _;
            d.ui_width = 71;
            d.ui_height = 17;
            d.name_do_not_use_directly[0] = b'T' as _;
            let err = i.inter.add_param.unwrap()(i.effect_ref, -1, &mut d);
            if err != 0 {
                return err;
            }
            (*out).num_params = 2;
            let mut ui: ae::PF_CustomUIInfo = std::mem::zeroed();
            ui.events = (ae::PF_CustomEFlag_COMP
                | ae::PF_CustomEFlag_LAYER
                | ae::PF_CustomEFlag_EFFECT
                | ae::PF_CustomEFlag_PREVIEW) as _;
            (ui.comp_ui_width, ui.comp_ui_height) = (37, 19);
            (ui.layer_ui_width, ui.layer_ui_height) = (41, 23);
            (ui.preview_ui_width, ui.preview_ui_height) = (43, 29);
            let err = i.inter.register_ui.unwrap()(i.effect_ref, &mut ui);
            log::note(
                "PF_REGISTER_UI",
                "ports",
                "setup",
                err,
                &format!("events={}", ui.events),
            );
            return err;
        } else if cmd as i64 == ae::PF_Cmd_EVENT as i64 && !extra.is_null() {
            ask(&*extra.cast::<ae::PF_EventExtra>());
        } else if cmd as i64 == ae::PF_Cmd_RENDER as i64 {
            let i = &*input;
            return (*i.utils).copy.unwrap()(
                i.effect_ref,
                &mut (**params).u.ld,
                output,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
        }
    }
    0
}
