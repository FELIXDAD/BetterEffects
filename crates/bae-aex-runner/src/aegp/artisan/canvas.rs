//! Frame-local Canvas callbacks. Only the renderer's own active token
//! grants access. Group changes stay local to the current frame.

use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use after_effects_sys as ae;
use bae_aex_host::canvas::{Progress, Scene};

use super::super::{STUB_SLOTS, Stub, by_name};
use super::{ACTIVE, Render, bad, fresh, ok};

mod layers;
mod pictures;
mod view;
pub(super) use view::attach;
use view::*;
pub(in crate::aegp) mod query;
pub(super) mod receipts;
use layers::*;
pub(in crate::aegp) use pictures::borrowed;
use pictures::*;
pub(super) use pictures::{Pictures, Previous};
use receipts::*;

struct Canvas {
    window: ae::AEGP_PlatformWindowRef,
    private: Option<query::Private>,
    procs: Option<ae::PR_InteractiveDrawProcs>,
    keys: Vec<ae::AEGP_RenderLayerContextH>,
    pictures: Option<Pictures>,
    query: Option<Box<bae_aex_host::canvas::Transform>>,
    query_written: bool,
    scene: Scene,
    progress: Progress,
    sent: Option<Instant>,
    report: Option<u64>,
    cancelled: bool,
}

thread_local! {
    static CURRENT: RefCell<Option<Canvas>> = const { RefCell::new(None) };
}

pub(super) struct Scope(Option<Canvas>);

impl Scope {
    pub(super) fn install(scene: Scene, pictures: Option<Pictures>) -> Self {
        Self(CURRENT.replace(Some(Canvas {
            window: std::ptr::null_mut(),
            private: None,
            procs: None,
            keys: (0..scene.layers.len()).map(|_| super::token()).collect(),
            pictures,
            query: None,
            query_written: false,
            scene,
            progress: Progress::default(),
            sent: None,
            report: None,
            cancelled: false,
        })))
    }
}

impl Drop for Scope {
    fn drop(&mut self) {
        if let Some(key) = CURRENT.replace(self.0.take()).and_then(|c| c.report) {
            crate::general::progress(bae_aex_host::windows::Progress::End(key));
        }
    }
}

// Keep one copy of the token and borrow checks for every suite entry.
// The callback only visits this thread's canvas, never a pointer from a guest.
#[inline(never)]
fn access(
    key: *mut c_void,
    expected: *mut c_void,
    visit: &mut dyn FnMut(&mut Canvas) -> i32,
) -> i32 {
    if key.is_null() || key != expected {
        return bad();
    }
    CURRENT.with(|state| {
        let Ok(mut state) = state.try_borrow_mut() else {
            return bad();
        };
        state.as_mut().map_or_else(bad, visit)
    })
}

fn with(r: Render, mut visit: impl FnMut(&mut Canvas) -> i32) -> i32 {
    access(r.cast(), ACTIVE.get().r.cast(), &mut visit)
}

unsafe fn output<T>(r: Render, out: *mut T, get: impl Fn(&Canvas) -> Option<T>) -> i32 {
    // SAFETY: caller supplies a single writable C result or null.
    let Some(out) = (unsafe { fresh(out) }) else {
        return bad();
    };
    with(r, |canvas| {
        let Some(value) = get(canvas) else {
            return bad();
        };
        *out = value;
        ok()
    })
}

unsafe extern "C" fn count(r: Render, out: *mut i32) -> i32 {
    // SAFETY: the suite's bin count output.
    unsafe { output(r, out, |c| c.scene.bins.len().try_into().ok()) }
}

unsafe extern "C" fn select(r: Render, index: i32) -> i32 {
    with(r, |c| {
        let index = index as usize;
        if index >= c.scene.bins.len() {
            return bad();
        }
        c.scene.current = index;
        ok()
    })
}

unsafe extern "C" fn kind(r: Render, out: *mut ae::AEGP_BinType) -> i32 {
    // SAFETY: the suite's bin type output.
    unsafe {
        output(r, out, |c| {
            let bin = c.scene.bins.get(c.scene.current)?;
            Some(if bin.three_d {
                ae::AEGP_BinType_3D as i32
            } else {
                ae::AEGP_BinType_2D as i32
            })
        })
    }
}

unsafe extern "C" fn progress<const LAYER: bool>(r: Render, done: i32, total: i32) -> i32 {
    with(r, |c| {
        let next = [done, total];
        let field = if LAYER {
            &mut c.progress.layer
        } else {
            &mut c.progress.work
        };
        let changed = *field != next;
        *field = next;
        // A tight per-pixel loop still polls the local atomic on every call.
        // Never flood the host with duplicates, even at 100%.
        if !c.cancelled && crate::interrupt::abort() != 0 {
            c.cancelled = true;
        }
        if !c.cancelled
            && (c
                .sent
                .is_none_or(|t| t.elapsed() >= Duration::from_millis(100))
                || (changed && done == total && total > 0))
        {
            let percent = (total > 0).then(|| {
                (i64::from(done).clamp(0, i64::from(total)) * 100 / i64::from(total)) as u8
            });
            use bae_aex_host::windows::Progress as Notice;
            if c.report.replace(r as u64).is_none() {
                c.cancelled = crate::general::progress(Notice::Begin(
                    r as u64,
                    c.scene.comp.name.clone(),
                    String::new(),
                    false,
                ));
            }
            c.cancelled |= crate::general::progress(Notice::Tick(r as u64, percent));
            c.sent = Some(Instant::now());
        }
        if c.cancelled {
            ae::PF_Interrupt_CANCEL as i32
        } else {
            ok()
        }
    })
}

pub(in crate::aegp) fn in_callback() -> bool {
    !ACTIVE.get().r.is_null() || !ACTIVE.get().q.is_null()
}

pub(in crate::aegp) fn camera(r: Render, at: Option<Time>) -> Option<Handle> {
    if r.is_null() || r != ACTIVE.get().r {
        return None;
    }
    CURRENT.with(|state| {
        let state = state.try_borrow().ok()?;
        let c = state.as_ref()?;
        let scale = c.scene.comp.frame_rate[0];
        if at.is_some_and(|t| {
            t.scale == 0
                || i64::from(t.value) * i64::from(scale)
                    != i64::from(c.scene.time) * i64::from(t.scale)
        }) {
            return None;
        }
        c.scene
            .layers
            .iter()
            .position(|l| l.active && l.info.kind == bae_aex_host::ipc::LayerKind::Camera)
            .map_or(Some(std::ptr::null_mut()), |index| c.handle(index))
    })
}

pub(in crate::aegp) fn comp_info(id: u32) -> Option<bae_aex_host::ipc::CompInfo> {
    if !in_callback() {
        return None;
    }
    CURRENT.with(|state| {
        let state = state.try_borrow().ok()?;
        let comp = &state.as_ref()?.scene.comp;
        (comp.id == id).then(|| comp.clone())
    })
}

unsafe extern "C" fn composition(r: Render, out: *mut ae::AEGP_CompH) -> i32 {
    // SAFETY: the suite's writable composition handle.
    unsafe {
        output(r, out, |c| {
            Some(super::super::script::item_handle(c.scene.comp.id).cast())
        })
    }
}

unsafe extern "C" fn layer_count(r: Render, out: *mut i32) -> i32 {
    // SAFETY: the suite's writable layer count.
    unsafe {
        output(r, out, |c| {
            c.scene
                .bins
                .get(c.scene.current)?
                .layers
                .len()
                .try_into()
                .ok()
        })
    }
}

unsafe extern "C" fn times<const SHUTTER: bool>(
    r: Render,
    start: *mut ae::A_Time,
    length: *mut ae::A_Time,
) -> i32 {
    if start.is_null() || length.is_null() || start == length {
        return bad();
    }
    with(r, |c| {
        let scene = &c.scene;
        let [scale, step] = scene.comp.frame_rate;
        if scale == 0 || step == 0 {
            return bad();
        }
        let [time, duration] = if SHUTTER {
            let at = f64::from(scene.time) / f64::from(scale);
            super::super::comp::shutter_times(&scene.comp, at)
        } else {
            [
                ae::A_Time {
                    value: scene.time,
                    scale,
                },
                ae::A_Time {
                    value: step as i32,
                    scale,
                },
            ]
        };
        // SAFETY: distinct writable outputs supplied by the plug-in.
        unsafe {
            start.write(time);
            length.write(duration);
        }
        ok()
    })
}

unsafe extern "C" fn region(r: Render, out: *mut ae::A_LegacyRect) -> i32 {
    // SAFETY: the suite's rectangle has signed 16-bit coordinates.
    unsafe {
        output(r, out, |c| {
            let roi = c.scene.roi;
            Some(ae::A_LegacyRect {
                left: roi.left.try_into().ok()?,
                top: roi.top.try_into().ok()?,
                right: roi.right.try_into().ok()?,
                bottom: roi.bottom.try_into().ok()?,
            })
        })
    }
}

unsafe extern "C" fn field(r: Render, out: *mut ae::PF_Field) -> i32 {
    use bae_aex_host::canvas::Field;
    // SAFETY: the suite's field output.
    unsafe {
        output(r, out, |c| {
            Some(match c.scene.field {
                Field::Frame => ae::PF_Field_FRAME as i32,
                Field::Upper => ae::PF_Field_UPPER as i32,
                Field::Lower => ae::PF_Field_LOWER as i32,
            })
        })
    }
}

unsafe extern "C" fn blank(r: Render, out: *mut ae::A_Boolean) -> i32 {
    // SAFETY: the suite's Boolean output.
    unsafe { output(r, out, |c| Some(c.scene.blank.into())) }
}

unsafe extern "C" fn reduction<const SET: bool>(
    r: Render,
    p: *mut ae::AEGP_DownsampleFactor,
) -> i32 {
    if SET {
        // SAFETY: Set reads this pair, Get writes it.
        let Some(value) = (unsafe { p.as_ref() }) else {
            return bad();
        };
        let next = [value.xS, value.yS];
        if next.iter().any(|&v| v < 1) {
            return bad();
        }
        with(r, |c| {
            c.scene.downsample = next;
            ok()
        })
    } else {
        // SAFETY: writable pair for Get.
        unsafe {
            output(r, p, |c| {
                let [x, y] = c.scene.downsample;
                Some(ae::AEGP_DownsampleFactor { xS: x, yS: y })
            })
        }
    }
}

static TABLES: Mutex<Vec<(i32, &'static [Stub; STUB_SLOTS])>> = Mutex::new(Vec::new());

macro_rules! callback {
    ($name:literal, $f:expr, $($arg:ty),*) => {
        ($name, slot!($f, unsafe extern "C" fn(Render, $($arg),*) -> i32))
    };
}

pub(crate) fn suite(version: i32) -> Option<*const c_void> {
    let legacy = matches!(version, 9 | 10);
    let functions = [
        callback!("AEGP_GenerateRenderReceipt", issue, Key, i16, *mut Receipt),
        if legacy {
            callback!(
                "AEGP_CheckRenderReceipt",
                validate_all,
                Key,
                Receipt,
                u8,
                *mut u32
            )
        } else {
            callback!(
                "AEGP_CheckRenderReceipt",
                validate,
                Key,
                Receipt,
                u8,
                i16,
                *mut u32
            )
        },
        if legacy {
            callback!(
                "AEGP_RenderTextureWithReceipt",
                texture_receipt_all,
                Key,
                u32,
                *mut ae::A_FloatPoint,
                *mut ae::A_FloatRect,
                *mut ae::A_Matrix3,
                *mut Receipt,
                *mut World
            )
        } else {
            callback!(
                "AEGP_RenderTextureWithReceipt",
                texture_receipt,
                Key,
                u32,
                i16,
                *mut ae::A_FloatPoint,
                *mut ae::A_FloatRect,
                *mut ae::A_Matrix3,
                *mut Receipt,
                *mut World
            )
        },
        callback!(
            "AEGP_RenderLayerPlusWithReceipt",
            layer_receipt,
            Handle,
            Key,
            u32,
            *mut Receipt,
            *mut World
        ),
        (
            "AEGP_DisposeRenderReceipt",
            slot!(release, unsafe extern "C" fn(Receipt) -> i32),
        ),
        callback!(
            "AEGP_GetCompDestinationBuffer",
            destination,
            ae::AEGP_CompH,
            *mut World
        ),
        callback!(
            "AEGP_RenderTexture",
            texture,
            Key,
            u32,
            *mut ae::A_FloatPoint,
            *mut ae::A_FloatRect,
            *mut ae::A_Matrix3,
            *mut World
        ),
        callback!("AEGP_DisposeTexture", dispose, Key, World),
        callback!("AEGP_RenderLayerPlus", whole, Handle, Key, u32, *mut World),
        callback!("AEGP_GetNthLayerContextToRender", nth_layer, i32, *mut Key),
        callback!(
            "AEGP_GetLayerFromLayerContext",
            layer_handle::<false>,
            Key,
            *mut Handle
        ),
        callback!(
            "AEGP_GetTopLayerFromLayerContext",
            layer_handle::<true>,
            Key,
            *mut Handle
        ),
        callback!(
            "AEGP_GetLayerAndSubLayerFromLayerContext",
            sublayer,
            Key,
            *mut Handle,
            *mut i32
        ),
        callback!("AEGP_GetTrackMatteContext", matte, Key, *mut Key),
        callback!(
            "AEGP_GetRenderLayerToWorldXform",
            to_world,
            Key,
            *const Time,
            *mut Matrix
        ),
        callback!(
            "AEGP_GetRenderLayerToWorldXform2D3D",
            placement,
            Key,
            *const Time,
            u8,
            *mut Matrix
        ),
        callback!(
            "AEGP_GetRenderLayerBounds",
            bounds,
            Key,
            *const Time,
            *mut ae::A_LegacyRect
        ),
        callback!("AEGP_GetRenderOpacity", opacity, Key, *const Time, *mut f64),
        callback!(
            "AEGP_IsRenderLayerActive",
            active,
            Key,
            *const Time,
            *mut u8
        ),
        callback!("AEGP_GetNumberOfSoftwareEffects", effects, Key, *mut i16),
        callback!("AEGP_ArtisanMustRenderAsLayer", flatten, Key, *mut u8),
        callback!(
            "AEGP_MapCompToLayerTime",
            mapped,
            Key,
            *const Time,
            *mut Time
        ),
        callback!("AEGP_GetCompToRender", composition, *mut ae::AEGP_CompH),
        callback!("AEGP_GetNumLayersToRender", layer_count, *mut i32),
        callback!(
            "AEGP_GetCompRenderTime",
            times::<false>,
            *mut ae::A_Time,
            *mut ae::A_Time
        ),
        callback!(
            "AEGP_GetCompShutterTime",
            times::<true>,
            *mut ae::A_Time,
            *mut ae::A_Time
        ),
        callback!(
            "AEGP_GetPlatformWindowRef",
            platform,
            *mut ae::AEGP_PlatformWindowRef
        ),
        callback!("AEGP_GetViewportScale", scale, *mut f64, *mut f64),
        callback!("AEGP_GetViewportOrigin", origin, *mut i32, *mut i32),
        callback!("AEGP_GetViewportRect", viewport, *mut ae::A_LegacyRect),
        callback!(
            "AEGP_GetInteractiveBuffer",
            interactive_buffer::<false>,
            *mut World
        ),
        callback!(
            "AEGP_GetInteractiveCachedBuffer",
            interactive_buffer::<true>,
            *mut World
        ),
        callback!("AEGP_GetInteractiveCheckerboard", checker, *mut u8),
        callback!(
            "AEGP_GetInteractiveCheckerboardColors",
            colors,
            *mut ae::PF_Pixel,
            *mut ae::PF_Pixel
        ),
        callback!(
            "AEGP_GetInteractiveCheckerboardSize",
            cell,
            *mut u32,
            *mut u32
        ),
        callback!("AEGP_GetInteractiveDisplayChannel", channel, *mut i32),
        callback!("AEGP_GetInteractiveExposure", exposure, *mut f64),
        callback!(
            "AEGP_GetColorTransform",
            color_transform,
            *mut u8,
            *mut u32,
            *mut c_void
        ),
        callback!("AEGP_GetFallowColor", fallow, *mut ae::PF_Pixel8),
        callback!("AEGP_GetROI", region, *mut ae::A_LegacyRect),
        callback!("AEGP_GetFieldRender", field, *mut ae::PF_Field),
        callback!("AEGP_IsBlankCanvas", blank, *mut ae::A_Boolean),
        callback!(
            "AEGP_GetRenderDownsampleFactor",
            reduction::<false>,
            *mut ae::AEGP_DownsampleFactor
        ),
        callback!(
            "AEGP_SetRenderDownsampleFactor",
            reduction::<true>,
            *mut ae::AEGP_DownsampleFactor
        ),
        callback!("AEGP_GetNumBinsToRender", count, *mut i32),
        callback!("AEGP_SetNthBin", select, i32),
        callback!("AEGP_GetBinType", kind, *mut i32),
        callback!("AEGP_ReportArtisanProgress", progress::<false>, i32, i32),
        callback!("AEGP_SetArtisanLayerProgress", progress::<true>, i32, i32),
    ];
    by_name(ae::kAEGPCanvasSuite, version, &functions, &TABLES)
}

#[cfg(test)]
mod tests {
    use super::super::{Context, token};
    use super::*;
    use bae_aex_host::canvas::Bin;

    #[test]
    fn retired_view_tokens_are_rejected_by_every_interactive_slot() {
        let _alone = crate::gaps::alone();
        let r = token();
        let q = token();
        Context {
            r,
            q,
            ..Default::default()
        }
        .enter(ok);
        // SAFETY: the two tables match the public versions. The tokens are
        // stale, but all the pointers have the declared type and lifetime.
        unsafe {
            let c = &*suite(ae::kAEGPCanvasSuiteVersion8 as i32)
                .unwrap()
                .cast::<ae::AEGP_CanvasSuite8>();
            let query = &*query::suite(4).unwrap().cast::<ae::AEGP_QueryXformSuite2>();
            let (mut window, mut world, mut data) = (
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
            let (mut x, mut y, mut a, mut b, mut w, mut h, mut on) = (0, 0, 0., 0., 0, 0, 0);
            let mut rect = std::mem::zeroed();
            let mut origin = std::mem::zeroed();
            let mut scale = std::mem::zeroed();
            let mut callbacks = std::mem::zeroed();
            let mut color = std::mem::zeroed();
            let mut other = std::mem::zeroed();
            macro_rules! rejects {
                ($table:ident.$method:ident, $($arg:expr),+) => {
                    assert_eq!($table.$method.unwrap()($($arg),+),ae::A_Err_PARAMETER as i32,stringify!($method))
                };
            }
            rejects!(c.AEGP_GetPlatformWindowRef, r, &mut window);
            rejects!(c.AEGP_GetViewportScale, r, &mut a, &mut b);
            rejects!(c.AEGP_GetViewportOrigin, r, &mut x, &mut y);
            rejects!(c.AEGP_GetViewportRect, r, &mut rect);
            rejects!(c.AEGP_GetFallowColor, r, &mut color);
            rejects!(c.AEGP_GetInteractiveBuffer, r, &mut world);
            rejects!(c.AEGP_GetInteractiveCachedBuffer, r, &mut world);
            rejects!(c.AEGP_GetInteractiveCheckerboard, r, &mut on);
            rejects!(
                c.AEGP_GetInteractiveCheckerboardColors,
                r,
                &mut color,
                &mut other
            );
            rejects!(c.AEGP_GetInteractiveCheckerboardSize, r, &mut w, &mut h);
            rejects!(c.AEGP_GetInteractiveDisplayChannel, r, &mut x);
            rejects!(c.AEGP_GetInteractiveExposure, r, &mut a);
            rejects!(
                c.AEGP_GetColorTransform,
                r,
                &mut on,
                &mut w,
                std::ptr::null_mut()
            );
            rejects!(query.AEGP_QueryWindowRef, q, &mut window);
            rejects!(query.AEGP_QueryWindowClear, q, &mut window, &mut rect);
            rejects!(query.AEGP_QueryFrozenProxy, q, &mut on);
            rejects!(query.AEGP_QuerySwapBuffer, q, &mut window, &mut world);
            rejects!(query.AEGP_QueryDrawProcs, q, &mut callbacks);
            rejects!(
                query.AEGP_QueryPrepareForLineDrawing,
                q,
                &mut window,
                &mut rect,
                &mut origin,
                &mut scale
            );
            rejects!(query.AEGP_QueryUnprepareForLineDrawing, q, &mut window);
            rejects!(query.AEGP_QueryGetData, q, 0, &mut data);
            rejects!(query.AEGP_QuerySetData, q, 0, data);
        }
    }

    fn sample() -> Scene {
        Scene {
            bins: vec![
                Bin {
                    three_d: false,
                    layers: vec![1],
                },
                Bin {
                    three_d: true,
                    layers: vec![0],
                },
            ],
            current: 1,
            ..Scene::default()
        }
    }

    fn layered() -> Scene {
        use bae_aex_host::canvas::Layer;
        use bae_aex_host::ipc::LayerInfo;

        let mut scene = sample();
        scene.comp.frame_rate = [24, 1];
        scene.comp.id = 48;
        let info = LayerInfo {
            start: 0.,
            in_point: 0.,
            out_point: 2.,
            stretch: 1.,
            draft: false,
            pixel_aspect: 1.,
            duration: 2.,
            adjustment: false,
            three_d: true,
            solid: false,
            bounds: [0., 0., 65., 33.],
            comp_background: [0.; 3],
            to_world: Some([[4.; 4]; 4]),
            kind: Default::default(),
            id: 33,
        };
        let layer = Layer {
            info,
            flat: Some([[2.; 4]; 4]),
            parent: Some((1, 2)),
            matte: Some(1),
            source_time: 1.5,
            keys: [Some(71), Some(98)],
            opacity: 0.25,
            active: true,
            effects: 2,
            flatten: true,
        };
        scene.layers = vec![layer.clone(), layer];
        scene.layers[1].info.id = 55;
        scene.layers[1].active = false;
        scene
    }

    #[test]
    fn frame_keys_cover_hidden_mattes_and_expire_with_the_sample() {
        let _alone = crate::gaps::alone();
        let scene = layered();
        let r = token();
        let mut key = std::ptr::null_mut();
        let ctx = Context {
            r,
            ..Context::default()
        };
        // SAFETY: local outputs and opaque keys acquired in this scope.
        ctx.enter(|| unsafe {
            let _scope = Scope::install(scene.clone(), None);
            assert_eq!(nth_layer(r, 0, &mut key), 0);
            let mut hidden = std::ptr::null_mut();
            assert_eq!(matte(r, key, &mut hidden), 0);
            assert_ne!(hidden, key);
            let mut top = std::ptr::null_mut();
            let mut parent = top;
            let mut sub = -1;
            assert_eq!(sublayer(r, key, &mut top, &mut sub), 0);
            assert_eq!(sub, 2);
            assert_eq!(layer_handle::<true>(r, key, &mut parent), 0);
            assert_eq!(top, parent);
            let mut at = Time {
                value: 0,
                scale: 24,
            };
            let mut visible = 1;
            assert_eq!(active(r, hidden, &at, &mut visible), 0);
            assert_eq!(visible, 0);
            let mut m = Matrix { mat: [[0.; 4]; 4] };
            assert_eq!(to_world(r, key, &at, &mut m), 0);
            assert_eq!(m.mat[0][0], 4.);
            assert_eq!(placement(r, key, &at, 1, &mut m), 0);
            assert_eq!(m.mat[0][0], 2.);
            let mut rect = std::mem::zeroed();
            assert_eq!(bounds(r, key, &at, &mut rect), 0);
            assert_eq!((rect.right, rect.bottom), (65, 33));
            let (mut value, mut count) = (0., 0);
            assert_eq!(opacity(r, key, &at, &mut value), 0);
            assert_eq!(value, 0.25);
            assert_eq!(effects(r, key, &mut count), 0);
            assert_eq!(count, 2);
            assert_eq!(flatten(r, key, &mut visible), 0);
            assert_eq!(visible, 1);
            assert_eq!(mapped(r, key, &raw const at, &mut at), 0);
            assert_eq!(at.value, 36);
            assert_ne!(opacity(r, key, &at, &mut value), 0);
            let _other = Scope::install(scene, None);
            assert_ne!(matte(r, key, &mut hidden), 0);
            ok()
        });
    }

    #[test]
    fn texture_and_whole_layer_are_separate_and_only_the_owner_can_return_them() {
        use bae_aex_host::canvas::{Draw, Picture};
        use std::ptr::null_mut;
        let _alone = crate::gaps::alone();
        let pic = Picture {
            index: 0,
            whole: false,
            size: [5, 3],
            origin: [0; 2],
        };
        let mut scene = layered();
        scene.downsample = [1, 1];
        let draw = Draw {
            scene,
            inputs: vec![pic, Picture { whole: true, ..pic }],
            output: pic,
            depth: bae_aex_host::ipc::Depth::Eight,
        };
        let layout = draw.layout().unwrap();
        let mut pixels = vec![0; layout.len];
        pixels[layout.others[0].start] = 17;
        pixels[layout.others[1].start] = 81;
        let pictures = Pictures::new(&draw, layout, &mut pixels);
        let _scope = Scope::install(draw.scene, Some(pictures));
        let r = token();
        let ctx = Context {
            i: token(),
            r,
            ..Context::default()
        };
        // SAFETY: descriptors point into pixels until this scope ends.
        ctx.enter(|| unsafe {
            let (mut k, mut other, mut h) = (null_mut(), null_mut(), null_mut());
            assert_eq!(nth_layer(r, 0, &mut k), 0);
            assert_eq!(matte(r, k, &mut other), 0);
            assert_eq!(layer_handle::<false>(r, k, &mut h), 0);
            let mut raw = null_mut();
            let mut placed = null_mut();
            let mut ds = ae::AEGP_DownsampleFactor { xS: 3, yS: 2 };
            assert_eq!(reduction::<true>(r, &mut ds), 0);
            assert_ne!(
                texture(r, k, 0, null_mut(), null_mut(), null_mut(), &mut raw),
                0
            );
            assert!(raw.is_null());
            ds = ae::AEGP_DownsampleFactor { xS: 1, yS: 1 };
            assert_eq!(reduction::<true>(r, &mut ds), 0);
            assert_eq!(
                texture(r, k, 0, null_mut(), null_mut(), null_mut(), &mut raw),
                0
            );
            assert_eq!(whole(r, h, k, 0, &mut placed), 0);
            let first = |w: World| *(*w.cast::<ae::PF_EffectWorld>()).data.cast::<u8>();
            assert_eq!((first(raw), first(placed)), (17, 81));
            assert_ne!(dispose(r, other, raw), 0);
            assert_eq!(dispose(r, k, raw), 0);
            assert_ne!(dispose(r, k, raw), 0);
            assert_eq!(dispose(r, k, placed), 0);
            let mut receipt = null_mut();
            assert_eq!(layer_receipt(r, h, k, 0, &mut receipt, &mut placed), 0);
            assert_eq!(dispose(r, k, placed), 0);
            assert_eq!(release(receipt), 0);
            assert_eq!(
                texture_receipt(
                    r,
                    k,
                    0,
                    -1,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    &mut receipt,
                    &mut raw
                ),
                0
            );
            assert_eq!(dispose(r, k, raw), 0);
            assert_eq!(release(receipt), 0);
            assert_ne!(
                texture_receipt(
                    r,
                    k,
                    0,
                    1,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    &mut receipt,
                    &mut raw
                ),
                0
            );
            assert!(receipt.is_null() && raw.is_null());

            // Canvas 4 and 5 have no effect-count argument. Exercise the
            // typed slots, including the output positions after the gap.
            macro_rules! legacy {
                ($version:expr, $ty:ty) => {{
                    let table = &*suite($version).unwrap().cast::<$ty>();
                    let render = table.AEGP_RenderTextureWithReceipt.unwrap();
                    let check = table.AEGP_CheckRenderReceipt.unwrap();
                    assert_eq!(
                        render(
                            r,
                            k,
                            0,
                            null_mut(),
                            null_mut(),
                            null_mut(),
                            &mut receipt,
                            &mut raw
                        ),
                        0
                    );
                    assert!(!receipt.is_null() && !raw.is_null());
                    assert_eq!(first(raw), 17);
                    let mut status = ae::AEGP_RenderReceiptStatus_INVALID as _;
                    assert_eq!(check(r, k, receipt, 0, &mut status), 0);
                    assert_eq!(status, ae::AEGP_RenderReceiptStatus_VALID as u32);
                    assert_eq!(dispose(r, k, raw), 0);
                    assert_eq!(release(receipt), 0);
                }};
            }
            legacy!(9, ae::AEGP_CanvasSuite4);
            legacy!(10, ae::AEGP_CanvasSuite5);
            ok()
        });
    }

    #[test]
    fn receipts_compare_the_new_sample_and_belong_to_one_instance() {
        let _alone = crate::gaps::alone();
        let r = token();
        let i = token();
        let owner = Context {
            r,
            i,
            ..Context::default()
        };
        let mut scene = layered();
        let mut receipt = std::ptr::null_mut();
        let mut partial = receipt;
        let mut k = std::ptr::null_mut();
        let mut status = 0;
        // SAFETY: all handles are produced here and all results writable.
        owner.enter(|| unsafe {
            let _scope = Scope::install(scene.clone(), None);
            assert_eq!(nth_layer(r, 0, &mut k), 0);
            assert_eq!(issue(r, k, -1, &mut receipt), 0);
            assert_eq!(issue(r, k, 1, &mut partial), 0);
            assert_eq!(validate(r, k, partial, 1, 2, &mut status), 0);
            assert_eq!(
                status,
                ae::AEGP_RenderReceiptStatus_VALID_BUT_INCOMPLETE as u32
            );
            ok()
        });
        scene.layers[0].keys[1] = Some(41);
        let foreign = Context {
            r,
            i: token(),
            ..Context::default()
        };
        // SAFETY: compare the previous receipt against another frame's key.
        unsafe {
            let _scope = Scope::install(scene.clone(), None);
            foreign.enter(|| {
                assert_ne!(release(receipt), 0);
                ok()
            });
            owner.enter(|| {
                assert_eq!(nth_layer(r, 0, &mut k), 0);
                assert_eq!(validate(r, k, receipt, 0, -1, &mut status), 0);
                assert_eq!(status, ae::AEGP_RenderReceiptStatus_VALID as u32);
                assert_eq!(validate(r, k, receipt, 1, -1, &mut status), 0);
                assert_eq!(status, ae::AEGP_RenderReceiptStatus_INVALID as u32);
                scene.layers[0].keys[0] = Some(56);
                let _next = Scope::install(scene, None);
                assert_eq!(nth_layer(r, 0, &mut k), 0);
                assert_eq!(validate(r, k, receipt, 0, -1, &mut status), 0);
                assert_eq!(status, ae::AEGP_RenderReceiptStatus_INVALID as u32);
                assert_eq!(release(receipt), 0);
                assert_ne!(release(receipt), 0);
                receipts::retire(i);
                assert_ne!(release(partial), 0);
                ok()
            });
        }
    }

    #[test]
    fn query_validates_spaces_handles_times_and_matrix_lifetime() {
        use bae_aex_host::canvas::{Space, Transform};
        let _alone = crate::gaps::alone();
        let mut scene = layered();
        scene.time = 7;
        let _scope = Scope::install(scene, None);
        CURRENT.with_borrow_mut(|s| {
            s.as_mut().unwrap().query = Some(Box::new(Transform {
                scene: Scene::default(),
                layer: 0,
                camera: Some(1),
                view_time: 41,
                spaces: [Space::Layer, Space::Screen],
                matrix: [[2.; 4]; 4],
            }));
        });
        let q = token();
        let ctx = Context {
            q,
            ..Context::default()
        };
        // SAFETY: the suite's current version and writable local results.
        unsafe {
            let io = &*query::suite(4).unwrap().cast::<ae::AEGP_QueryXformSuite2>();
            let mut matrix = Matrix { mat: [[0.; 4]; 4] };
            ctx.enter(|| {
                let (mut src, mut dst) = (9, 9);
                assert_eq!(io.AEGP_QueryXformGetSrcType.unwrap()(q, &mut src), 0);
                assert_eq!(io.AEGP_QueryXformGetDstType.unwrap()(q, &mut dst), 0);
                assert_eq!((src, dst), (0, 3));
                let (mut layer, mut camera, mut comp) = (
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                );
                assert_eq!(io.AEGP_QueryXformGetComp.unwrap()(q, &mut comp), 0);
                assert_eq!(io.AEGP_QueryXformGetLayer.unwrap()(q, &mut layer), 0);
                assert_eq!(io.AEGP_QueryXformGetCamera.unwrap()(q, &mut camera), 0);
                assert!(!comp.is_null() && !camera.is_null() && layer != camera);
                let mut at = Time { value: 0, scale: 0 };
                assert_eq!(io.AEGP_QueryXformGetTransformTime.unwrap()(q, &mut at), 0);
                assert_eq!((at.value, at.scale), (7, 24));
                assert_eq!(io.AEGP_QueryXformGetViewTime.unwrap()(q, &mut at), 0);
                assert_eq!(at.value, 41);
                assert_eq!(io.AEGP_QueryXformGetXform.unwrap()(q, &mut matrix), 0);
                let initial = matrix.mat;
                assert_eq!(initial, [[0.; 4]; 4]);
                assert_eq!(query::result_matrix().unwrap(), [[2.; 4]; 4]);
                // A zero result is accepted by the suite, but cannot be projected.
                assert_eq!(io.AEGP_QueryXformSetXform.unwrap()(q, &mut matrix), 0);
                assert_eq!(query::result_matrix(), Err(bad()));
                matrix.mat[2][1] = 5.;
                assert_eq!(io.AEGP_QueryXformSetXform.unwrap()(q, &mut matrix), 0);
                matrix.mat[2][1] = f64::NAN;
                assert_ne!(io.AEGP_QueryXformSetXform.unwrap()(q, &mut matrix), 0);
                assert_eq!(io.AEGP_QueryXformGetXform.unwrap()(q, &mut matrix), 0);
                assert_eq!(matrix.mat[2][1], 5.);
                assert_eq!(query::result_matrix().unwrap()[2][1], 5.);
                ok()
            });
            assert_ne!(io.AEGP_QueryXformGetXform.unwrap()(q, &mut matrix), 0);
        }
    }

    #[test]
    fn current_bin_and_target_share_the_comp_suite_handle_and_time_units() {
        let _alone = crate::gaps::alone();
        let mut scene = sample();
        scene.comp.id = 42;
        scene.comp.frame_rate = [24000, 1001];
        scene.comp.motion_blur = true;
        scene.comp.shutter = [180.0, -90.0];
        scene.time = -1001;
        scene.roi = bae_aex_host::ipc::Rect {
            left: -7,
            top: 3,
            right: 65,
            bottom: 33,
        };
        scene.field = bae_aex_host::canvas::Field::Lower;
        scene.blank = true;
        let r = token();
        let active = Context {
            r,
            ..Context::default()
        };
        let _scope = Scope::install(scene, None);
        let mut handle = std::ptr::null_mut();
        // SAFETY: active fixture, local outputs and a handle obtained in this call.
        active.enter(|| unsafe {
            let mut count = 0;
            assert_eq!(layer_count(r, &mut count), 0);
            assert_eq!(count, 1);
            assert_eq!(composition(r, &mut handle), 0);
            let info = super::super::super::comp::info(handle).unwrap();
            assert_eq!(info.id, 42);
            let mut now = ae::A_Time { value: 0, scale: 0 };
            let mut step = now;
            assert_eq!(times::<false>(r, &mut now, &mut step), 0);
            assert_eq!((now.value, now.scale), (-1001, 24000));
            assert_eq!((step.value, step.scale), (1001, 24000));
            assert_eq!(times::<true>(r, &mut now, &mut step), 0);
            assert_eq!((now.value, now.scale), (-1001 * 450, 24000 * 360));
            assert_eq!((step.value, step.scale), (1001 * 180, 24000 * 360));
            let mut roi = std::mem::zeroed();
            assert_eq!(region(r, &mut roi), 0);
            assert_eq!((roi.left, roi.top, roi.right, roi.bottom), (-7, 3, 65, 33));
            let mut mode = -1;
            let mut empty = 0;
            assert_eq!(field(r, &mut mode), 0);
            assert_eq!(mode, ae::PF_Field_LOWER as i32);
            assert_eq!(blank(r, &mut empty), 0);
            assert_eq!(empty, 1);
            ok()
        });
        assert!(comp_info(42).is_none());
    }

    #[test]
    fn sampling_is_local_and_bad_factors_or_unrepresentable_rois_fail() {
        let _alone = crate::gaps::alone();
        let mut scene = sample();
        scene.comp.frame_rate = [30000, 1001];
        scene.time = 30000 * 600;
        scene.comp.motion_blur = true;
        scene.comp.shutter = [180.0, 0.0];
        scene.downsample = [2, 2];
        scene.roi.right = 40_000;
        let r = token();
        let active = Context {
            r,
            ..Context::default()
        };
        // SAFETY: local C output pairs, valid for each callback below.
        active.enter(|| unsafe {
            let mut d = ae::AEGP_DownsampleFactor { xS: 3, yS: 4 };
            {
                let _scope = Scope::install(scene.clone(), None);
                let mut roi = std::mem::zeroed();
                assert_ne!(region(r, &mut roi), 0);
                let mut t = ae::A_Time { value: 0, scale: 0 };
                let mut duration = t;
                assert_eq!(times::<true>(r, &mut t, &mut duration), 0);
                assert_eq!(i64::from(t.value), 600 * i64::from(t.scale));
                assert_eq!(reduction::<true>(r, &mut d), 0);
                d.yS = 0;
                assert_ne!(reduction::<true>(r, &mut d), 0);
                assert_eq!(reduction::<false>(r, &mut d), 0);
                assert_eq!((d.xS, d.yS), (3, 4));
            }
            let _scope = Scope::install(scene, None);
            assert_eq!(reduction::<false>(r, &mut d), 0);
            assert_eq!((d.xS, d.yS), (2, 2));
            ok()
        });
    }

    #[test]
    fn current_table_exposes_bin_callbacks_in_the_sdk_layout() {
        let _alone = crate::gaps::alone();
        let _scope = Scope::install(sample(), None);
        let r = token();
        let active = Context {
            r,
            ..Context::default()
        };
        // All versions advertised by the host must have their own named
        // slots, even before a plug-in has requested the latest version.
        for version in [9, 10, 11, 13, 14] {
            assert!(suite(version).is_some());
        }
        // SAFETY: this is the version represented by the typed bindings.
        let canvas = unsafe {
            &*suite(ae::kAEGPCanvasSuiteVersion8 as i32)
                .unwrap()
                .cast::<ae::AEGP_CanvasSuite8>()
        };
        active.enter(|| {
            let mut value = 0;
            // SAFETY: all result pointers refer to a live local.
            unsafe {
                assert_eq!(canvas.AEGP_GetNumBinsToRender.unwrap()(r, &mut value), 0);
                assert_eq!(value, 2);
                assert_eq!(canvas.AEGP_SetNthBin.unwrap()(r, 0), 0);
                assert_eq!(canvas.AEGP_GetBinType.unwrap()(r, &mut value), 0);
                assert_eq!(value, ae::AEGP_BinType_2D as i32);
            }
            ok()
        });
    }

    #[test]
    fn selection_is_scoped_and_invalid_indices_leave_it_unchanged() {
        let _alone = crate::gaps::alone();
        let r = token();
        let active = Context {
            r,
            ..Context::default()
        };
        let mut result = -1;
        // SAFETY: the fixture supplies writable outputs and opaque keys.
        unsafe {
            let _scope = Scope::install(sample(), None);
            active.enter(|| {
                assert_eq!(count(r, &mut result), 0);
                assert_eq!(result, 2);
                for index in [-1, 2, i32::MAX] {
                    assert_ne!(select(r, index), 0);
                }
                assert_eq!(kind(r, &mut result), 0);
                assert_eq!(result, ae::AEGP_BinType_3D as i32);
                assert_eq!(select(r, 0), 0);
                assert_eq!(kind(r, &mut result), 0);
                assert_eq!(result, ae::AEGP_BinType_2D as i32);
                {
                    let _nested = Scope::install(sample(), None);
                    assert_eq!(kind(r, &mut result), 0);
                    assert_eq!(result, ae::AEGP_BinType_3D as i32);
                }
                assert_eq!(kind(r, &mut result), 0);
                assert_eq!(result, ae::AEGP_BinType_2D as i32);
                assert_ne!(count(token(), &mut result), 0);
                assert_ne!(kind(r, std::ptr::null_mut()), 0);
                ok()
            });
            assert_ne!(count(r, &mut result), 0);
        }
    }

    #[test]
    fn both_counters_honour_cancellation_even_when_throttled() {
        let _alone = crate::gaps::alone();
        let _scope = Scope::install(sample(), None);
        let r = token();
        let active = Context {
            r,
            ..Context::default()
        };
        // SAFETY: these callbacks take only a token and counters.
        active.enter(|| unsafe {
            assert_eq!(progress::<true>(r, 1, 3), 0);
            assert_eq!(progress::<false>(r, 4, 20), 0);
            with(r, |c| {
                assert_eq!(c.progress.layer, [1, 3]);
                assert_eq!(c.progress.work, [4, 20]);
                ok()
            });
            let cancel = ae::PF_Interrupt_CANCEL as i32;
            crate::interrupt::during(Some(&mut 1), || {
                assert_eq!(progress::<true>(r, 1, 3), cancel);
            });
            assert_eq!(progress::<false>(r, 4, 20), cancel);
            ok()
        });
    }
}
