//! Renderer-owned receipts retain graph identities, never image pointers.

use super::{ACTIVE, Canvas, Handle, Key, Render, World, ae, bad, fresh, ok, texture, whole, with};
use crate::aegp::artisan::{Instance, token};
use std::cell::RefCell;
use std::collections::HashMap;

pub(super) type Receipt = ae::AEGP_RenderReceiptH;
const ALL: i16 = ae::AEGP_RenderNumEffects_ALL_EFFECTS as i16;

#[derive(Clone, Copy)]
struct Stamp {
    owner: Instance,
    comp: u32,
    layer: u32,
    keys: [Option<u64>; 2],
    bits: u8,
    scale: [i16; 2],
    roi: bae_aex_host::ipc::Rect,
    effects: i16,
    whole: bool,
}

thread_local! {
    static ISSUED: RefCell<HashMap<Receipt, Stamp>> = RefCell::new(HashMap::new());
}

pub(in crate::aegp::artisan) fn retire(owner: Instance) {
    ISSUED.with_borrow_mut(|issued| issued.retain(|_, stamp| stamp.owner != owner));
}

fn stamp(c: &Canvas, key: Key, requested: i16, placed: bool) -> Option<Stamp> {
    let owner = ACTIVE.get().i;
    let layer = c.scene.layers.get(c.index(key)?)?;
    let count = if requested == ALL {
        layer.effects
    } else {
        requested
    };
    if owner.is_null() || !(0..=layer.effects).contains(&count) {
        return None;
    }
    Some(Stamp {
        owner,
        layer: layer.info.id,
        comp: c.scene.comp.id,
        keys: layer.keys,
        scale: c.scene.downsample,
        bits: c.scene.bits,
        roi: c.scene.roi,
        effects: count,
        whole: placed,
    })
}

fn remember(stamp: Stamp) -> Receipt {
    let id = token();
    ISSUED.with_borrow_mut(|issued| issued.insert(id, stamp));
    id
}

pub(super) unsafe extern "C" fn issue(r: Render, k: Key, effects: i16, out: *mut Receipt) -> i32 {
    // SAFETY: the suite's writable receipt handle.
    let Some(out) = (unsafe { fresh(out) }) else {
        return bad();
    };
    with(r, |c| {
        let Some(s) = stamp(c, k, effects, false) else {
            return bad();
        };
        if s.keys[0].is_none() {
            return bad();
        }
        *out = remember(s);
        ok()
    })
}

// Canvas 4 and 5 expose complete renders only. Their calling convention
// omits the effect count rather than passing ALL in a reserved argument.
pub(super) unsafe extern "C" fn validate_all(
    r: Render,
    k: Key,
    receipt: Receipt,
    geometry: u8,
    out: *mut ae::AEGP_RenderReceiptStatus,
) -> i32 {
    // SAFETY: identical handles and writable status to validate.
    unsafe { validate(r, k, receipt, geometry, ALL, out) }
}

pub(super) unsafe extern "C" fn validate(
    r: Render,
    k: Key,
    receipt: Receipt,
    geometry: u8,
    effects: i16,
    out: *mut ae::AEGP_RenderReceiptStatus,
) -> i32 {
    // SAFETY: writable status, left invalid on a rejected token.
    let Some(out) = (unsafe { fresh(out) }) else {
        return bad();
    };
    *out = ae::AEGP_RenderReceiptStatus_INVALID as _;
    let Some(old) = ISSUED.with_borrow(|issued| issued.get(&receipt).copied()) else {
        return bad();
    };
    with(r, |c| {
        let Some(new) = stamp(c, k, effects, old.whole) else {
            return bad();
        };
        if old.owner != new.owner {
            return bad();
        }
        let placed = geometry != 0 || old.whole;
        if old.comp == new.comp
            && old.layer == new.layer
            && old.keys[0] == new.keys[0]
            && old.bits == new.bits
            && old.scale == new.scale
            && old.roi == new.roi
            && (!placed || (old.keys[1].is_some() && old.keys[1] == new.keys[1]))
            && old.effects <= new.effects
        {
            *out = if old.effects == new.effects {
                ae::AEGP_RenderReceiptStatus_VALID as _
            } else {
                ae::AEGP_RenderReceiptStatus_VALID_BUT_INCOMPLETE as _
            };
        }
        ok()
    })
}

pub(super) unsafe extern "C" fn release(receipt: Receipt) -> i32 {
    ISSUED.with_borrow_mut(|issued| {
        if issued
            .get(&receipt)
            .is_some_and(|s| s.owner == ACTIVE.get().i)
        {
            issued.remove(&receipt);
            ok()
        } else {
            bad()
        }
    })
}

unsafe fn render(
    r: Render,
    k: Key,
    effects: i16,
    placed: bool,
    out: *mut Receipt,
    dst: *mut World,
    draw: impl FnOnce() -> i32,
) -> i32 {
    // SAFETY: both result slots belong to this call. Clear them before
    // checking the request so a failed draw never returns an old lease.
    let (Some(out), Some(_)) = (unsafe { (fresh(out), fresh(dst)) }) else {
        return bad();
    };
    let mut pending = None;
    let code = with(r, |c| {
        let Some(s) = stamp(c, k, effects, placed) else {
            return bad();
        };
        // The current graph supplies the complete effect chain only.
        if s.effects != c.scene.layers[c.index(k).unwrap()].effects
            || s.keys[usize::from(placed)].is_none()
        {
            return bad();
        }
        pending = Some(s);
        ok()
    });
    let Some(s) = pending else { return code };
    let code = draw();
    if code == ok() {
        *out = remember(s)
    }
    code
}

pub(super) unsafe extern "C" fn texture_receipt_all(
    r: Render,
    k: Key,
    hints: u32,
    scale: *mut ae::A_FloatPoint,
    rect: *mut ae::A_FloatRect,
    matrix: *mut ae::A_Matrix3,
    out: *mut Receipt,
    dst: *mut World,
) -> i32 {
    // SAFETY: only the effect count differs from the later texture API.
    unsafe { texture_receipt(r, k, hints, ALL, scale, rect, matrix, out, dst) }
}

pub(super) unsafe extern "C" fn texture_receipt(
    r: Render,
    k: Key,
    hints: u32,
    effects: i16,
    scale: *mut ae::A_FloatPoint,
    rect: *mut ae::A_FloatRect,
    matrix: *mut ae::A_Matrix3,
    out: *mut Receipt,
    dst: *mut World,
) -> i32 {
    // SAFETY: the suite's texture arguments and two writable handle slots.
    unsafe {
        render(r, k, effects, false, out, dst, || {
            texture(r, k, hints, scale, rect, matrix, dst)
        })
    }
}

pub(super) unsafe extern "C" fn layer_receipt(
    r: Render,
    layer: Handle,
    k: Key,
    hints: u32,
    out: *mut Receipt,
    dst: *mut World,
) -> i32 {
    // SAFETY: the suite's whole-layer arguments and two writable handle slots.
    unsafe { render(r, k, ALL, true, out, dst, || whole(r, layer, k, hints, dst)) }
}
