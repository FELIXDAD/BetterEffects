//! Small, deterministic 8-bpc fixtures; no screen capture or full images in the log.
use super::*;

unsafe fn inspect(r: &ae::AEGP_RenderSuite5, h: ae::AEGP_FrameReceiptH) -> Option<String> {
    // SAFETY: the owner keeps the receipt checked out. Read five 8-bit pixels
    // using the actual stride only after verifying the dimensions.
    unsafe {
        let w = get::<ae::AEGP_WorldSuite3>(ae::kAEGPWorldSuite, ae::kAEGPWorldSuiteVersion3 as _)?;
        let mut world = null_mut();
        let mut pf: ae::PF_EffectWorld = std::mem::zeroed();
        let mut roi: ae::A_LRect = std::mem::zeroed();
        if r.AEGP_GetReceiptWorld?(h, &mut world) != 0
            || world.is_null()
            || w.AEGP_FillOutPFEffectWorld?(world, &mut pf) != 0
        {
            return None;
        }
        let err = r.AEGP_GetRenderedRegion?(h, &mut roi);
        let (x, y) = (pf.width, pf.height);
        if !(1..=512).contains(&x)
            || !(1..=512).contains(&y)
            || pf.data.is_null()
            || !(4 * x..=65536).contains(&pf.rowbytes)
            || pf.world_flags as u32 & ae::PF_WorldFlag_DEEP as u32 != 0
        {
            return None;
        }
        let pixel = |u: i32, v: i32| {
            pf.data
                .cast::<u8>()
                .add((v * pf.rowbytes + 4 * u) as usize)
                .cast::<[u8; 4]>()
                .read_unaligned()
        };
        let pixels = [
            pixel(0, 0),
            pixel(x - 1, 0),
            pixel(0, y - 1),
            pixel(x - 1, y - 1),
            pixel(x / 2, y / 2),
        ];
        Some(format!(
            "{x}x{y} roi={err}/{},{},{},{} argb={pixels:?}",
            roi.left, roi.top, roi.right, roi.bottom
        ))
    }
}
unsafe fn receipt(r: &ae::AEGP_RenderSuite5, h: ae::AEGP_FrameReceiptH, e: i32, which: &str) {
    record("checkout", e, &format!("{which} present={}", !h.is_null()));
    if e != 0 || h.is_null() {
        return;
    }
    // SAFETY: exactly one matching checkin for every successful receipt.
    unsafe {
        if let Some(data) = inspect(r, h) {
            record("pixels", 0, &format!("{which} {data}"))
        }
        if let Some(checkin) = r.AEGP_CheckinFrame {
            record("checkin", checkin(h), which)
        }
    }
}

pub(super) unsafe fn nested(outer: Item) -> Option<()> {
    // SAFETY: the separate precomp layer is second; never render the layer
    // containing the probe. Resolve the inner source in this render context.
    unsafe {
        let l = get::<ae::AEGP_LayerSuite9>(ae::kAEGPLayerSuite, ae::kAEGPLayerSuiteVersion9 as _)?;
        let source = layer(comp(outer)?, 1)?;
        let mut i = null_mut();
        if l.AEGP_GetLayerSourceItem?(source, &mut i) != 0
            || i.is_null()
            || i == outer
            || name(i)?.as_str() != "BAE Inner"
        {
            return None;
        }
        let inside = layer(comp(i)?, 0)?;
        let r =
            get::<ae::AEGP_RenderSuite5>(ae::kAEGPRenderSuite, ae::kAEGPRenderSuiteVersion5 as _)?;
        let o = get::<ae::AEGP_LayerRenderOptionsSuite2>(
            ae::kAEGPLayerRenderOptionsSuite,
            ae::kAEGPLayerRenderOptionsSuiteVersion2 as _,
        )?;
        for (x, y, explicit) in [(1, 1, false), (2, 1, false), (1, 3, false), (1, 1, true)] {
            let mut h = null_mut();
            let e = o.AEGP_NewFromLayer?(owner(), inside, &mut h);
            record(
                "nested options",
                e,
                &format!("grid={x}x{y} explicit={explicit}"),
            );
            if e != 0 || h.is_null() {
                continue;
            }
            let mut t = ae::A_Time { value: 0, scale: 0 };
            let e = o.AEGP_GetTime?(h, &mut t);
            record("nested default", e, &format!("{}/{}", t.value, t.scale));
            let mut code = o.AEGP_SetWorldType?(h, ae::AEGP_WorldType_8 as _);
            code |= o.AEGP_SetDownsampleFactor?(h, x, y);
            if explicit {
                code |= o.AEGP_SetTime?(h, ae::A_Time { value: 6, scale: 5 })
            }
            let mut picture = null_mut();
            if code == 0 {
                code = r.AEGP_RenderAndCheckoutLayerFrame?(h, None, null_mut(), &mut picture)
            }
            receipt(
                &r,
                picture,
                code,
                &format!("nested {x}x{y} explicit={explicit}"),
            );
            o.AEGP_Dispose?(h);
        }
        Some(())
    }
}

pub(super) unsafe fn draw(
    input: *mut ae::PF_InData,
    event: *mut ae::PF_EventExtra,
    item: Item,
    value: i32,
    draw: u32,
) -> Option<()> {
    // SAFETY: called only from DRAW. The manager and all render options
    // remain in this draw call. A pending request has no world to read.
    unsafe {
        let ui = get::<ae::PF_EffectCustomUISuite2>(
            ae::kPFEffectCustomUISuite,
            ae::kPFEffectCustomUISuiteVersion2 as _,
        )?;
        let manager = get::<ae::AEGP_RenderAsyncManagerSuite1>(
            ae::kAEGPRenderAsyncManagerSuite,
            ae::kAEGPRenderAsyncManagerSuiteVersion1 as _,
        )?;
        let o = get::<ae::AEGP_RenderOptionsSuite4>(
            ae::kAEGPRenderOptionsSuite,
            ae::kAEGPRenderOptionsSuiteVersion4 as _,
        )?;
        let r =
            get::<ae::AEGP_RenderSuite5>(ae::kAEGPRenderSuite, ae::kAEGPRenderSuiteVersion5 as _)?;
        let mut m = null_mut();
        let e = ui.PF_GetContextAsyncManager?(input, event, &mut m);
        record(
            "begin draw",
            e,
            &format!("draw={draw} value={value} manager={}", !m.is_null()),
        );
        if e != 0 || m.is_null() {
            return None;
        }
        for (purpose, quality, guides) in [
            (41, None, false),
            (42, Some(ae::AEGP_ItemQuality_DRAFT), false),
            (43, Some(ae::AEGP_ItemQuality_DRAFT), true),
            (44, Some(ae::AEGP_ItemQuality_BEST), false),
            (45, Some(ae::AEGP_ItemQuality_BEST), true),
        ] {
            let mut h = null_mut();
            let e = o.AEGP_NewFromItem?(owner(), item, &mut h);
            if e != 0 || h.is_null() {
                record("draw options", e, "");
                continue;
            }
            let mut e = o.AEGP_SetWorldType?(h, ae::AEGP_WorldType_8 as _);
            e |= o.AEGP_SetTime?(h, ae::A_Time { value: 0, scale: 1 });
            if let Some(q) = quality {
                e |= o.AEGP_SetRenderQuality?(h, q as _);
                e |= o.AEGP_SetRenderGuideLayers?(h, guides.into());
            }
            if e == 0 {
                for attempt in 1..=if purpose == 41 { 2 } else { 1 } {
                    let mut out = null_mut();
                    let code = manager.AEGP_CheckoutOrRender_ItemFrame_AsyncManager?(
                        m, purpose, h, &mut out,
                    );
                    receipt(
                        &r,
                        out,
                        code,
                        &format!(
                            "draw={draw} value={value} purpose={purpose} attempt={attempt} quality={quality:?} guides={guides}"
                        ),
                    );
                }
            } else {
                record("draw settings", e, "")
            }
            o.AEGP_Dispose?(h);
        }
        Some(())
    }
}

pub(super) unsafe fn depth(i: &ae::PF_InData) -> Option<()> {
    // SAFETY: the channel descriptors and their refs belong to this render.
    // Reuse a ref across three times and release each chunk before the next.
    unsafe {
        let c =
            get::<ae::PF_ChannelSuite1>(ae::kPFChannelSuite1, ae::kPFChannelSuiteVersion1 as _)?;
        let mut n = 0;
        let e = c.PF_GetLayerChannelCount?(i.effect_ref, 0, &mut n);
        record(
            "sequence count",
            e,
            &format!("{n} at={}/{}", i.current_time, i.time_scale),
        );
        if e != 0 {
            return None;
        }
        for idx in 0..n.min(128) {
            let mut reference: ae::PF_ChannelRef = std::mem::zeroed();
            let mut desc: ae::PF_ChannelDesc = std::mem::zeroed();
            let mut found = 0;
            if c.PF_GetLayerChannelIndexedRefAndDesc?(
                i.effect_ref,
                0,
                idx,
                &mut found,
                &mut reference,
                &mut desc,
            ) != 0
                || found == 0
            {
                continue;
            }
            let name: Vec<_> = desc
                .name
                .iter()
                .take_while(|v| **v != 0)
                .map(|v| *v as u8)
                .collect();
            let float = name == b"Z";
            if !float && name != b"ObjectID" {
                continue;
            }
            let tag = i32::from_be_bytes(if float { *b"FLT4" } else { *b"LON4" });
            for shift in [0, -1i32, 1] {
                let Some(t) = shift
                    .checked_mul(i.time_step)
                    .and_then(|d| i.current_time.checked_add(d))
                else {
                    continue;
                };
                let mut chunk: ae::PF_ChannelChunk = std::mem::zeroed();
                let err = c.PF_CheckoutLayerChannel?(
                    i.effect_ref,
                    &mut reference,
                    t,
                    i.time_step,
                    i.time_scale,
                    tag,
                    &mut chunk,
                );
                let label = format!(
                    "{} time={t}/{}",
                    String::from_utf8_lossy(&name),
                    i.time_scale
                );
                record("sequence checkout", err, &label);
                if err != 0 {
                    continue;
                }
                let (w, h, stride) = (chunk.widthL, chunk.heightL, chunk.row_bytesL);
                if (1..=17).contains(&w)
                    && (1..=5).contains(&h)
                    && (w * 4..=65536).contains(&stride)
                    && chunk.dimensionL == 1
                    && chunk.data_type == tag
                    && !chunk.dataPV.is_null()
                {
                    let bits = |off: i32| {
                        chunk
                            .dataPV
                            .cast::<u8>()
                            .add(off as usize)
                            .cast::<i32>()
                            .read_unaligned()
                    };
                    let pair = [bits(0), bits((h - 1) * stride + (w - 1) * 4)];
                    let values = if float {
                        format!("{:?}", pair.map(|v| f32::from_bits(v as u32)))
                    } else {
                        format!("{pair:?}")
                    };
                    record("sequence ends", 0, &format!("{label} {w}x{h} {values}"));
                }
                record(
                    "sequence checkin",
                    c.PF_CheckinLayerChannel?(i.effect_ref, &mut reference, &mut chunk),
                    &label,
                );
            }
        }
        Some(())
    }
}
