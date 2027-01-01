//! Manual editing steps on the two disposable fixture compositions.
use super::*;

pub(super) unsafe fn flags(c: Comp, step: usize) -> Option<()> {
    // SAFETY: edit only the selected layer in the gated BAE Flags comp.
    unsafe {
        let l = get::<ae::AEGP_LayerSuite9>(ae::kAEGPLayerSuite, ae::kAEGPLayerSuiteVersion9 as _)?;
        let s =
            get::<ae::AEGP_StreamSuite6>(ae::kAEGPStreamSuite, ae::kAEGPStreamSuiteVersion6 as _)?;
        let (mut h, mut parent) = (null_mut(), null_mut());
        if l.AEGP_GetActiveLayer?(&mut h) != 0
            || h.is_null()
            || l.AEGP_GetLayerParentComp?(h, &mut parent) != 0
            || parent != c
        {
            return None;
        }
        let flag = if step < 18 {
            ae::AEGP_LayerFlag_NULL_LAYER
        } else {
            ae::AEGP_LayerFlag_SUBLAYERS_RENDER_SEPARATELY
        };
        for after in 0..=u8::from(step != 20) {
            if after == 1 {
                let on = step.is_multiple_of(2);
                let e = l.AEGP_SetLayerFlag?(h, flag as _, on.into());
                record("set layer flag", e, &format!("flag={flag} on={on}"));
            }
            let (mut id, mut ty, mut flags, mut source, mut visible) = (0, 0, 0, 0, 0);
            let f = l.AEGP_GetLayerFlags?(h, &mut flags);
            let a = l.AEGP_GetLayerID?(h, &mut id);
            let b = l.AEGP_GetLayerObjectType?(h, &mut ty);
            let d = l.AEGP_GetLayerSourceItemID?(h, &mut source);
            let v = l.AEGP_IsLayerVideoReallyOn?(h, &mut visible);
            let t = ae::A_Time { value: 0, scale: 1 };
            let mut value: ae::AEGP_StreamVal2 = std::mem::zeroed();
            let mut kind = 0;
            let o = s.AEGP_GetLayerStreamValue?(
                h,
                ae::AEGP_LayerStream_OPACITY as _,
                ae::AEGP_LTimeMode_CompTime as _,
                &t,
                1,
                &mut value,
                &mut kind,
            );
            let opacity = if o == 0 && kind == ae::AEGP_StreamType_OneD as i32 {
                Some(value.one_d)
            } else {
                None
            };
            record(
                "layer flags",
                f,
                &format!(
                    "after={after} id={a}/{id} type={b}/{ty} source={d}/{source} visible={v}/{visible} opacity={o}/{opacity:?} flags={flags:#x} null={} 3d={} chars={}",
                    flags & ae::AEGP_LayerFlag_NULL_LAYER as i32 != 0,
                    flags & ae::AEGP_LayerFlag_LAYER_IS_3D as i32 != 0,
                    flags & ae::AEGP_LayerFlag_SUBLAYERS_RENDER_SEPARATELY as i32 != 0
                ),
            );
        }
    }
    Some(())
}

type Stream = ae::AEGP_StreamRefH;

unsafe fn stream(h: Stream, step: &str, insert: bool) -> Option<()> {
    if h.is_null() {
        record(step, 0, "no stream");
        return None;
    }
    // SAFETY: examine an owned stream. Never use the deleted mask's stream.
    unsafe {
        let s =
            get::<ae::AEGP_StreamSuite6>(ae::kAEGPStreamSuite, ae::kAEGPStreamSuiteVersion6 as _)?;
        let tree = get::<ae::AEGP_DynamicStreamSuite4>(
            ae::kAEGPDynamicStreamSuite,
            ae::kAEGPDynamicStreamSuiteVersion4 as _,
        )?;
        let k = get::<ae::AEGP_KeyframeSuite5>(
            ae::kAEGPKeyframeSuite,
            ae::kAEGPKeyframeSuiteVersion5 as _,
        )?;
        let (mut kind, mut vary, mut index, mut title, mut count) = (0, 0, -1, null_mut(), 0);
        let ty = s.AEGP_GetStreamType?(h, &mut kind);
        if ty != 0 {
            record(step, ty, "no type");
            return None;
        }
        let n = s.AEGP_GetStreamName?(owner(), h, 1, &mut title);
        let name = if n == 0 { text(title) } else { None };
        let v = s.AEGP_CanVaryOverTime?(h, &mut vary);
        let x = tree.AEGP_GetStreamIndexInParent?(h, &mut index);
        let keys = k.AEGP_GetStreamNumKFs?(h, &mut count);
        let t = ae::A_Time { value: 1, scale: 2 };
        let mut val: ae::AEGP_StreamValue2 = std::mem::zeroed();
        let r = s.AEGP_GetNewStreamValue?(
            owner(),
            h,
            ae::AEGP_LTimeMode_CompTime as _,
            &t,
            1,
            &mut val,
        );
        let mut data = String::new();
        if r == 0 {
            if kind == ae::AEGP_StreamType_MASK_ID as i32 {
                data = val.val.mask_id.to_string()
            }
            if kind == ae::AEGP_StreamType_OneD as i32 {
                data = val.val.one_d.to_string()
            }
            s.AEGP_DisposeStreamValue?(&mut val);
        }
        record(
            step,
            r,
            &format!(
                "type={kind} name={n}/{name:?} vary={v}/{vary} value={data} index={x}/{index} keys={keys}/{count}"
            ),
        );
        if insert && keys == 0 && count <= 0 {
            let mut idx = 0;
            let e = k.AEGP_InsertKeyframe?(h, ae::AEGP_LTimeMode_CompTime as _, &t, &mut idx);
            record("insert mask key", e, &format!("{step} index={idx}"));
            if e == 0 {
                record("remove test key", k.AEGP_DeleteKeyframe?(h, idx), step)
            }
        }
        Some(())
    }
}

pub(super) unsafe fn masks(c: Comp, step: usize) -> Option<()> {
    // SAFETY: the named fixture has a solid, two masks and one fill effect.
    // The test never stores borrowed refs across user actions.
    unsafe {
        let m = get::<ae::AEGP_MaskSuite6>(ae::kAEGPMaskSuite, ae::kAEGPMaskSuiteVersion6 as _)?;
        let f =
            get::<ae::AEGP_EffectSuite5>(ae::kAEGPEffectSuite, ae::kAEGPEffectSuiteVersion5 as _)?;
        let s =
            get::<ae::AEGP_StreamSuite6>(ae::kAEGPStreamSuite, ae::kAEGPStreamSuiteVersion6 as _)?;
        let l = layer(c, 0)?;
        let mut count = 0;
        if m.AEGP_GetLayerNumMasks?(l, &mut count) != 0 || count != 2 {
            return None;
        }
        let mut ids = [0; 2];
        for (i, id) in ids.iter_mut().enumerate() {
            let mut h = null_mut();
            if m.AEGP_GetLayerMaskByIndex?(l, i as _, &mut h) != 0 || h.is_null() {
                return None;
            }
            let e = m.AEGP_GetMaskID?(h, id);
            let mut mode = 0;
            let k = m.AEGP_GetMaskMode?(h, &mut mode);
            record("layer mask", e, &format!("{i} id={id} mode={k}/{mode}"));
            if step == 14 && e == 0 {
                let mode = if i == 0 {
                    ae::PF_MaskMode_NONE
                } else {
                    ae::PF_MaskMode_INTERSECT
                };
                record(
                    "set mask mode",
                    m.AEGP_SetMaskMode?(h, mode as _),
                    &format!("id={id} mode={mode}"),
                );
            }
            m.AEGP_DisposeMask?(h);
            if e != 0 {
                return None;
            }
        }
        let h = first_effect(l)?;
        let order = |stage: &str| {
            let mut n = 0;
            let e = f.AEGP_NumEffectMask.unwrap()(h, &mut n);
            let mut items = Vec::new();
            if e == 0 {
                for i in 0..n.min(8) {
                    let mut id = 0;
                    let code = f.AEGP_GetEffectMaskID.unwrap()(h, i, &mut id);
                    items.push((code, id));
                }
            }
            record(stage, e, &format!("count={n} masks={items:?}"));
            n
        };
        let add = |id, at: &str| {
            let mut stream = null_mut();
            let e = f.AEGP_AddEffectMask.unwrap()(h, id, &mut stream);
            record(at, e, &format!("id={id} stream={}", !stream.is_null()));
            if e == 0 { stream } else { null_mut() }
        };
        let release = |h: Stream| {
            if !h.is_null() {
                s.AEGP_DisposeStream.unwrap()(h);
            }
        };
        let n = order("before");
        if step == 12 && n == 0 {
            let a = add(ids[1], "add second");
            let _ = stream(a, "second stream", true);
            release(a);
            let b = add(ids[0], "add first");
            let _ = stream(b, "first stream", true);
            order("both");
            if !b.is_null() {
                record("remove earlier", f.AEGP_RemoveEffectMask?(h, ids[1]), "");
                let _ = stream(b, "surviving stream", false);
            }
            release(b);
        } else if step == 13 && n == 1 {
            let mut out = null_mut();
            let e = f.AEGP_SetEffectMask?(h, 0, ids[1], &mut out);
            record("set effect mask", e, &format!("id={}", ids[1]));
            if e == 0 {
                let _ = stream(out, "replacement", true);
                release(out);
                let a = add(ids[0], "restore first");
                release(a);
                order("restored");
                let duplicate = add(ids[1], "duplicate");
                release(duplicate);
                let invalid = add(-1, "invalid mask id");
                release(invalid);
            }
        }
        order("after");
        f.AEGP_DisposeEffect?(h);
    }
    Some(())
}
