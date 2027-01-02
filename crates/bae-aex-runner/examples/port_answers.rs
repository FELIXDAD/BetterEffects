//! Ask the host about its ports, titles and event flags. No window creation.
use after_effects_sys as ae;
use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering};
use std::time::Instant;

static OWNER: AtomicI32 = AtomicI32::new(0);
static START: OnceLock<Instant> = OnceLock::new();
static TICKS: AtomicU32 = AtomicU32::new(0);
static EVENTS: AtomicU32 = AtomicU32::new(0);

#[allow(dead_code)]
#[path = "examiner/log.rs"]
mod log;

unsafe fn ask(e: &ae::PF_EventExtra) {
    // SAFETY: read only the payload selected by the event tag. Click, drag
    // and cursor events cannot be reinterpreted as a pen packet.
    unsafe {
        if e.contextH.is_null() || (*e.contextH).is_null() {
            log::note(
                "event without context",
                "none",
                &e.e_type.to_string(),
                0,
                "",
            );
            return;
        }
        let window = (**e.contextH).w_type;
        let mut row = format!("flags={}", e.evt_in_flags);
        if e.e_type as i64 == ae::PF_Event_ADJUST_CURSOR as i64 {
            let cursor = e.u.adjust_cursor;
            row.push_str(&format!(
                " cursor={},{} modifiers={}",
                cursor.screen_point.h, cursor.screen_point.v, cursor.modifiers
            ));
        }
        if e.e_type as i64 != ae::PF_Event_IDLE as i64
            && e.e_type as i64 != ae::PF_Event_DRAW as i64
        {
            row.push_str(&format!(" seq={}", EVENTS.fetch_add(1, Ordering::Relaxed)));
        }
        if e.e_type as i64 == ae::PF_Event_IDLE as i64 {
            let count = TICKS.fetch_add(1, Ordering::Relaxed);
            if count >= 64 {
                return;
            }
            let start = START.get_or_init(Instant::now);
            row.push_str(&format!(
                " sample={count} us={}",
                start.elapsed().as_micros()
            ));
        }
        if e.e_type as i64 == ae::PF_Event_DO_CLICK as i64
            || e.e_type as i64 == ae::PF_Event_DRAG as i64
        {
            let click = e.u.do_click;
            row.push_str(&format!(
                " point={},{} count={} modifiers={} last={} ticks={}",
                click.screen_point.h,
                click.screen_point.v,
                click.num_clicks,
                click.modifiers,
                click.last_time,
                click.when
            ));
        }
        if e.e_type as i64 == ae::PF_Event_DO_CLICK as i64 {
            if let Some(text) = e.cbs.info_draw_text {
                let code = text(e.cbs.refcon, c"BAE".as_ptr(), c"Input".as_ptr());
                log::note("info_draw_text", "two rows", "click", code, "");
            }
            if let Some(color) = e.cbs.info_draw_color {
                let code = color(
                    e.cbs.refcon,
                    ae::PF_Pixel {
                        alpha: 255,
                        red: 32,
                        green: 128,
                        blue: 200,
                    },
                );
                log::note("info_draw_color", "32 128 200", "click", code, "");
            }
        }
        if e.e_type as i64 == ae::PF_Event_KEYDOWN as i64 {
            let code = e.u.key_down.keycode;
            row.push_str(&format!(" key={code} modifiers={}", e.u.key_down.modifiers));
        }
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
            let _ = with::<ae::AEGP_UtilitySuite6, _>(&*input, ae::kAEGPUtilitySuite, 13, |util| {
                let mut id = 0;
                let code = util.AEGP_RegisterWithAEGP?(
                    std::ptr::null_mut(),
                    c"BAE Port Answers".as_ptr(),
                    &mut id,
                );
                if code == 0 {
                    OWNER.store(id, Ordering::Relaxed);
                }
                log::note("RegisterWithAEGP", "port", "setup", code, "");
                Some(())
            });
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
            (
                ui.comp_ui_alignment,
                ui.layer_ui_alignment,
                ui.preview_ui_alignment,
            ) = (1, 2, 3);
            let err = i.inter.register_ui.unwrap()(i.effect_ref, &mut ui);
            log::note(
                "PF_REGISTER_UI",
                "ports",
                "setup",
                err,
                &format!(
                    "events={} comp={}x{}@{} layer={}x{}@{} preview={}x{}@{}",
                    ui.events,
                    ui.comp_ui_width,
                    ui.comp_ui_height,
                    ui.comp_ui_alignment,
                    ui.layer_ui_width,
                    ui.layer_ui_height,
                    ui.layer_ui_alignment,
                    ui.preview_ui_width,
                    ui.preview_ui_height,
                    ui.preview_ui_alignment
                ),
            );
            return err;
        } else if cmd as i64 == ae::PF_Cmd_TRANSLATE_PARAMS_TO_PREFS as i64 {
            log::note(
                "translate params to prefs",
                "port",
                "command",
                0,
                if extra.is_null() { "empty" } else { "present" },
            );
        } else if cmd as i64 == ae::PF_Cmd_EVENT as i64 && !extra.is_null() {
            let event = &mut *extra.cast::<ae::PF_EventExtra>();
            ask(event);
            if event.e_type as i64 == ae::PF_Event_DO_CLICK as i64 {
                if log::first("view colors") {
                    let _ = colors(&*input);
                }
                event.u.do_click.send_drag = 1;
                event.evt_out_flags = ae::PF_EO_HANDLED_EVENT as _;
                (*out).out_flags = ae::PF_OutFlag_REFRESH_UI as _;
            }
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

/// Acquire one named, typed suite only for the lifetime of the closure.
unsafe fn with<T, R>(
    i: &ae::PF_InData,
    name: &[u8],
    version: i32,
    f: impl FnOnce(&T) -> Option<R>,
) -> Option<R> {
    // SAFETY: callers pair the published suite version with its corresponding type.
    unsafe {
        let api = i.pica_basicP.as_ref()?;
        let (get, put) = (api.AcquireSuite?, api.ReleaseSuite?);
        let mut table = std::ptr::null();
        let name = name.as_ptr().cast();
        if get(name, version, &mut table) != 0 || table.is_null() {
            return None;
        }
        let result = f(&*table.cast::<T>());
        put(name, version);
        result
    }
}

/// A click in the test effect identifies the active viewer. Only sample two
/// owned one-pixel worlds, never the active item's rendered image.
unsafe fn colors(i: &ae::PF_InData) -> Option<()> {
    let owner = OWNER.load(Ordering::Relaxed);
    if owner == 0 {
        return None;
    }
    // SAFETY: the command is on the UI thread, with suite leases held during use.
    unsafe {
        with(
            i,
            ae::kAEGPItemSuite,
            ae::kAEGPItemSuiteVersion9 as _,
            |items: &ae::AEGP_ItemSuite9| {
                let (mut item, mut view) = (std::ptr::null_mut(), std::ptr::null_mut());
                if items.AEGP_GetActiveItem?(&mut item) != 0 || item.is_null() {
                    return None;
                }
                let code = items.AEGP_GetItemMRUView?(item, &mut view);
                log::note(
                    "GetItemMRUView",
                    "active",
                    "click",
                    code,
                    if view.is_null() { "empty" } else { "present" },
                );
                if code != 0 || view.is_null() {
                    return None;
                }
                with(
                    i,
                    ae::kAEGPColorSettingsSuite,
                    ae::kAEGPColorSettingsSuiteVersion6 as _,
                    |color: &ae::AEGP_ColorSettingsSuite6| {
                        let mut active = 0;
                        let code = color.AEGP_DoesViewHaveColorSpaceXform?(view, &mut active);
                        log::note(
                            "DoesViewHaveColorSpaceXform",
                            "active",
                            "click",
                            code,
                            &active.to_string(),
                        );
                        let apply = color.AEGP_XformWorkingToViewColorSpace?;
                        with(
                            i,
                            ae::kAEGPWorldSuite,
                            ae::kAEGPWorldSuiteVersion3 as _,
                            |world: &ae::AEGP_WorldSuite3| {
                                let (new, release, fill) = (
                                    world.AEGP_New?,
                                    world.AEGP_Dispose?,
                                    world.AEGP_FillOutPFEffectWorld?,
                                );
                                let mut pair = [std::ptr::null_mut(); 2];
                                let result = (|| {
                                    let mut pixels = [std::ptr::null_mut(); 2];
                                    for (slot, px) in pair.iter_mut().zip(&mut pixels) {
                                        if new(owner, ae::AEGP_WorldType_8 as _, 1, 1, slot) != 0
                                            || slot.is_null()
                                        {
                                            return None;
                                        }
                                        let mut w: ae::PF_EffectWorld = std::mem::zeroed();
                                        if fill(*slot, &mut w) != 0
                                            || w.data.is_null()
                                            || w.rowbytes < 4
                                        {
                                            return None;
                                        }
                                        *px = w.data.cast::<[u8; 4]>();
                                    }
                                    let source = [255, 32, 128, 200];
                                    pixels[0].write(source);
                                    pixels[1].write([0; 4]);
                                    let code = apply(view, pair[0], pair[1]);
                                    let output = pixels[1].read();
                                    log::note(
                                        "XformWorkingToViewColorSpace",
                                        "ARGB8",
                                        "click",
                                        code,
                                        &format!("input={source:?} output={output:?}"),
                                    );
                                    Some(())
                                })();
                                for h in pair.into_iter().filter(|h| !h.is_null()) {
                                    release(h);
                                }
                                result
                            },
                        )
                    },
                )
            },
        )
    }
}
