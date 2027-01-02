//! Opaque channel references name a layer and an index, never a plug-in supplied address.
use super::{FrameCall, LayerKind, ae, dispose_handle, handle_for, resolve};
use bae_aex_host::{
    general::{Channel, Question},
    ipc::LayerDetail,
};

type Ref = ae::PF_ProgPtr;
const BAD: i32 = ae::PF_Err_BAD_CALLBACK_PARAM as i32;
const UNSUPPORTED: i32 = ae::AEIO_Err_UNSUPPORTED_CALLBACK as i32;

#[derive(Default)]
pub(super) struct Channels {
    lists: Vec<(u32, Vec<Channel>)>,
    live: Vec<Given>,
}

struct Given(ae::PF_Handle, ae::PF_ChannelRef);

impl Drop for Given {
    fn drop(&mut self) {
        // SAFETY: returned by handle_for, checked in or abandoned at frame end.
        unsafe { dispose_handle(self.0) }
    }
}

fn list(frame: &mut FrameCall, param: i32) -> Result<(u32, &[Channel]), i32> {
    let index = usize::try_from(param).map_err(|_| BAD)?;
    let own = frame.own_layer(index);
    let id = if own {
        frame.when.layer.id
    } else {
        frame.layer_id(index).ok_or(BAD)?
    };
    let slot = frame.slot(id);
    let layer = if own {
        Some(&frame.when.layer)
    } else {
        slot.map(|s| &s.when.layer)
    };
    if layer.is_some_and(|l| l.solid || l.kind != LayerKind::Av) {
        return Ok((id, &[]));
    }
    let Some(facts) = slot.and_then(|s| s.facts.as_ref()) else {
        frame.want_layers(LayerDetail::Facts);
        return Err(UNSUPPORTED);
    };
    let Some(footage) = facts.source.as_ref().and_then(|s| s.footage.as_ref()) else {
        return Ok((id, &[]));
    };
    if footage.exr.is_none() {
        return if super::auxiliary_format(&footage.file) {
            Err(UNSUPPORTED)
        } else {
            Ok((id, &[]))
        };
    }
    let scale = frame.when.scale;
    let lists = &mut frame.channels.lists;
    if let Some(place) = lists.iter().position(|p| p.0 == id) {
        return Ok((id, &lists[place].1));
    }
    let q = Question::Channels(id, true, scale, None);
    let (desc, _) = crate::general::channels(q).ok_or(UNSUPPORTED)?;
    lists.push((id, desc));
    Ok((id, &lists.last().unwrap().1))
}

unsafe extern "C" fn count(r: Ref, param: i32, out: *mut i32) -> i32 {
    // SAFETY: the command's effect reference and plug-in's output.
    unsafe {
        let Some(out) = out.as_mut() else { return BAD };
        *out = 0;
        match resolve(r)
            .as_mut()
            .and_then(|c| c.frame.as_mut())
            .ok_or(UNSUPPORTED)
            .and_then(|f| list(f, param))
        {
            Ok((_, channels)) => *out = channels.len() as i32,
            Err(e) => return crate::gaps::refused_for(e, "PF_GetLayerChannelCount"),
        }
    }
    0
}

unsafe extern "C" fn find<const TYPED: bool>(
    r: Ref,
    param: i32,
    key: i32,
    found: *mut ae::PF_Boolean,
    reference: *mut ae::PF_ChannelRef,
    desc: *mut ae::PF_ChannelDesc,
) -> i32 {
    // SAFETY: the host's command and the plug-in's output slots.
    unsafe {
        let Some(found) = found.as_mut() else {
            return BAD;
        };
        *found = 0;
        let absent = if TYPED { 0 } else { UNSUPPORTED };
        if !reference.is_null() {
            reference.write_bytes(0, 1);
        }
        if !desc.is_null() {
            desc.write_bytes(0, 1);
        }
        let (id, list) = match resolve(r)
            .as_mut()
            .and_then(|c| c.frame.as_mut())
            .ok_or(UNSUPPORTED)
            .and_then(|f| list(f, param))
        {
            Ok(p) => p,
            Err(e) => {
                return crate::gaps::refused_for(
                    e,
                    if TYPED {
                        "PF_GetLayerChannelTypedRefAndDesc"
                    } else {
                        "PF_GetLayerChannelIndexedRefAndDesc"
                    },
                );
            }
        };
        let index = if TYPED {
            list.iter().position(|d| d.1 == key)
        } else {
            usize::try_from(key).ok()
        };
        let Some((index, d)) = index.and_then(|i| Some((i, list.get(i)?))) else {
            // AE 26.2.1 distinguishes an EXR index past the last plane
            // from a layer without a channel provider (9985).
            return if TYPED || list.is_empty() {
                absent
            } else {
                ae::AEIO_Err_PARSING as i32
            };
        };
        if let Some(h) = reference.as_mut() {
            h.opaque = [
                id as ae::A_intptr_t,
                index as ae::A_intptr_t,
                0,
                0,
                0,
                0,
                0,
                0,
            ];
        }
        if let Some(out) = desc.as_mut() {
            out.channel_type = d.1;
            out.data_type = d.2;
            out.dimension = d.3;
            out.name.fill(0);
            for (dst, src) in out.name.iter_mut().take(63).zip(d.0.bytes()) {
                *dst = src as _;
            }
        }
        *found = 1;
    }
    0
}

unsafe extern "C" fn checkout(
    r: Ref,
    reference: ae::PF_ChannelRefPtr,
    time: i32,
    _: i32,
    scale: u32,
    ty: i32,
    chunk: *mut ae::PF_ChannelChunk,
) -> i32 {
    // SAFETY: copy the reference before writing the chunk, which may contain it.
    unsafe {
        let Some(h) = reference.as_ref().copied() else {
            return BAD;
        };
        if chunk.is_null() || scale == 0 {
            return BAD;
        }
        chunk.write(std::mem::zeroed());
        let Some(frame) = resolve(r).as_mut().and_then(|c| c.frame.as_mut()) else {
            return BAD;
        };
        let (id, index) = (h.opaque[0] as u32, h.opaque[1] as usize);
        let now = frame.is_now(time, scale);
        let sequence = || {
            frame
                .slot(id)?
                .facts
                .as_ref()?
                .source
                .as_ref()?
                .footage
                .as_ref()?
                .exr
                .as_ref()?
                .frame
        };
        let q =
            if !now && sequence().is_some() && std::env::var_os("BAE_AEX_CHANNEL_TIME").is_some() {
                let at = frame.when.layer.to_comp(f64::from(time) / f64::from(scale));
                // Ask the renderer to evaluate expressions, time remapping and loop bounds.
                // A missing second must not silently return the current EXR.
                if frame.then_at(at, "PF_CheckoutLayerChannel", id).is_none() {
                    return UNSUPPORTED;
                }
                Question::ChannelsAt(id, at, frame.when.scale, index, ty)
            } else {
                Question::Channels(id, now, frame.when.scale, Some((index, ty)))
            };
        let Some((list, Some(map))) = crate::general::channels(q) else {
            return crate::gaps::refused(UNSUPPORTED);
        };
        let Some(Channel(_, _, data_type, dimension, [w, hgt])) = list.first() else {
            return BAD;
        };
        let handle = handle_for(map.to_vec().into_boxed_slice());
        frame.channels.live.push(Given(handle, h));
        chunk.write(ae::PF_ChannelChunk {
            channel_ref: h,
            widthL: *w as i32,
            heightL: *hgt as i32,
            dimensionL: *dimension,
            row_bytesL: *w as i32 * *dimension * 4,
            data_type: *data_type,
            dataH: handle,
            dataPV: (*handle).cast(),
        });
    }
    0
}

unsafe extern "C" fn checkin(
    r: Ref,
    reference: ae::PF_ChannelRefPtr,
    chunk: *mut ae::PF_ChannelChunk,
) -> i32 {
    // SAFETY: inspect only the command and slots. Only a matching live checkout is dropped.
    unsafe {
        let Some(h) = reference.as_ref().copied() else {
            return BAD;
        };
        let (Some(frame), Some(out)) = (
            resolve(r).as_mut().and_then(|c| c.frame.as_mut()),
            chunk.as_mut(),
        ) else {
            return BAD;
        };
        let live = &mut frame.channels.live;
        let Some(i) = live
            .iter()
            .position(|v| v.0 == out.dataH && v.1.opaque == h.opaque)
        else {
            return BAD;
        };
        live.swap_remove(i);
        *out = std::mem::zeroed();
    }
    0
}

pub(super) const SUITE: ae::PF_ChannelSuite1 = ae::PF_ChannelSuite1 {
    PF_GetLayerChannelCount: Some(count),
    PF_GetLayerChannelIndexedRefAndDesc: Some(find::<false>),
    PF_GetLayerChannelTypedRefAndDesc: Some(find::<true>),
    PF_CheckoutLayerChannel: Some(checkout),
    PF_CheckinLayerChannel: Some(checkin),
};
