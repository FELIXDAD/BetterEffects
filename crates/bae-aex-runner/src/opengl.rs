//! The OpenGL context After Effects draws its panels with: it is current whenever AE
//! calls a plug-in from there, and in no command of a frame (measured in AE 26.2.1,
//! macOS). Plug-ins that draw their own controls make what they need in it, and
//! delete it in it: without one, OpenGL reads from an address of nothing.
//!
//! A plug-in can also ask for a separate offscreen context through the
//! device suite. Only this explicit request can load OpenGL for it.

#[cfg(target_os = "macos")]
pub(crate) use mac::offscreen;

/// Makes `cmd` find a context as in AE, or none.
pub(crate) fn before(cmd: u32) {
    #[cfg(target_os = "macos")]
    mac::before(cmd);
    #[cfg(not(target_os = "macos"))]
    let _ = cmd;
}

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::Cell;
    use std::ffi::{CStr, c_char, c_int, c_void};
    use std::ptr::{null, null_mut};

    use after_effects_sys as ae;

    type Context = *mut c_void;

    unsafe extern "C" {
        fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
        fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    const RTLD_LAZY: c_int = 0x1;
    const RTLD_NOLOAD: c_int = 0x10;

    type Choose = unsafe extern "C" fn(*const u32, *mut *mut c_void, *mut c_int) -> c_int;
    type Create = unsafe extern "C" fn(*mut c_void, Context, *mut Context) -> c_int;
    type Free = unsafe extern "C" fn(*mut c_void) -> c_int;
    type Current = unsafe extern "C" fn() -> Context;
    type Set = unsafe extern "C" fn(Context) -> c_int;

    /// The functions of OpenGL's own library.
    #[derive(Clone, Copy)]
    struct Gl {
        choose: Choose,
        create: Create,
        free_format: Free,
        current: Current,
        set: Set,
    }

    impl Gl {
        /// Where a plug-in has it loaded.
        fn loaded() -> Option<Gl> {
            Self::open(RTLD_LAZY | RTLD_NOLOAD)
        }

        fn open(mode: c_int) -> Option<Gl> {
            const LIBRARY: &CStr = c"/System/Library/Frameworks/OpenGL.framework/OpenGL";
            // SAFETY: a fixed system library and its public C functions.
            unsafe {
                let library = dlopen(LIBRARY.as_ptr(), mode);
                if library.is_null() {
                    return None;
                }
                let get = |name: &CStr| {
                    let f = dlsym(library, name.as_ptr());
                    (!f.is_null()).then_some(f)
                };
                let choose = get(c"CGLChoosePixelFormat")?;
                let create = get(c"CGLCreateContext")?;
                let free_format = get(c"CGLDestroyPixelFormat")?;
                let current = get(c"CGLGetCurrentContext")?;
                let set = get(c"CGLSetCurrentContext")?;
                Some(Gl {
                    choose: std::mem::transmute::<*mut c_void, Choose>(choose),
                    create: std::mem::transmute::<*mut c_void, Create>(create),
                    free_format: std::mem::transmute::<*mut c_void, Free>(free_format),
                    current: std::mem::transmute::<*mut c_void, Current>(current),
                    set: std::mem::transmute::<*mut c_void, Set>(set),
                })
            }
        }

        /// A context of the kind that needs no window.
        fn context(&self) -> Context {
            // kCGLPFAAllowOfflineRenderers
            let wanted = [96u32, 0];
            let (mut format, mut context, mut count) = (null_mut(), null_mut(), 0);
            // SAFETY: a list ended by 0, and places for the answers.
            unsafe {
                if (self.choose)(wanted.as_ptr(), &mut format, &mut count) != 0 || format.is_null()
                {
                    return null_mut();
                }
                if (self.create)(format, null::<c_void>().cast_mut(), &mut context) != 0 {
                    context = null_mut();
                }
                (self.free_format)(format);
            }
            context
        }
    }

    /// Like the Metal device this lives until the runner exits. Merely
    /// asking for the handle must not change the calling thread's context.
    pub(crate) fn offscreen() -> Context {
        static HANDLE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
        let address = HANDLE
            .get_or_init(|| Gl::open(RTLD_LAZY).map_or(0, |gl| gl.context().expose_provenance()));
        std::ptr::with_exposed_provenance_mut(*address)
    }

    thread_local! {
        /// This thread's context, once a plug-in could use one.
        static OURS: Cell<Option<(Gl, Context)>> = const { Cell::new(None) };
    }

    pub(super) fn before(cmd: u32) {
        let frame = [
            ae::PF_Cmd_FRAME_SETUP,
            ae::PF_Cmd_RENDER,
            ae::PF_Cmd_FRAME_SETDOWN,
            ae::PF_Cmd_SMART_PRE_RENDER,
            ae::PF_Cmd_SMART_RENDER,
            ae::PF_Cmd_SMART_RENDER_GPU,
        ]
        .contains(&cmd);
        // (Data are made, copied and compared in frames too.)
        if cmd == ae::PF_Cmd_ARBITRARY_CALLBACK {
            return;
        }
        let ours = OURS.get().or_else(|| {
            let gl = (!frame).then(Gl::loaded)??;
            let ours = (gl, gl.context());
            OURS.set(Some(ours));
            Some(ours)
        });
        let Some((gl, context)) = ours else {
            return;
        };
        // SAFETY: this thread's context, or none. One the plug-in left current
        // is its own to put away.
        unsafe {
            let current = (gl.current)();
            if frame && current == context {
                (gl.set)(null_mut());
            } else if !frame && current.is_null() {
                (gl.set)(context);
            }
        }
    }
    #[cfg(test)]
    mod tests {
        use super::*;

        // A device context is a loan to the plug-in, not the current
        // context of this thread or the one a panel uses for drawing.
        #[test]
        fn metal_device_lends_one_offscreen_context_without_binding_it() {
            let library = c"/System/Library/Frameworks/OpenGL.framework/OpenGL";
            // SAFETY: system GL and a fresh test thread, with no external windows.
            unsafe {
                dlopen(library.as_ptr(), RTLD_LAZY);
                let gl = Gl::loaded().unwrap();
                let previous = (gl.current)();
                let info = crate::gpu::GPU_DEVICE_SUITE.GetDeviceInfo.unwrap();
                let mut device: ae::PF_GPUDeviceInfo = std::mem::zeroed();
                assert_eq!(info(null_mut(), 0, &mut device), 0);
                assert_eq!(
                    device.device_framework,
                    ae::PF_GPU_Framework_METAL as ae::PF_GPU_Framework
                );
                assert!(!device.devicePV.is_null() && !device.command_queuePV.is_null());
                assert!(device.platformPV.is_null() && device.contextPV.is_null());
                assert!(device.offscreen_opengl_devicePV.is_null());
                let offscreen = device.offscreen_opengl_contextPV;
                assert!(!offscreen.is_null());
                assert_ne!(offscreen, previous);
                assert_eq!((gl.current)(), previous);
                assert_eq!((gl.set)(offscreen), 0);
                let bound = (gl.current)();
                assert_eq!((gl.set)(previous), 0);
                assert_eq!(bound, offscreen);
                assert_eq!(info(null_mut(), 0, &mut device), 0);
                assert_eq!(device.offscreen_opengl_contextPV, offscreen);
                assert_eq!((gl.current)(), previous);
            }
        }

        /// As in AE: one is current when a control is drawn, none in a frame, and it
        /// is the same one after it.
        #[test]
        fn a_context_is_current_but_in_frames() {
            let library = c"/System/Library/Frameworks/OpenGL.framework/OpenGL";
            // SAFETY: a system library.
            unsafe { dlopen(library.as_ptr(), RTLD_LAZY) };
            let gl = Gl::loaded().expect("it was loaded just now");
            // SAFETY: the function has no arguments.
            let current = || unsafe { (gl.current)() };
            assert!(current().is_null());
            before(ae::PF_Cmd_EVENT);
            let drawn_in = current();
            if OURS.get().is_some_and(|(_, context)| context.is_null()) {
                // A machine that has no OpenGL to give.
                return;
            }
            assert!(!drawn_in.is_null());
            before(ae::PF_Cmd_SMART_RENDER);
            assert!(current().is_null());
            before(ae::PF_Cmd_UPDATE_PARAMS_UI);
            assert_eq!(current(), drawn_in);
        }
    }
}
