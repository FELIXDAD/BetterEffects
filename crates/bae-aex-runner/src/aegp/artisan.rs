//! An external 3D renderer in its own runner. Contexts are opaque,
//! process-local tokens. Only the current callback can resolve them.

pub(super) mod canvas;

use std::cell::Cell;
use std::path::Path;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicUsize, Ordering};

use after_effects_sys as ae;
#[cfg(test)]
use bae_aex_host::stay::Artisan;

mod jobs;
pub use jobs::run;
mod registration;
use super::{bad, fresh, ok};
pub(crate) use registration::registered;
use registration::{Renderer, load_renderer};
pub(super) use registration::{clear, register};

type Global = ae::PR_GlobalContextH;
type Instance = ae::PR_InstanceContextH;
type Render = ae::PR_RenderContextH;
type Query = ae::PR_QueryContextH;
type Data = ae::PR_Handle;

fn token<T>() -> *mut T {
    static NEXT: AtomicUsize = AtomicUsize::new(0x4100);
    std::ptr::without_provenance_mut(NEXT.fetch_add(8, Ordering::Relaxed))
}

#[derive(Clone, Copy, Default)]
struct Context {
    g: Global,
    i: Instance,
    r: Render,
    q: Query,
    kind: ae::PR_QueryType,
    global: Data,
    instance: Data,
    render: Data,
}

thread_local! {
    static ACTIVE: Cell<Context> = Cell::new(Context::default());
}

impl Context {
    fn enter(self, visit: impl FnOnce() -> i32) -> i32 {
        struct Reset(Context);
        impl Drop for Reset {
            fn drop(&mut self) {
                ACTIVE.set(self.0);
            }
        }
        let _restore = Reset(ACTIVE.replace(self));
        visit()
    }
}

// Check identity without following a pointer supplied by the renderer.
// Null private data is valid when the renderer keeps no state.
unsafe fn resolve<T, U>(key: *mut T, out: *mut U, get: impl FnOnce(Context) -> (*mut T, U)) -> i32 {
    // SAFETY: the suite caller provides a writable pointer slot or null.
    let Some(out) = (unsafe { fresh(out) }) else {
        return bad();
    };
    let (active, value) = get(ACTIVE.get());
    if key.is_null() || key != active {
        return bad();
    }
    *out = value;
    ok()
}

unsafe extern "C" fn parent_global(i: Instance, out: *mut Global) -> i32 {
    // SAFETY: the suite's typed out parameter.
    unsafe { resolve(i, out, |c| (c.i, c.g)) }
}

unsafe extern "C" fn render_instance(r: Render, out: *mut Instance) -> i32 {
    // SAFETY: the suite's typed out parameter.
    unsafe { resolve(r, out, |c| (c.r, c.i)) }
}

unsafe extern "C" fn query_instance(q: Query, out: *mut Instance) -> i32 {
    // SAFETY: the suite's typed out parameter.
    unsafe { resolve(q, out, |c| (c.q, c.i)) }
}

unsafe extern "C" fn global_data(g: Global, out: *mut Data) -> i32 {
    // SAFETY: the suite's typed out parameter.
    unsafe { resolve(g, out, |c| (c.g, c.global)) }
}

unsafe extern "C" fn instance_data(i: Instance, out: *mut Data) -> i32 {
    // SAFETY: the suite's typed out parameter.
    unsafe { resolve(i, out, |c| (c.i, c.instance)) }
}

unsafe extern "C" fn render_data(r: Render, out: *mut Data) -> i32 {
    // SAFETY: the suite's typed out parameter.
    unsafe { resolve(r, out, |c| (c.r, c.render)) }
}

pub(super) const UTIL: ae::AEGP_ArtisanUtilSuite1 = ae::AEGP_ArtisanUtilSuite1 {
    AEGP_GetGlobalContextFromInstanceContext: Some(parent_global),
    AEGP_GetInstanceContextFromRenderContext: Some(render_instance),
    AEGP_GetInstanceContextFromQueryContext: Some(query_instance),
    AEGP_GetGlobalData: Some(global_data),
    AEGP_GetInstanceData: Some(instance_data),
    AEGP_GetRenderData: Some(render_data),
};

unsafe extern "C" fn message(error: i32, text: *const ae::A_char) {
    if !text.is_null() {
        // SAFETY: a terminated diagnostic borrowed for this call.
        let bytes = unsafe { std::ffi::CStr::from_ptr(text) }.to_bytes();
        eprintln!(
            "bae-aex-runner: renderer ({error}): {:?}",
            crate::host::text(bytes)
        );
    }
}

/// One renderer and composition in a dedicated process. No private handles
/// leave this thread, even when unloading after a failed setup.
pub struct Session {
    renderer: Renderer,
    context: Context,
    window: Option<crate::stay::Window>,
    previous: Option<canvas::Previous>,
    private: canvas::query::Private,
}

impl Session {
    /// Start the selected renderer again and verify its current registration.
    pub fn open(path: &Path, expected: &[u8], flat: Vec<u8>) -> Result<Self, String> {
        let renderer = load_renderer(path, expected)?;
        Self::start(renderer, flat).map_err(|code| format!("renderer setup failed ({code})"))
    }

    fn start(renderer: Renderer, flat: Vec<u8>) -> Result<Self, i32> {
        let _doing = crate::crash::doing("renderer setup");
        let mut c = renderer.global;
        let mut session = Self {
            renderer,
            context: c,
            window: None,
            previous: None,
            private: Default::default(),
        };
        c.i = token();
        let setup = session.renderer.calls.setup_instance_func0;
        if !flat.is_empty() && setup.is_none() {
            return Err(bad());
        }
        if let Some(setup) = setup {
            let saved = if flat.is_empty() {
                null_mut()
            } else {
                super::script::new_block(flat)
            };
            // SAFETY: the global context is live. The flat block is borrowed
            // during setup unless the renderer uses it as its instance.
            let code = c.enter(|| unsafe {
                setup(
                    &session.renderer.input,
                    c.g,
                    c.i,
                    c.global,
                    ae::PR_InstanceFlags_NONE as _,
                    saved,
                    &mut c.instance,
                )
            });
            if !saved.is_null() && (saved != c.instance || code != 0) {
                drop(super::script::take_flat(saved));
            }
            if code != 0 {
                return Err(code);
            }
        }
        session.context = c;
        Ok(session)
    }

    /// Show only the explicitly requested plug-in window. About and
    /// cancelled edits never replace the composition's settings.
    pub fn dialog(&mut self, about: bool) -> Result<Option<Vec<u8>>, String> {
        let c = self.context;
        let calls = self.renderer.calls;
        let input = &self.renderer.input;
        let check = |code| {
            if code == 0 {
                Ok(())
            } else {
                Err(format!("renderer dialog failed ({code})"))
            }
        };
        // SAFETY: callbacks are registered by this instance's live renderer.
        unsafe {
            if about {
                let show = calls
                    .global_do_about_func0
                    .ok_or("no renderer About dialog")?;
                check(c.enter(|| show(input, c.g, c.global)))?;
                return Ok(None);
            }
            let edit = calls
                .do_instance_dialog_func0
                .ok_or("no renderer options")?;
            let flatten = calls
                .flatten_instance_func0
                .ok_or("cannot save renderer options")?;
            let mut changed = ae::PR_DialogResult_NO_CHANGE as ae::PR_DialogResult;
            check(c.enter(|| edit(input, c.g, c.i, c.global, c.instance, &mut changed)))?;
            if changed == ae::PR_DialogResult_NO_CHANGE as ae::PR_DialogResult {
                return Ok(None);
            }
            if changed != ae::PR_DialogResult_CHANGE_MADE as ae::PR_DialogResult {
                return Err("invalid renderer dialog result".into());
            }
            let mut flat = null_mut();
            let code = c.enter(|| flatten(input, c.g, c.i, c.global, c.instance, &mut flat));
            let data = if flat.is_null() {
                Some(Vec::new())
            } else if flat == c.instance || flat == c.global {
                super::script::bytes_of(flat)
            } else {
                super::script::take_flat(flat)
            };
            check(code)?;
            data.filter(|data| data.len() <= 16 * 1024 * 1024)
                .map(Some)
                .ok_or_else(|| "invalid renderer options".into())
        }
    }

    /// Issue only the query requested by the caller.
    pub fn query(&self, kind: ae::PR_QueryType) -> i32 {
        let Some(ask) = self.renderer.calls.query_func0 else {
            return ae::PF_Err_INVALID_CALLBACK as i32;
        };
        canvas::query::lend(&self.private);
        let c = Context {
            q: token(),
            kind,
            ..self.context
        };
        // SAFETY: the query context is published only for this invocation.
        c.enter(|| unsafe {
            ask(
                &self.renderer.input,
                c.g,
                c.i,
                c.q,
                kind,
                c.global,
                c.instance,
            )
        })
    }

    /// The caller decides which drawing operations belong to this frame.
    /// Always retire a successfully initialized frame, including on errors.
    pub fn frame(
        &mut self,
        scene: bae_aex_host::canvas::Scene,
        visit: impl FnOnce(&Frame<'_>) -> i32,
    ) -> i32 {
        self.visit(scene, None, visit)
    }

    /// The mapping remains borrowed through frame teardown. No view of it
    /// can escape the callback scope, including on early return.
    pub fn draw(&mut self, draw: bae_aex_host::canvas::Draw, map: &mut [u8]) -> Result<(), i32> {
        let layout = draw.layout().ok_or_else(bad)?;
        if layout.len > map.len() {
            return Err(bad());
        }
        let (signal, pixels) = map.split_last_mut().ok_or_else(bad)?;
        let output = layout.output.clone();
        let mut pictures = canvas::Pictures::new(&draw, layout, pixels);
        let mut previous = canvas::Previous::begin(&draw, self.previous.take(), &mut pictures);
        let code = crate::interrupt::during(Some(signal), || {
            self.visit(draw.scene, Some(pictures), |frame| frame.draw())
        });
        if code != 0 {
            return Err(code);
        }
        if let Some(p) = previous.as_mut() {
            p.save(&pixels[output]);
        }
        self.previous = previous;
        Ok(())
    }

    fn visit(
        &mut self,
        scene: bae_aex_host::canvas::Scene,
        pictures: Option<canvas::Pictures>,
        visit: impl FnOnce(&Frame<'_>) -> i32,
    ) -> i32 {
        if scene.bins.get(scene.current).is_none() {
            return bad();
        }
        if self.renderer.description.interactive != scene.view.is_some() {
            return bad();
        }
        let _canvas = canvas::Scope::install(scene, pictures);
        if self.renderer.description.interactive && !canvas::attach(&mut self.window) {
            return bad();
        }
        let _doing = crate::crash::doing("renderer frame");
        let mut c = Context {
            r: token(),
            ..self.context
        };
        if let Some(begin) = self.renderer.calls.frame_setup_func0 {
            // SAFETY: both parents are live and render data is an output.
            let code = c.enter(|| unsafe {
                begin(
                    &self.renderer.input,
                    c.g,
                    c.i,
                    c.r,
                    c.global,
                    c.instance,
                    &mut c.render,
                )
            });
            if code != 0 {
                return code;
            }
        }
        let frame = Frame {
            session: self,
            context: c,
        };
        let result = if self.window.is_some() && self.renderer.description.query {
            self.interactive(|| visit(&frame))
        } else {
            visit(&frame)
        };
        if let Some(end) = self.renderer.calls.frame_setdown_func0 {
            // SAFETY: set down this frame's data while both parents live.
            let code = c.enter(|| unsafe {
                end(
                    &self.renderer.input,
                    c.g,
                    c.i,
                    c.r,
                    c.global,
                    c.instance,
                    c.render,
                )
            });
            if result == 0 {
                return code;
            }
        }
        result
    }
}

/// A frame cannot outlive the session or escape the frame callback.
pub struct Frame<'a> {
    session: &'a Session,
    context: Context,
}

impl Frame<'_> {
    /// Invoke the registered draw callback with this frame's own data.
    pub fn draw(&self) -> i32 {
        let c = self.context;
        let Some(draw) = self.session.renderer.calls.render_func else {
            return bad();
        };
        // SAFETY: the table was copied at registration, the code is loaded
        // and all three private handles are owned by this renderer.
        c.enter(|| unsafe {
            draw(
                &self.session.renderer.input,
                c.g,
                c.i,
                c.r,
                c.global,
                c.instance,
                c.render,
            )
        })
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _doing = crate::crash::doing("renderer teardown");
        let c = self.context;
        if let Some(window) = self.window
            && self.renderer.description.query
        {
            let _scope = canvas::query::disposing(window.view());
            self.query(ae::PR_QueryType_INTERACTIVE_WINDOW_DISPOSE as _);
        }
        if !c.i.is_null()
            && let Some(stop) = self.renderer.calls.setdown_instance_func0
        {
            // SAFETY: only a fully initialized instance has a context.
            c.enter(|| unsafe { stop(&self.renderer.input, c.g, c.i, c.global, c.instance) });
        }
        if let Some(window) = self.window.take() {
            window.retire();
        }
        canvas::receipts::retire(c.i);
        self.renderer.setdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_lookup_rejects_wrong_kind_foreign_and_retired_tokens() {
        let _alone = crate::gaps::alone();
        let c = Context {
            g: token(),
            i: token(),
            r: token(),
            global: token(),
            instance: token(),
            render: token(),
            ..Context::default()
        };
        let other = Context {
            g: token(),
            i: token(),
            q: token(),
            ..Context::default()
        };
        let mut i = null_mut();
        let mut data = null_mut();
        // SAFETY: all outputs are writable local slots or deliberately null.
        unsafe {
            c.enter(|| {
                let mut g = null_mut();
                assert_eq!(render_instance(c.r, &mut i), ok());
                assert_eq!(i, c.i);
                assert_eq!(parent_global(i, &mut g), ok());
                assert_eq!(g, c.g);
                assert_eq!(global_data(g, &mut data), ok());
                assert_eq!(data, c.global);
                assert_eq!(render_data(c.r, &mut data), ok());
                assert_eq!(data, c.render);
                assert_ne!(instance_data(c.g.cast(), &mut data), ok());
                assert!(data.is_null());
                assert_ne!(instance_data(c.i, null_mut()), ok());
                other.enter(|| {
                    assert_eq!(query_instance(other.q, &mut i), ok());
                    assert_eq!(i, other.i);
                    assert_ne!(render_instance(c.r, &mut i), ok());
                    assert!(i.is_null());
                    assert_ne!(global_data(c.g, &mut data), ok());
                    assert_eq!(instance_data(other.i, &mut data), ok());
                    assert!(data.is_null());
                    ok()
                });
                assert_eq!(instance_data(c.i, &mut data), ok());
                assert_eq!(data, c.instance);
                ok()
            });
            assert_ne!(instance_data(c.i, &mut data), ok());
            assert!(data.is_null());
            assert_ne!(render_data(null_mut(), &mut data), ok());
        }
    }

    thread_local! {
        static ENDED: Cell<Render> = const { Cell::new(null_mut()) };
    }

    unsafe extern "C" fn fail(
        _: *const ae::PR_InData,
        _: Global,
        _: Instance,
        _: Render,
        _: Data,
        _: Data,
        _: Data,
    ) -> i32 {
        42
    }

    unsafe extern "C" fn finish(
        _: *const ae::PR_InData,
        _: Global,
        _: Instance,
        r: Render,
        _: Data,
        _: Data,
        _: Data,
    ) -> i32 {
        ENDED.set(r);
        43
    }

    fn test_renderer() -> Artisan {
        Artisan {
            name: "Test".into(),
            match_name: "Test".into(),
            interactive: false,
            api: [1, 0],
            version: [1, 0],
            query: false,
            options: false,
            about: false,
        }
    }

    #[test]
    fn registration_owns_global_data_until_setdown_even_without_an_instance() {
        thread_local! {
            static EVENTS: Cell<(u32, u32)> = const { Cell::new((0, 0)) };
        }

        unsafe extern "C" fn setup(_: *const ae::PR_InData, g: Global, out: *mut Data) -> i32 {
            let (started, stopped) = EVENTS.get();
            EVENTS.set((started + 1, stopped));
            if started != 0 {
                return 42;
            }
            // SAFETY: the host passes a local writable handle.
            unsafe { *out = g.cast() };
            ok()
        }

        unsafe extern "C" fn stop(_: *const ae::PR_InData, g: Global, data: Data) -> i32 {
            let (started, stopped) = EVENTS.get();
            if !g.is_null() && data == g.cast() && ACTIVE.get().g == g {
                EVENTS.set((started, stopped + 1));
            }
            ok()
        }

        // SAFETY: all entries are optional function pointers.
        let mut calls: ae::PR_ArtisanEntryPoints = unsafe { std::mem::zeroed() };
        calls.global_setup_func0 = Some(setup);
        calls.global_setdown_func0 = Some(stop);
        let renderer = Renderer::setup(test_renderer(), calls, 1, null_mut()).unwrap();
        assert_eq!(EVENTS.get(), (1, 0));
        // Flat options require an instance setup callback. Its absence
        // must retire the successful registration exactly once.
        assert!(matches!(Session::start(renderer, vec![1]), Err(code) if code == bad()));
        assert_eq!(EVENTS.get(), (1, 1));
        assert!(matches!(
            Renderer::setup(test_renderer(), calls, 1, null_mut()),
            Err(42)
        ));
        assert_eq!(EVENTS.get(), (2, 1));
        assert!(ACTIVE.get().g.is_null());
    }

    #[test]
    fn failed_draw_keeps_its_error_and_retires_the_frame() {
        // SAFETY: every field of the entry table is an optional function.
        let mut calls: ae::PR_ArtisanEntryPoints = unsafe { std::mem::zeroed() };
        calls.render_func = Some(fail);
        calls.frame_setdown_func0 = Some(finish);
        let renderer = Renderer::setup(test_renderer(), calls, 1, null_mut()).unwrap();
        let mut session = Session::start(renderer, Vec::new()).unwrap();
        let scene = || bae_aex_host::canvas::Scene {
            bins: vec![bae_aex_host::canvas::Bin {
                three_d: true,
                layers: vec![0],
            }],
            ..Default::default()
        };
        assert_eq!(session.frame(scene(), |f| f.draw()), 42);
        let failed = ENDED.get();
        assert!(!failed.is_null());
        assert_eq!(session.frame(scene(), |_| 0), 43);
        assert_ne!(failed, ENDED.get());
        assert!(ACTIVE.get().r.is_null());
    }
}
