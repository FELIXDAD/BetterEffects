//! Ask the host about its ports, titles and event flags. No window creation.
use after_effects_sys as ae;
use std::ffi::c_void;

#[allow(dead_code)]
#[path = "examiner/log.rs"]
mod log;

/// Read only during a live DRAW. Keep the two helper names distinct and
/// release every acquired suite even when a particular slot is absent.
unsafe fn tools(i: &ae::PF_InData, context: ae::PF_ContextH) {
    // SAFETY: the basic suite and the context belong to this draw. Only
    // invoke typed, read-only functions from successfully acquired suites.
    unsafe {
        let Some(basic) = i.pica_basicP.as_ref() else {
            return;
        };
        let (Some(acquire), Some(release)) = (basic.AcquireSuite, basic.ReleaseSuite) else {
            return;
        };
        let identifiers = [
            (ae::kPFHelperSuite.as_slice(), ae::kPFHelperSuiteVersion1),
            (ae::kPFHelperSuite2.as_slice(), ae::kPFHelperSuite2Version2),
            (ae::kPFAdvItemSuite.as_slice(), ae::kPFAdvItemSuiteVersion1),
        ];
        for (index, (name, version)) in identifiers.into_iter().enumerate() {
            let name = name.as_ptr().cast();
            let mut table = std::ptr::null();
            let err = acquire(name, version as _, &mut table);
            if err != 0 || table.is_null() {
                log::note(
                    "AcquireSuite",
                    &index.to_string(),
                    "draw",
                    err,
                    "unavailable",
                );
                continue;
            }
            match index {
                0 => {
                    if let Some(get) = (*table.cast::<ae::PF_HelperSuite1>()).PF_GetCurrentTool {
                        let mut tool = 0;
                        let err = get(&mut tool);
                        log::note(
                            "PF_GetCurrentTool",
                            "toolbar",
                            "draw",
                            err,
                            &tool.to_string(),
                        );
                    }
                }
                1 => {
                    if let Some(get) =
                        (*table.cast::<ae::PF_HelperSuite2>()).PF_GetCurrentExtendedTool
                    {
                        let mut tool = 0;
                        let err = get(&mut tool);
                        log::note(
                            "PF_GetCurrentExtendedTool",
                            "toolbar",
                            "draw",
                            err,
                            &tool.to_string(),
                        );
                    }
                }
                _ => {
                    if let Some(get) =
                        (*table.cast::<ae::PF_AdvItemSuite1>()).PF_EffectIsActiveOrEnabled
                    {
                        let mut active = 0;
                        let err = get(context, &mut active);
                        log::note(
                            "PF_EffectIsActiveOrEnabled",
                            "context",
                            "draw",
                            err,
                            &active.to_string(),
                        );
                    }
                }
            }
            release(name, version as _);
        }
    }
}

fn machine(i: &ae::PF_InData) -> String {
    // SAFETY: the callback block, if present, is readable in this command.
    let app = unsafe { i.utils.as_ref() }.is_some_and(|u| u.app.is_some());
    let mut facts = format!("cpu={} app_slot={app}", i.what_cpu);
    if !cfg!(windows) {
        facts.push_str(&format!(" fpu={}", i.what_fpu));
    }
    facts
}

#[test]
fn machine_facts_contain_only_defined_values_and_slot_presence() {
    // SAFETY: a zeroed input is a valid record with null pointers.
    let mut i: ae::PF_InData = unsafe { std::mem::zeroed() };
    i.what_cpu = 3;
    i.what_fpu = 7;
    let expected = if cfg!(windows) {
        "cpu=3 app_slot=false"
    } else {
        "cpu=3 app_slot=false fpu=7"
    };
    assert_eq!(machine(&i), expected);
}

unsafe fn ask(i: &ae::PF_InData, e: &ae::PF_EventExtra) {
    // SAFETY: contextH is the handle of this event. Only read the active
    // arm of the window union during a draw.
    unsafe {
        if e.contextH.is_null() || (*e.contextH).is_null() {
            return;
        }
        let window = (**e.contextH).w_type;
        let mut row = format!("flags={}", e.evt_in_flags);
        if e.e_type as i64 == ae::PF_Event_DRAW as i64 {
            tools(i, e.contextH);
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
            if let Some(i) = input.as_ref() {
                log::note("PF_InData", "machine", "setup", 0, &machine(i));
            }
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
            ask(&*input, &*extra.cast::<ae::PF_EventExtra>());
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
