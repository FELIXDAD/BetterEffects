//! Per-frame contexts refer to persistent Layer suite handles.
use super::{Canvas, Render, ae, bad, ok, output, with};
use crate::aegp::idle;
use bae_aex_host::canvas::Layer;
use bae_aex_host::ipc::FrameTime;

pub(super) type Key = ae::AEGP_RenderLayerContextH;
pub(super) type Handle = ae::AEGP_LayerH;
pub(super) type Time = ae::A_Time;
pub(super) type Matrix = ae::A_Matrix4;

impl Canvas {
    pub(super) fn index(&self, key: Key) -> Option<usize> {
        self.keys.iter().position(|&k| k == key)
    }

    fn layer(&self, key: Key) -> Option<&Layer> {
        self.scene.layers.get(self.index(key)?)
    }

    pub(super) fn handle(&self, index: usize) -> Option<Handle> {
        let l = self.scene.layers.get(index)?;
        let [scale, step] = self.scene.comp.frame_rate;
        if scale == 0 || !l.info.stretch.is_normal() {
            return None;
        }
        let seconds = l
            .info
            .to_layer(f64::from(self.scene.time) / f64::from(scale));
        let flags = (i32::from(l.active) * ae::AEGP_LayerFlag_VIDEO_ACTIVE as i32)
            | (i32::from(l.info.three_d) * ae::AEGP_LayerFlag_LAYER_IS_3D as i32);
        Some(idle::keep(idle::IdleLayer {
            when: crate::host::When {
                at: FrameTime {
                    time: (seconds * f64::from(scale)).round() as i32,
                    step: (f64::from(step) / l.info.stretch).round() as i32,
                    scale,
                },
                layer: l.info,
                linear: false,
                scale: 1.0 / f64::from(self.scene.downsample[0].max(1)),
                asked: Some(self.scene.roi),
            },
            comp: self.scene.comp.id,
            index: index.try_into().ok()?,
            flags,
            label: 0,
        }))
    }
}

pub(super) unsafe extern "C" fn nth_layer(r: Render, index: i32, out: *mut Key) -> i32 {
    // SAFETY: a single output handle.
    unsafe {
        output(r, out, |c| {
            let bin = c.scene.bins.get(c.scene.current)?;
            c.keys.get(*bin.layers.get(index as usize)?).copied()
        })
    }
}

pub(super) unsafe extern "C" fn layer_handle<const TOP: bool>(
    r: Render,
    key: Key,
    out: *mut Handle,
) -> i32 {
    // SAFETY: a single output handle.
    unsafe {
        output(r, out, |c| {
            let i = c.index(key)?;
            c.handle(if TOP {
                c.layer(key)?.parent.map_or(i, |p| p.0)
            } else {
                i
            })
        })
    }
}

pub(super) unsafe extern "C" fn sublayer(
    r: Render,
    key: Key,
    out: *mut Handle,
    part: *mut i32,
) -> i32 {
    if part.is_null() || out.is_null() {
        return bad();
    }
    with(r, |c| {
        let Some(i) = c.index(key) else { return bad() };
        let (top, sub) = c.scene.layers[i].parent.unwrap_or((i, -1));
        let Some(handle) = c.handle(top) else {
            return bad();
        };
        // SAFETY: the suite caller provides two distinct writable outputs.
        unsafe {
            out.write(handle);
            part.write(sub);
        }
        ok()
    })
}

pub(super) unsafe extern "C" fn matte(r: Render, key: Key, out: *mut Key) -> i32 {
    // SAFETY: a single context output. No matte is a valid result.
    unsafe {
        output(r, out, |c| match c.layer(key)?.matte {
            Some(i) => c.keys.get(i).copied(),
            None => Some(std::ptr::null_mut()),
        })
    }
}

unsafe fn sample<T>(
    r: Render,
    key: Key,
    at: *const Time,
    out: *mut T,
    get: impl Fn(&Layer, Time) -> Option<T>,
) -> i32 {
    // SAFETY: copy first, allowing in-place time conversion.
    let Some(t) = (unsafe { at.as_ref() }).copied() else {
        return bad();
    };
    // SAFETY: the caller passes the corresponding typed output.
    unsafe {
        output(r, out, |c| {
            let scale = c.scene.comp.frame_rate[0];
            // Never answer another sample's query with this frame's geometry.
            if scale == 0
                || t.scale == 0
                || i64::from(t.value) * i64::from(scale)
                    != i64::from(c.scene.time) * i64::from(t.scale)
            {
                return None;
            }
            get(c.layer(key)?, t)
        })
    }
}

pub(super) unsafe extern "C" fn to_world(
    r: Render,
    k: Key,
    at: *const Time,
    out: *mut Matrix,
) -> i32 {
    // SAFETY: the same arguments as the 2D/3D variant.
    unsafe { placement(r, k, at, 0, out) }
}

pub(super) unsafe extern "C" fn placement(
    r: Render,
    k: Key,
    at: *const Time,
    flat: u8,
    out: *mut Matrix,
) -> i32 {
    // SAFETY: the suite's time and writable matrix.
    unsafe {
        sample(r, k, at, out, |l, _| {
            let full = l.info.to_world;
            let mat = if flat != 0 { l.flat.or(full) } else { full }?;
            Some(Matrix { mat })
        })
    }
}

pub(super) unsafe extern "C" fn bounds(
    r: Render,
    k: Key,
    at: *const Time,
    out: *mut ae::A_LegacyRect,
) -> i32 {
    // SAFETY: the suite's time and writable rectangle.
    unsafe {
        sample(r, k, at, out, |l, _| {
            let [a, b, x, y] = l.info.bounds;
            if x <= a || y <= b {
                return None;
            }
            Some(ae::A_LegacyRect {
                left: (a.floor() as i32).try_into().ok()?,
                top: (b.floor() as i32).try_into().ok()?,
                right: (x.ceil() as i32).try_into().ok()?,
                bottom: (y.ceil() as i32).try_into().ok()?,
            })
        })
    }
}

pub(super) unsafe extern "C" fn opacity(r: Render, k: Key, at: *const Time, out: *mut f64) -> i32 {
    // SAFETY: the suite's time and writable scalar.
    unsafe { sample(r, k, at, out, |l, _| Some(f64::from(l.opacity))) }
}

pub(super) unsafe extern "C" fn active(r: Render, k: Key, at: *const Time, out: *mut u8) -> i32 {
    // SAFETY: the suite's time and writable Boolean.
    unsafe { sample(r, k, at, out, |l, _| Some(l.active.into())) }
}

pub(super) unsafe extern "C" fn mapped(r: Render, k: Key, at: *const Time, out: *mut Time) -> i32 {
    // SAFETY: the suite's input and output time.
    unsafe {
        sample(r, k, at, out, |l, t| {
            let value = (l.source_time * f64::from(t.scale)).round();
            (value >= f64::from(i32::MIN) && value <= f64::from(i32::MAX)).then_some(Time {
                value: value as i32,
                scale: t.scale,
            })
        })
    }
}

pub(super) unsafe extern "C" fn effects(r: Render, key: Key, out: *mut i16) -> i32 {
    // SAFETY: a writable count.
    // AE reports ALL_EFFECTS when there is no separate software pass.
    unsafe {
        output(r, out, |c| {
            let n = c.layer(key)?.effects;
            Some(if n == 0 {
                ae::AEGP_RenderNumEffects_ALL_EFFECTS as i16
            } else {
                n
            })
        })
    }
}

pub(super) unsafe extern "C" fn flatten(r: Render, key: Key, out: *mut u8) -> i32 {
    // SAFETY: a writable Boolean.
    unsafe { output(r, out, |c| Some(c.layer(key)?.flatten.into())) }
}
