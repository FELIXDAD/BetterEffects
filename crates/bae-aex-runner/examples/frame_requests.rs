//! Observe a real editor DRAW, including repeated purposes, redraws and receipt ownership.
//! The default mode asks only for the input layer. A sibling marker selects the
//! independent item or callback experiment for the isolated process tests.
#![allow(clippy::unnecessary_cast)]
use after_effects_sys as ae;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering};

#[allow(dead_code)]
#[path = "examiner/log.rs"]
mod log;
#[path = "examiner/table.rs"]
mod table;
use table::acquire;

static OWNER: AtomicI32 = AtomicI32::new(0);
static DRAW: AtomicU32 = AtomicU32::new(0);

type Render = ae::AEGP_RenderSuite5;
type Basic = ae::SPBasicSuite;

fn note(call: &str, rc: i32, what: &str) {
    log::note(
        "frame",
        call,
        &DRAW.load(Ordering::Relaxed).to_string(),
        rc,
        what,
    );
}

unsafe fn sample(basic: &Basic, world: ae::AEGP_WorldH, index: usize) -> Option<()> {
    // SAFETY: a retained 8-bit world; use its stride and never read padding.
    unsafe {
        let w = acquire::<ae::AEGP_WorldSuite3>(basic, c"AEGP World Suite", 3)?;
        let mut pixels: ae::PF_EffectWorld = std::mem::zeroed();
        if w.table.AEGP_FillOutPFEffectWorld?(world, &mut pixels) != 0
            || pixels.data.is_null()
            || pixels.world_flags as u32 & ae::PF_WorldFlag_DEEP as u32 != 0
        {
            return None;
        }
        let (x, y) = (pixels.width, pixels.height);
        if !(1..=512).contains(&x)
            || !(1..=512).contains(&y)
            || !(x * 4..=65536).contains(&pixels.rowbytes)
        {
            return None;
        }
        let argb = [
            (0, 0),
            (x - 1, 0),
            (0, y - 1),
            (x - 1, y - 1),
            (x / 2, y / 2),
        ]
        .map(|(u, v)| {
            pixels
                .data
                .cast::<u8>()
                .add((v * pixels.rowbytes + 4 * u) as usize)
                .cast::<[u8; 4]>()
                .read_unaligned()
        });
        note("pixels", 0, &format!("n={index} {x}x{y} argb={argb:?}"));
        Some(())
    }
}

unsafe fn inspect(
    basic: &Basic,
    index: usize,
    render: &Render,
    receipt: ae::AEGP_FrameReceiptH,
) -> Option<()> {
    if receipt.is_null() {
        return Some(());
    }
    let mut world = null_mut();
    // SAFETY: this is the one receipt returned to this call. Always return it.
    unsafe {
        let rc = render.AEGP_GetReceiptWorld?(receipt, &mut world);
        let sampled = rc == 0 && !world.is_null() && sample(basic, world, index).is_some();
        let back = render.AEGP_CheckinFrame?(receipt);
        note(
            "world",
            rc,
            &format!("present={} checkin={back}", !world.is_null()),
        );
        (sampled && back == 0).then_some(())
    }
}

unsafe extern "C" fn ready(
    id: ae::AEGP_AsyncRequestId,
    cancelled: ae::A_Boolean,
    rc: ae::A_Err,
    receipt: ae::AEGP_FrameReceiptH,
    context: ae::AEGP_AsyncFrameRequestRefcon,
) -> ae::A_Err {
    // SAFETY: the basic suite passed at submission remains valid until shutdown.
    // Even the cancelled request can own a receipt, without a readable world.
    unsafe {
        let basic = &*context.cast::<Basic>();
        let Some(render) = acquire::<Render>(basic, c"AEGP Render Suite", 8) else {
            return 1;
        };
        let checkin = if receipt.is_null() {
            -1
        } else {
            render.table.AEGP_CheckinFrame.unwrap()(receipt)
        };
        note(
            "ready",
            rc,
            &format!(
                "id={id} cancelled={cancelled} checkin={checkin} thread={:?}",
                std::thread::current().id()
            ),
        );
    }
    0
}

unsafe fn submits(basic: &Basic, render: &Render, h: ae::AEGP_LayerRenderOptionsH) -> Option<()> {
    // SAFETY: the host borrows live options and copies the request before returning.
    unsafe {
        let mut frame = null_mut();
        let rc = render.AEGP_RenderAndCheckoutLayerFrame?(h, None, null_mut(), &mut frame);
        note("synchronous", rc, &format!("present={}", !frame.is_null()));
        inspect(basic, 0, render, frame)?;
        for cancel in [false, true] {
            let mut id = 0;
            let rc = render.AEGP_RenderAndCheckoutLayerFrame_Async?(
                h,
                Some(ready),
                std::ptr::from_ref(basic).cast_mut().cast(),
                &mut id,
            );
            note(
                "submitted",
                rc,
                &format!(
                    "id={id} cancel={cancel} thread={:?}",
                    std::thread::current().id()
                ),
            );
            if cancel && rc == 0 {
                note(
                    "cancel",
                    render.AEGP_CancelAsyncRequest?(id),
                    &id.to_string(),
                );
            }
        }
        Some(())
    }
}

unsafe fn settings(o: &ae::AEGP_RenderOptionsSuite4, h: ae::AEGP_RenderOptionsH) -> Option<()> {
    // SAFETY: all options belong to this draw. Getters write to local variables.
    unsafe {
        macro_rules! readback {
            ($set:ident,$get:ident,$values:expr) => {
                for value in $values {
                    let mut read = 0;
                    let rc = o.$set?(h, value);
                    let get = o.$get?(h, &mut read);
                    note(
                        stringify!($set),
                        rc,
                        &format!("set={value} get={get} read={read}"),
                    );
                    if rc != 0 || get != 0 || read != value {
                        return None;
                    }
                }
            };
        }
        readback!(AEGP_SetFieldRender, AEGP_GetFieldRender, [0, 1, 2]);
        readback!(AEGP_SetRenderGuideLayers, AEGP_GetRenderGuideLayers, [1, 0]);
        readback!(AEGP_SetRenderQuality, AEGP_GetRenderQuality, [0, 1]);
        (o.AEGP_SetFieldRender?(h, 0) == 0
            && o.AEGP_SetRenderQuality?(h, ae::AEGP_ItemQuality_BEST as _) == 0)
            .then_some(())
    }
}

unsafe fn draw(input: *mut ae::PF_InData, event: *mut ae::PF_EventExtra) -> Option<()> {
    // SAFETY: the tables correspond to the named versions. The manager and all
    // options are borrowed only in this DRAW. No pixel pointer survives checkin.
    unsafe {
        DRAW.fetch_add(1, Ordering::Relaxed);
        let basic = &*(*input).pica_basicP;
        let owner = OWNER.load(Ordering::Acquire) as _;
        let ui = acquire::<ae::PF_EffectCustomUISuite2>(basic, c"PF Effect Custom UI Suite", 2)?;
        let am = acquire::<ae::AEGP_RenderAsyncManagerSuite1>(
            basic,
            c"AEGP Render Asyc Manager Suite",
            1,
        )?;
        let render = acquire::<Render>(basic, c"AEGP Render Suite", 8)?;
        let mut manager = null_mut();
        let rc = ui.table.PF_GetContextAsyncManager?(input, event, &mut manager);
        note("manager", rc, &format!("present={}", !manager.is_null()));
        if rc != 0 || manager.is_null() {
            return None;
        }
        let mode = log::folder()
            .as_ref()
            .and_then(|f| std::fs::read_to_string(f.join("frame-mode.txt")).ok())
            .unwrap_or_default();
        let purposes = [41, 41, 42, 43, 44, 45];
        if mode.trim() == "item" {
            let items = acquire::<ae::AEGP_ItemSuite9>(
                basic,
                c"AEGP Item Suite",
                ae::kAEGPItemSuiteVersion9 as _,
            )?;
            let opts =
                acquire::<ae::AEGP_RenderOptionsSuite4>(basic, c"AEGP Render Options Suite", 4)?;
            let o = opts.table;
            let mut active = null_mut();
            if items.table.AEGP_GetActiveItem?(&mut active) != 0 || active.is_null() {
                return None;
            }
            for (index, purpose) in purposes.into_iter().enumerate() {
                let mut h = null_mut();
                if o.AEGP_NewFromItem?(owner, active, &mut h) != 0 || h.is_null() {
                    return None;
                }
                let mut receipt = null_mut();
                let result = (|| {
                    if index == 0 {
                        settings(o, h)?;
                    }
                    if purpose != 41 {
                        let quality = if purpose < 44 {
                            ae::AEGP_ItemQuality_DRAFT
                        } else {
                            ae::AEGP_ItemQuality_BEST
                        };
                        if o.AEGP_SetRenderQuality?(h, quality as _) != 0
                            || o.AEGP_SetRenderGuideLayers?(h, (purpose % 2) as _) != 0
                        {
                            return None;
                        }
                    }
                    let rc = am.table.AEGP_CheckoutOrRender_ItemFrame_AsyncManager?(
                        manager,
                        purpose,
                        h,
                        &mut receipt,
                    );
                    note(
                        "item",
                        rc,
                        &format!("n={index} purpose={purpose} present={}", !receipt.is_null()),
                    );
                    inspect(basic, index, render.table, receipt)
                })();
                o.AEGP_Dispose?(h);
                result?;
            }
        } else {
            let own = acquire::<ae::AEGP_PFInterfaceSuite1>(basic, c"AEGP PF Interface Suite", 1)?;
            let effects = acquire::<ae::AEGP_EffectSuite5>(
                basic,
                c"AEGP Effect Suite",
                ae::kAEGPEffectSuiteVersion5 as _,
            )?;
            let opts = acquire::<ae::AEGP_LayerRenderOptionsSuite2>(
                basic,
                c"AEGP Layer Render Options Suite",
                2,
            )?;
            let (mut h, mut effect) = (null_mut(), null_mut());
            if own.table.AEGP_GetNewEffectForEffect?(owner, (*input).effect_ref, &mut effect) != 0
                || effect.is_null()
            {
                return None;
            }
            let rc = opts.table.AEGP_NewFromUpstreamOfEffect?(owner, effect, &mut h);
            effects.table.AEGP_DisposeEffect?(effect);
            if rc != 0 || h.is_null() {
                return None;
            }
            let result = (|| {
                if mode.trim() == "callbacks" {
                    return submits(basic, render.table, h);
                }
                for (index, purpose) in purposes.into_iter().enumerate() {
                    let mut receipt = null_mut();
                    let rc = am.table.AEGP_CheckoutOrRender_LayerFrame_AsyncManager?(
                        manager,
                        purpose,
                        h,
                        &mut receipt,
                    );
                    note(
                        "layer",
                        rc,
                        &format!("n={index} purpose={purpose} present={}", !receipt.is_null()),
                    );
                    inspect(basic, index, render.table, receipt)?;
                }
                Some(())
            })();
            note("disposed", opts.table.AEGP_Dispose?(h), "");
            result?;
        }
        Some(())
    }
}

/// # Safety
/// Receives the host's data for each effect command on its normal calling thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EffectMain(
    cmd: ae::PF_Cmd,
    input: *mut ae::PF_InData,
    out: *mut ae::PF_OutData,
    params: ae::PF_ParamList,
    dst: *mut ae::PF_LayerDef,
    extra: *mut std::ffi::c_void,
) -> ae::PF_Err {
    // SAFETY: only dereference the command-specific members during the active call.
    unsafe {
        let (i, o) = (&*input, &mut *out);
        match cmd as u32 {
            c if c == ae::PF_Cmd_GLOBAL_SETUP as u32 => {
                o.my_version = 1 << 19;
                o.out_flags = ae::PF_OutFlag_CUSTOM_UI as _;
                o.out_flags2 = ae::PF_OutFlag2_CUSTOM_UI_ASYNC_MANAGER as _;
                let Some(util) =
                    acquire::<ae::AEGP_UtilitySuite6>(&*i.pica_basicP, c"AEGP Utility Suite", 13)
                else {
                    return 1;
                };
                let mut owner = 0;
                let rc = util.table.AEGP_RegisterWithAEGP.unwrap()(
                    null_mut(),
                    c"BAE Frame Requests".as_ptr(),
                    &mut owner,
                );
                if rc != 0 {
                    return rc as _;
                }
                OWNER.store(owner as i32, Ordering::Release);
            }
            c if c == ae::PF_Cmd_PARAMS_SETUP as u32 => {
                let mut param: ae::PF_ParamDef = std::mem::zeroed();
                param.uu.id = 1;
                param.param_type = ae::PF_Param_NO_DATA;
                param.ui_flags = ae::PF_PUI_CONTROL as _;
                param.name_do_not_use_directly[0] = b'Q' as _;
                (param.ui_width, param.ui_height) = (110, 28);
                let rc = i.inter.add_param.unwrap()(i.effect_ref, -1, &mut param);
                if rc != 0 {
                    return rc;
                }
                o.num_params = 2;
                let mut ui: ae::PF_CustomUIInfo = std::mem::zeroed();
                ui.events = ae::PF_CustomEFlag_EFFECT as _;
                return i.inter.register_ui.unwrap()(i.effect_ref, &mut ui);
            }
            c if c == ae::PF_Cmd_EVENT as u32
                && !extra.is_null()
                && (*extra.cast::<ae::PF_EventExtra>()).e_type as u32
                    == ae::PF_Event_DRAW as u32 =>
            {
                if draw(input, extra.cast()).is_none() {
                    note("draw failed", 1, "");
                    return 1;
                }
            }
            c if c == ae::PF_Cmd_RENDER as u32 => {
                return (*i.utils).copy.unwrap()(
                    i.effect_ref,
                    &mut (**params).u.ld,
                    dst,
                    null_mut(),
                    null_mut(),
                );
            }
            _ => {}
        }
        0
    }
}
