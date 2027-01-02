//! Opaque channel references name a layer and an index, never a plug-in supplied address.
use super::{FrameCall, LayerKind, ae, dispose_handle, handle_for, resolve};
use bae_aex_host::{
    input::{Channel, Sample},
    ipc::LayerDetail,
    service::Op,
};

type Ref = ae::PF_ProgPtr;
const BAD: i32 = ae::PF_Err_BAD_CALLBACK_PARAM as i32;
const UNSUPPORTED: i32 = ae::AEIO_Err_UNSUPPORTED_CALLBACK as i32;

const FLOAT: i32 = i32::from_be_bytes(*b"FLT4");
const LONG: i32 = i32::from_be_bytes(*b"LON4");
const DEPTH: i32 = i32::from_be_bytes(*b"DPTH");
const UNKNOWN: i32 = i32::from_be_bytes(*b"UNKN");

struct Pass {
    name: String,
    semantic: i32,
    ty: i32,
    components: Vec<String>,
}

fn passes(info: &[Channel]) -> Vec<Pass> {
    let names = ["Depth.Z", "Depth", "ZBack"];
    let exact = |name: &str| info.iter().position(|c| c.0.eq_ignore_ascii_case(name));
    let depth = names
        .into_iter()
        .find_map(exact)
        .or_else(|| {
            names.into_iter().find_map(|name| {
                info.iter().position(|c| {
                    let Some(start) = c.0.len().checked_sub(name.len()) else {
                        return false;
                    };
                    c.0.get(..start).is_some_and(|p| p.ends_with('.'))
                        && c.0
                            .get(start..)
                            .is_some_and(|p| p.eq_ignore_ascii_case(name))
                })
            })
        })
        .or_else(|| exact("Z"));
    // AE lists scalar channels in file order before synthetic vectors.
    // ObjectID remains unsigned data, not a semantic OBID channel.
    let mut list = Vec::with_capacity(info.len());
    for (i, c) in info.iter().enumerate() {
        list.push(Pass {
            name: c.0.clone(),
            semantic: if Some(i) == depth { DEPTH } else { UNKNOWN },
            ty: if c.1 == Sample::Uint { LONG } else { FLOAT },
            components: vec![c.0.clone()],
        });
    }
    for c in info.iter().filter(|c| c.1 != Sample::Uint) {
        let Some(prefix) = c.0.strip_suffix(".X") else {
            continue;
        };
        let component = |axis| {
            let name = format!("{prefix}.{axis}");
            info.iter()
                .any(|other| other.0 == name && other.1 != Sample::Uint)
                .then_some(name)
        };
        let Some(y) = component("Y") else { continue };
        let mut components = vec![c.0.clone(), y];
        if let Some(z) = component("Z") {
            components.push(z);
        }
        list.push(Pass {
            name: format!(
                "{prefix}.{}",
                if components.len() == 3 { "XYZ" } else { "XY" }
            ),
            semantic: UNKNOWN,
            ty: FLOAT,
            components,
        });
    }
    list
}

/// Read native planes directly into the plug-in's interleaved output.
/// Keep every integer bit, including values not representable in f32.
fn convert(planes: &[Channel], map: &[u8], ty: i32) -> Option<Box<[u8]>> {
    let size = planes.first()?.2;
    if size.contains(&0) || planes.len() > 3 || !matches!(ty, FLOAT | LONG) {
        return None;
    }
    let n = (size[0] as usize).checked_mul(size[1] as usize)?;
    let stride = 4 * planes.len();
    let len = n.checked_mul(stride)?;
    if len > 512 << 20 || planes.iter().any(|p| p.2 != size) {
        return None;
    }
    // macOS rounds POSIX shared memory up to a page. Keep padding out of
    // the plug-in's handle, including on the single-plane fast path.
    let payload = n.checked_mul(planes.iter().map(|d| d.1.bytes()).sum::<usize>())?;
    let map = map.get(..payload)?;
    if planes.len() == 1
        && matches!(
            (planes[0].1, ty),
            (Sample::Float, FLOAT) | (Sample::Uint, LONG)
        )
    {
        return Some(map.into());
    }
    let mut out = super::zeroed(len)?;
    let mut input = map;
    for (i, plane) in planes.iter().enumerate() {
        let width = plane.1.bytes();
        let (src, rest) = input.split_at(n * width);
        input = rest;
        for (in_sample, pixel) in src.chunks_exact(width).zip(out.chunks_exact_mut(stride)) {
            let dst = &mut pixel[i * 4..i * 4 + 4];
            let f = match plane.1 {
                Sample::Half => half::f16::from_ne_bytes(in_sample.try_into().ok()?).to_f32(),
                Sample::Float => f32::from_ne_bytes(in_sample.try_into().ok()?),
                Sample::Uint if ty == LONG => {
                    dst.copy_from_slice(in_sample);
                    continue;
                }
                Sample::Uint => u32::from_ne_bytes(in_sample.try_into().ok()?) as f32,
            };
            dst.copy_from_slice(&if ty == LONG {
                (f as i32).to_ne_bytes()
            } else {
                f.to_ne_bytes()
            });
        }
    }
    Some(out)
}

#[derive(Default)]
pub(super) struct Channels {
    lists: Vec<(u32, Vec<Pass>)>,
    live: Vec<Given>,
}

struct Given(ae::PF_Handle, ae::PF_ChannelRef);

impl Drop for Given {
    fn drop(&mut self) {
        // SAFETY: returned by handle_for, checked in or abandoned at frame end.
        unsafe { dispose_handle(self.0) }
    }
}

fn list(frame: &mut FrameCall, param: i32) -> Result<(u32, &[Pass]), i32> {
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
    // A speculative frame may contain the previous frame's layer facts.
    // Ask for an evaluated frame before lending any sequence pixels.
    if footage.exr.as_ref().is_some_and(|s| s.frame.is_some()) && frame.ahead {
        frame.tells_of_now();
        return Err(UNSUPPORTED);
    }
    let lists = &mut frame.channels.lists;
    if let Some(place) = lists.iter().position(|p| p.0 == id) {
        return Ok((id, &lists[place].1));
    }
    let (data, _) = crate::general::service(
        Op::Read,
        "input/channels",
        serde_json::json!([id, null, []]),
    )?;
    let desc: Vec<Channel> = serde_json::from_value(data).map_err(|_| BAD)?;
    lists.push((id, passes(&desc)));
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
            list.iter().position(|d| d.semantic == key)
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
            out.channel_type = d.semantic;
            out.data_type = d.ty;
            out.dimension = d.components.len() as i32;
            out.name.fill(0);
            for (dst, src) in out.name.iter_mut().take(63).zip(d.name.bytes()) {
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
        let (Ok(id), Ok(index)) = (u32::try_from(h.opaque[0]), usize::try_from(h.opaque[1])) else {
            return BAD;
        };
        if h.opaque[2..].iter().any(|&v| v != 0) {
            return BAD;
        }
        if !matches!(ty, FLOAT | LONG) {
            return crate::gaps::refused(UNSUPPORTED);
        }
        let Some(pass) = frame
            .channels
            .lists
            .iter()
            .find(|p| p.0 == id)
            .and_then(|p| p.1.get(index))
        else {
            return BAD;
        };
        let names = pass.components.clone();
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
        let at = if !now && sequence().is_some() {
            let at = frame.when.layer.to_comp(f64::from(time) / f64::from(scale));
            if frame.then_at(at, "PF_CheckoutLayerChannel", id).is_none() {
                return UNSUPPORTED;
            }
            Some(at)
        } else {
            None
        };
        let (data, Some(map)) = (match crate::general::service(
            Op::Frame,
            "input/channels",
            serde_json::json!([id, at, names]),
        ) {
            Ok(reply) => reply,
            Err(e) => return crate::gaps::refused(e),
        }) else {
            return BAD;
        };
        let planes = serde_json::from_value::<Vec<Channel>>(data)
            .ok()
            .filter(|list| list.iter().map(|p| &p.0).eq(names.iter()));
        let pixels = planes.as_ref().and_then(|list| convert(list, &map, ty));
        // The channel handle owns its copy. Release the file mapping now, even
        // for a malformed answer, rather than retaining it until the next render.
        if let Err(e) = map.submit(serde_json::Value::Null) {
            return crate::gaps::refused(e);
        }
        let (Some(list), Some(bytes)) = (planes, pixels) else {
            return BAD;
        };
        let [w, hgt] = list[0].2;
        let dimension = list.len() as i32;
        let handle = handle_for(bytes);
        frame.channels.live.push(Given(handle, h));
        chunk.write(ae::PF_ChannelChunk {
            channel_ref: h,
            widthL: w as i32,
            heightL: hgt as i32,
            dimensionL: dimension,
            row_bytesL: w as i32 * dimension * 4,
            data_type: ty,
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
        let Some(i) = live.iter().position(|v| {
            v.0 == out.dataH && v.1.opaque == h.opaque && out.channel_ref.opaque == h.opaque
        }) else {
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

#[test]
fn listed_channels_keep_file_order_and_append_only_complete_vectors() {
    let source = |name: &str, ty| Channel(name.into(), ty, [17, 5]);
    let list = passes(&[
        source("Z", Sample::Float),
        source("ObjectID", Sample::Uint),
        source("N.X", Sample::Half),
        source("N.Z", Sample::Float),
        source("N.Y", Sample::Float),
        source("Flow.X", Sample::Float),
        source("Flow.Y", Sample::Uint),
    ]);
    assert_eq!(list.len(), 8);
    assert_eq!((list[0].semantic, list[0].ty), (DEPTH, FLOAT));
    assert_eq!((list[1].semantic, list[1].ty), (UNKNOWN, LONG));
    assert_eq!(list[7].name, "N.XYZ");
    assert_eq!(list[7].components, ["N.X", "N.Y", "N.Z"]);
}

#[test]
fn native_planes_keep_bits_and_interleave_without_reading_past_a_truncated_mapping() {
    let x = Channel("V.X".into(), Sample::Half, [2, 1]);
    let y = Channel("V.Y".into(), Sample::Float, [2, 1]);
    let vector = [x, y];
    let mut raw = [half::f16::ONE, half::f16::from_f32(-2.5)]
        .map(half::f16::to_ne_bytes)
        .concat();
    raw.extend([3f32, 4.75].map(f32::to_ne_bytes).concat());
    assert_eq!(
        convert(&vector, &raw, FLOAT).unwrap().as_ref(),
        [1f32, 3., -2.5, 4.75].map(f32::to_ne_bytes).concat()
    );
    assert_eq!(
        convert(&vector, &raw, LONG).unwrap().as_ref(),
        [1i32, 3, -2, 4].map(i32::to_ne_bytes).concat()
    );
    assert!(convert(&vector, &raw[..raw.len() - 1], FLOAT).is_none());
    let id = [Channel("ID".into(), Sample::Uint, [2, 1])];
    let bits = [0x7fff_ffffu32, 0xffff_ff01].map(u32::to_ne_bytes).concat();
    assert_eq!(convert(&id, &bits, LONG).unwrap().as_ref(), bits);
    assert!(convert(&id, &bits, 0).is_none());
    assert!(convert(&[], &[], FLOAT).is_none());
}

#[test]
fn channel_handles_exclude_shared_memory_page_padding() {
    let mut page = vec![0xa5; 16_384];
    let ids = [Channel("ObjectID".into(), Sample::Uint, [17, 5])];
    let size = 17 * 5 * 4;
    page[..size].fill(0);
    assert_eq!(convert(&ids, &page, LONG).unwrap().as_ref(), &page[..size]);
    assert!(convert(&ids, &page[..size - 1], LONG).is_none());
    let vector = [
        Channel("N.X".into(), Sample::Float, [17, 5]),
        Channel("N.Y".into(), Sample::Float, [17, 5]),
    ];
    page[size..2 * size].fill(0);
    assert_eq!(
        convert(&vector, &page, FLOAT).unwrap().as_ref(),
        &page[..2 * size]
    );
    assert!(convert(&vector, &page[..2 * size - 1], FLOAT).is_none());
}
