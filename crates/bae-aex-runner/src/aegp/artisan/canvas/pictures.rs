//! Pixel descriptors live only while the host's frame mapping is borrowed.
//! Multiple texture checkouts share pixels but have distinct lease handles.

use super::{CURRENT, Handle, Key, Render, ae, bad, ok, with};
use bae_aex_host::canvas::{Draw, Picture};
use bae_aex_host::ipc::FrameLayout;
use std::ptr::null_mut;

pub(super) type World = ae::AEGP_WorldH;
type Buffer = ae::PF_EffectWorld;

pub(in crate::aegp::artisan) struct Pictures {
    target: Box<Buffer>,
    cached: Option<Box<Buffer>>,
    inputs: Vec<(Picture, Buffer)>,
    downsample: [i16; 2],
    lent: Vec<(Key, Box<Buffer>, bool)>,
}

impl Pictures {
    pub(in crate::aegp::artisan) fn new(
        draw: &Draw,
        layout: FrameLayout,
        pixels: &mut [u8],
    ) -> Self {
        let mut world = |p: &Picture, range: std::ops::Range<usize>| {
            crate::host::World {
                width: p.size[0],
                height: p.size[1],
                depth: draw.depth,
                origin: p.origin,
                pixels: &mut pixels[range],
            }
            .layer()
        };
        let target = Box::new(world(&draw.output, layout.output));
        let inputs = draw
            .inputs
            .iter()
            .zip(layout.others)
            .map(|(p, range)| (*p, world(p, range)))
            .collect();
        Self {
            target,
            cached: None,
            inputs,
            downsample: draw.scene.downsample,
            lent: Vec::new(),
        }
    }

    pub(super) fn buffer(&mut self, cached: bool) -> World {
        let world = if cached {
            self.cached.as_deref_mut()
        } else {
            Some(&mut *self.target)
        };
        world.map_or(null_mut(), |w| std::ptr::from_mut(w).cast())
    }

    fn input(&self, index: usize, whole: bool) -> Option<Buffer> {
        self.inputs
            .iter()
            .find(|(p, _)| p.index == index && p.whole == whole)
            .map(|(_, b)| *b)
    }
}

/// Retain pixels only, never pointers into the host mapping. The previous
/// frame stays valid for one render, including its window queries.
pub(in crate::aegp::artisan) struct Previous {
    comp: u32,
    size: [u32; 2],
    origin: [i32; 2],
    depth: bae_aex_host::ipc::Depth,
    view: bae_aex_host::canvas::Viewport,
    pixels: Vec<u8>,
}

impl Previous {
    pub(in crate::aegp::artisan) fn begin(
        draw: &Draw,
        previous: Option<Self>,
        pictures: &mut Pictures,
    ) -> Option<Self> {
        let view = draw.scene.view.clone()?;
        let comp = draw.scene.comp.id;
        let Picture { size, origin, .. } = draw.output;
        let depth = draw.depth;
        if let Some(mut old) = previous
            && old.comp == comp
            && old.depth == depth
            && old.origin == origin
            && old.size == size
            && old.view == view
        {
            pictures.cached = Some(Box::new(
                crate::host::World {
                    width: size[0],
                    height: size[1],
                    depth,
                    origin,
                    pixels: &mut old.pixels,
                }
                .layer(),
            ));
            return Some(old);
        }
        Some(Self {
            comp,
            size,
            origin,
            depth,
            view,
            pixels: Vec::new(),
        })
    }

    pub(in crate::aegp::artisan) fn save(&mut self, output: &[u8]) {
        self.pixels.clear();
        self.pixels.extend_from_slice(output);
    }
}

pub(in crate::aegp) fn borrowed(world: World) -> bool {
    CURRENT.with(|state| {
        let Ok(state) = state.try_borrow() else {
            return true;
        };
        let Some(p) = state.as_ref().and_then(|c| c.pictures.as_ref()) else {
            return false;
        };
        let same = |b: &Buffer| std::ptr::eq(b, world.cast::<Buffer>());
        same(&p.target)
            || p.cached.as_deref().is_some_and(same)
            || p.lent.iter().any(|(_, b, _)| same(b))
    })
}

pub(super) unsafe extern "C" fn destination(
    r: Render,
    comp: ae::AEGP_CompH,
    out: *mut World,
) -> i32 {
    // SAFETY: the suite caller supplies a single result handle.
    let Some(out) = (unsafe { super::fresh(out) }) else {
        return bad();
    };
    with(r, |c| {
        if crate::aegp::comp::id_of(comp) != Some(c.scene.comp.id) {
            return bad();
        }
        let Some(p) = &mut c.pictures else {
            return bad();
        };
        *out = (&raw mut *p.target).cast();
        ok()
    })
}

unsafe fn checkout(r: Render, key: Key, layer: Option<Handle>, hints: u32, out: *mut World) -> i32 {
    // SAFETY: the suite caller supplies a single result handle.
    let Some(out) = (unsafe { super::fresh(out) }) else {
        return bad();
    };
    with(r, |c| {
        let Some(i) = c.index(key) else { return bad() };
        if hints != 0 || layer.is_some_and(|handle| c.handle(i) != Some(handle)) {
            return bad();
        }
        let Some(p) = &mut c.pictures else {
            return bad();
        };
        // An overridden factor must never return the original pixels
        // labelled as a different resolution.
        if p.downsample != c.scene.downsample {
            return bad();
        }
        let Some(input) = p.input(i, layer.is_some()) else {
            return bad();
        };
        let mut world = Box::new(input);
        *out = (&raw mut *world).cast();
        p.lent.push((key, world, true));
        ok()
    })
}

pub(super) unsafe extern "C" fn texture(
    r: Render,
    key: Key,
    hints: u32,
    scale: *mut ae::A_FloatPoint,
    rect: *mut ae::A_FloatRect,
    matrix: *mut ae::A_Matrix3,
    out: *mut World,
) -> i32 {
    if !scale.is_null() || !rect.is_null() || !matrix.is_null() {
        // A transformed request needs different pixels.
        // SAFETY: clear the out handle before rejecting it.
        let _ = unsafe { super::fresh(out) };
        return bad();
    }
    // SAFETY: the suite's writable texture output.
    unsafe { checkout(r, key, None, hints, out) }
}

pub(super) unsafe extern "C" fn dispose(r: Render, key: Key, world: World) -> i32 {
    with(r, |c| {
        let Some(p) = &mut c.pictures else {
            return bad();
        };
        for (owner, buffer, alive) in &mut p.lent {
            if *owner == key && *alive && std::ptr::eq(&**buffer, world.cast::<Buffer>()) {
                *alive = false;
                buffer.data = null_mut();
                return ok();
            }
        }
        bad()
    })
}

pub(super) unsafe extern "C" fn whole(
    r: Render,
    layer: Handle,
    key: Key,
    hints: u32,
    out: *mut World,
) -> i32 {
    // SAFETY: the suite's writable layer output.
    unsafe { checkout(r, key, Some(layer), hints, out) }
}
