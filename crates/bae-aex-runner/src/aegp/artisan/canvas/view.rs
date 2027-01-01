//! The plug-in sees a local native view. Its pixels travel through the
//! render mapping, and only the viewer process presents them on screen.

use super::{CURRENT, Render, ae, bad, ok, output, with};
use bae_aex_host::canvas::Viewport;

pub(in crate::aegp::artisan) fn attach(window: &mut Option<crate::stay::Window>) -> bool {
    CURRENT.with_borrow_mut(|state| {
        let Some(c) = state else { return false };
        let Some(v) = &c.scene.view else { return false };
        if view_bounds(v).is_none()
            || v.scale
                .map(f32::from_bits)
                .iter()
                .any(|&s| !s.is_finite() || s <= 0.)
        {
            return false;
        }
        let Some(surface) = window.or_else(crate::stay::Window::surface) else {
            return false;
        };
        *window = Some(surface);
        surface.resize(v.size);
        c.window = surface.view();
        !c.window.is_null()
    })
}

pub(super) fn view_bounds(view: &Viewport) -> Option<ae::A_LegacyRect> {
    let [w, h] = view.size;
    if w == 0 || h == 0 {
        return None;
    }
    Some(ae::A_LegacyRect {
        left: 0,
        top: 0,
        right: w.try_into().ok()?,
        bottom: h.try_into().ok()?,
    })
}

pub(super) fn pixel([red, green, blue, alpha]: [u8; 4]) -> ae::PF_Pixel {
    ae::PF_Pixel {
        red,
        green,
        blue,
        alpha,
    }
}

pub(super) unsafe extern "C" fn platform(r: Render, out: *mut ae::AEGP_PlatformWindowRef) -> i32 {
    // SAFETY: the suite caller provides a writable pointer slot.
    unsafe { output(r, out, |c| (!c.window.is_null()).then_some(c.window)) }
}

unsafe fn pair<T>(r: Render, x: *mut T, y: *mut T, read: impl Fn(&Viewport) -> [T; 2]) -> i32 {
    if x.is_null() || y.is_null() || x == y {
        return bad();
    }
    with(r, |c| {
        let Some(v) = &c.scene.view else { return bad() };
        let [a, b] = read(v);
        // SAFETY: the suite supplies distinct writable slots.
        unsafe {
            x.write(a);
            y.write(b);
        }
        ok()
    })
}

pub(super) unsafe extern "C" fn scale(r: Render, x: *mut f64, y: *mut f64) -> i32 {
    // SAFETY: the two scale outputs belong to this call.
    unsafe { pair(r, x, y, |v| v.scale.map(|s| f64::from(f32::from_bits(s)))) }
}

pub(super) unsafe extern "C" fn origin(r: Render, x: *mut i32, y: *mut i32) -> i32 {
    // SAFETY: the two coordinate outputs belong to this call.
    unsafe { pair(r, x, y, |v| v.origin) }
}

pub(super) unsafe extern "C" fn viewport(r: Render, out: *mut ae::A_LegacyRect) -> i32 {
    // SAFETY: a writable rectangle in viewer pixels.
    unsafe { output(r, out, |c| view_bounds(c.scene.view.as_ref()?)) }
}

pub(super) unsafe extern "C" fn fallow(r: Render, out: *mut ae::PF_Pixel8) -> i32 {
    // SAFETY: a writable ARGB pixel.
    unsafe { output(r, out, |c| Some(pixel(c.scene.view.as_ref()?.fallow))) }
}

#[test]
fn viewport_pairs_are_local_to_the_active_view() {
    use super::super::Scope;
    use crate::aegp::artisan::{Context, token};
    let r = token();
    let ctx = Context {
        r,
        ..Default::default()
    };
    let view = Viewport {
        scale: [1.5f32.to_bits(), 0.75f32.to_bits()],
        origin: [-7, 21],
        size: [75, 43],
        fallow: [11, 23, 37, 255],
        ..Default::default()
    };
    let scene = bae_aex_host::canvas::Scene {
        view: Some(view),
        ..Default::default()
    };
    let _scope = Scope::install(scene, None);
    let mut x = 0;
    let mut y = 0;
    // SAFETY: writable results. The aliased pair must be rejected.
    ctx.enter(|| unsafe {
        assert_eq!(origin(r, &mut x, &mut y), 0);
        assert_eq!([x, y], [-7, 21]);
        assert_ne!(origin(r, &mut x, &mut x), 0);
        let (mut w, mut h) = (0., 0.);
        assert_eq!(scale(r, &mut w, &mut h), 0);
        assert_eq!([w, h], [1.5, 0.75]);
        let mut rect = std::mem::zeroed();
        assert_eq!(viewport(r, &mut rect), 0);
        assert_eq!([rect.right, rect.bottom], [75, 43]);
        let mut color = std::mem::zeroed();
        assert_eq!(fallow(r, &mut color), 0);
        assert_eq!(
            [color.alpha, color.red, color.green, color.blue],
            [255, 11, 23, 37]
        );
        0
    });
    // SAFETY: valid outputs after the token expired.
    assert_ne!(unsafe { origin(r, &mut x, &mut y) }, 0);
}
