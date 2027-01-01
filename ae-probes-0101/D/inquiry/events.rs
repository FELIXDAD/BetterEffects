//! User-driven events only. Context identities and native handles never go into the log.
use super::*;

thread_local! {
    static LIVE:std::cell::RefCell<Vec<(ae::PF_ContextH,u32)>>=const{std::cell::RefCell::new(Vec::new())};
}
static SERIAL: AtomicU32 = AtomicU32::new(1);
static DRAWS: AtomicU32 = AtomicU32::new(0);

unsafe fn enabled(which: &str, ty: i32, own: ae::PF_ContextH) -> Option<()> {
    // SAFETY: compare only contexts delivered on this UI thread, removing
    // them at CLOSE_CONTEXT. Ask about an outside selector with no event.
    unsafe {
        let a = get::<ae::PF_AdvItemSuite1>(ae::kPFAdvItemSuite, ae::kPFAdvItemSuiteVersion1 as _)?;
        let ask = a.PF_EffectIsActiveOrEnabled?;
        if own.is_null() {
            let mut active = 0;
            let (live, _) = LIVE.with_borrow(|list| list.last().copied())?;
            let e = ask(live, &mut active);
            record("outside event", e, &format!("{which} enabled={active}"));
            return Some(());
        }
        let targets = LIVE.with_borrow_mut(|list| {
            if !list.iter().any(|(h, _)| *h == own) {
                list.push((own, SERIAL.fetch_add(1, Ordering::Relaxed)));
            }
            let copy = list.clone();
            if ty == ae::PF_Event_CLOSE_CONTEXT as i32 {
                list.retain(|(h, _)| *h != own)
            }
            copy
        });
        for (h, id) in targets {
            if h != own && !LIVE.with_borrow(|list| list.contains(&(h, id))) {
                continue;
            }
            let mut active = 0;
            let e = ask(h, &mut active);
            log::note(
                "context",
                &format!("{which} slot={id} self={}", h == own),
                &ty.to_string(),
                e,
                &format!("enabled={active}"),
            );
        }
    }
    Some(())
}
unsafe fn tools(stage: &str, change: Option<i32>) -> Option<()> {
    // SAFETY: acquisition by each helper's actual name and version.
    unsafe {
        let legacy =
            get::<ae::PF_HelperSuite1>(ae::kPFHelperSuite, ae::kPFHelperSuiteVersion1 as _)?;
        let helper =
            get::<ae::PF_HelperSuite2>(ae::kPFHelperSuite2, ae::kPFHelperSuite2Version2 as _)?;
        let mut a = 0;
        let mut b = 0;
        let x = legacy.PF_GetCurrentTool?(&mut a);
        let y = helper.PF_GetCurrentExtendedTool?(&mut b);
        log::note(
            "tools",
            stage,
            "before",
            x,
            &format!("tool={a} extended={y}/{b}"),
        );
        if let Some(value) = change {
            let target = match value {
                1 => ae::PF_ExtendedSuiteTool_HAND,
                2 => ae::PF_ExtendedSuiteTool_NONE,
                _ => ae::PF_ExtendedSuiteTool_ARROW,
            };
            let e = helper.PF_SetCurrentExtendedTool?(target as _);
            let x = legacy.PF_GetCurrentTool?(&mut a);
            let y = helper.PF_GetCurrentExtendedTool?(&mut b);
            record(
                "tool set",
                e,
                &format!("{stage} target={target} now={x}/{a} extended={y}/{b}"),
            );
        }
    }
    Some(())
}

unsafe fn progress(i: &ae::PF_InData) -> Option<()> {
    // SAFETY: the two dialogs are local to the explicit user action and
    // disposed in reverse order. Stop after a bounded interaction period.
    unsafe {
        let a = get::<ae::PFAppSuite6>(ae::kPFAppSuite, ae::kPFAppSuiteVersion6 as _)?;
        let create = a.PF_CreateNewAppProgressDialog?;
        let update = a.PF_AppProgressDialogUpdate?;
        let dispose = a.PF_DisposeAppProgressDialog?;
        let poll = i.inter.abort?;
        let cancel: Vec<u16> = "Cancel\0".encode_utf16().collect();
        let lower: Vec<u16> = "BAE Lower\0".encode_utf16().collect();
        let upper: Vec<u16> = "BAE Upper\0".encode_utf16().collect();
        let (mut h, mut k) = (null_mut(), null_mut());
        let e = create(lower.as_ptr(), cancel.as_ptr(), 0, &mut h);
        record("open lower", e, "");
        if e != 0 || h.is_null() {
            return None;
        }
        record("lower before", update(h, 1, 100), "");
        let e = create(upper.as_ptr(), cancel.as_ptr(), 0, &mut k);
        record("open upper", e, "");
        if e == 0 && !k.is_null() {
            for j in 1..=80 {
                let b = poll(i.effect_ref);
                let u = update(k, j, 81);
                if j == 1 || j == 80 || b != 0 || u != 0 {
                    record("upper abort then update", u, &format!("step={j} abort={b}"));
                }
                if b != 0 || u != 0 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            record("close upper", dispose(k), "");
        }
        let b = poll(i.effect_ref);
        record(
            "lower abort then update",
            update(h, 2, 100),
            &format!("abort={b}"),
        );
        record("close lower", dispose(h), "");
        record("abort after", poll(i.effect_ref), "");
        Some(())
    }
}

pub(super) unsafe fn event(
    input: *mut ae::PF_InData,
    p: *mut ae::PF_EventExtra,
    value: i32,
) -> Option<()> {
    // SAFETY: this is an event selector. Do not retain a borrow of the
    // event or of the input while requesting an asynchronous render.
    unsafe {
        let e = p.as_ref()?;
        let ty = e.e_type;
        let ctx = e.contextH;
        if ctx.is_null() || (*ctx).is_null() {
            return None;
        }
        let window = (**ctx).w_type;
        let which = format!("window={window}");
        if ty == ae::PF_Event_CLOSE_CONTEXT as i32 {
            return enabled(&which, ty, ctx);
        }
        if [
            ae::PF_Event_NEW_CONTEXT,
            ae::PF_Event_DO_CLICK,
            ae::PF_Event_DRAW,
        ]
        .contains(&(ty as _))
        {
            let _ = enabled(&which, ty, ctx);
        }
        let (n, item, _) = current(&*input)?;
        if n == "BAE Tools" {
            let _ = tools(
                &format!("{which} event={ty}"),
                (ty == ae::PF_Event_DO_CLICK as i32).then_some(value),
            );
        }
        if ty == ae::PF_Event_DRAW as i32
            && window == ae::PF_Window_EFFECT as i32
            && n == "BAE Preview"
        {
            let draw = DRAWS.fetch_add(1, Ordering::Relaxed) + 1;
            if draw <= 96 {
                return pictures::draw(input, p, item, value, draw);
            }
        }
        if ty == ae::PF_Event_DO_CLICK as i32 || ty == ae::PF_Event_DRAG as i32 {
            if n == "BAE Click" {
                if value == 1 {
                    (*p).evt_out_flags |= ae::PF_EO_HANDLED_EVENT as ae::PF_EventOutFlags
                }
                if value == 2 && ty == ae::PF_Event_DO_CLICK as i32 {
                    (*p).u.do_click.send_drag = 1
                }
                record(
                    "click",
                    0,
                    &format!(
                        "{which} event={ty} value={value} out={} drag={}",
                        (*p).evt_out_flags,
                        (*p).u.do_click.send_drag
                    ),
                );
            }
        }
        Some(())
    }
}
pub(super) unsafe fn changed(i: &ae::PF_InData, value: i32) -> Option<()> {
    // SAFETY: only supervised changes in the explicitly named fixtures.
    unsafe {
        let _ = enabled("changed", -1, null_mut());
        let (n, item, l) = current(i)?;
        record("changed", 0, &format!("{n} value={value}"));
        match n.as_str() {
            "BAE Progress" if value == 1 => progress(i)?,
            "BAE Generic" => {
                let c = comp(item)?;
                let api = get::<ae::AEGP_LayerSuite9>(
                    ae::kAEGPLayerSuite,
                    ae::kAEGPLayerSuiteVersion9 as _,
                )?;
                let mut index = -1;
                if api.AEGP_GetLayerIndex?(l, &mut index) == 0 && index == 0 {
                    generic(c, 2)?
                }
            }
            "BAE Tools" => tools("supervised", None)?,
            _ => {}
        }
        Some(())
    }
}

pub(super) unsafe fn answer(i: &ae::PF_InData) -> Option<()> {
    // SAFETY: the generic command need not have an array of parameters.
    // Ask for our own slider explicitly at the time supplied by the host.
    unsafe {
        let mut param: ae::PF_ParamDef = std::mem::zeroed();
        let mut id = 0;
        let mut which = -1;
        if let Some((_, _, l)) = current(i) {
            let layers =
                get::<ae::AEGP_LayerSuite9>(ae::kAEGPLayerSuite, ae::kAEGPLayerSuiteVersion9 as _)?;
            layers.AEGP_GetLayerID?(l, &mut id);
            layers.AEGP_GetLayerIndex?(l, &mut which);
        }
        let (now, step, scale) = (i.current_time, i.time_step, i.time_scale);
        let e = i.inter.checkout_param?(i.effect_ref, 1, now, step, scale, &mut param);
        let mut slider = None;
        if e == 0 {
            if param.param_type == ae::PF_Param_SLIDER as i32 {
                slider = Some(param.u.sd.value)
            }
            i.inter.checkin_param?(i.effect_ref, &mut param);
        }
        record(
            "completely general",
            e,
            &format!("time={now}/{scale} step={step} layer={id} index={which} slider={slider:?}"),
        );
        Some(())
    }
}
