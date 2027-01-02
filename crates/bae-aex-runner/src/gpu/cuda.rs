use std::ffi::{c_int, c_uint, c_void};

type Result_ = c_int;
type Device = c_int;
type Context = *mut c_void;
type Stream = *mut c_void;
type DevicePtr = u64;

/// The NVIDIA driver's CUDA, loaded at run time (no CUDA SDK): device 0,
/// its primary context and a stream plug-ins queue work on.
pub(super) struct Cuda {
    pub(super) _library: libloading::Library,
    pub(super) device: Device,
    pub(super) context: Context,
    pub(super) stream: Stream,
    push: unsafe extern "system" fn(Context) -> Result_,
    pop: unsafe extern "system" fn(*mut Context) -> Result_,
    mem_alloc: unsafe extern "system" fn(*mut DevicePtr, usize) -> Result_,
    mem_free: unsafe extern "system" fn(DevicePtr) -> Result_,
    to_device: unsafe extern "system" fn(DevicePtr, *const c_void, usize) -> Result_,
    to_host: unsafe extern "system" fn(*mut c_void, DevicePtr, usize) -> Result_,
    pub(super) sync: unsafe extern "system" fn(Stream) -> Result_,
}

// SAFETY: CUDA contexts and streams may be used from any thread with the
// context pushed, which every call here does.
unsafe impl Send for Cuda {}
// SAFETY: as above.
unsafe impl Sync for Cuda {}

fn check(what: &str, r: Result_) -> Result<(), String> {
    if r == 0 {
        Ok(())
    } else {
        Err(format!("{what} failed ({r})"))
    }
}

impl Cuda {
    pub(super) fn open() -> Result<Cuda, String> {
        // SAFETY: the NVIDIA driver's library; its exports have these
        // C signatures (CUDA driver API).
        unsafe {
            let library = libloading::Library::new(if cfg!(windows) {
                "nvcuda.dll"
            } else {
                "libcuda.so.1"
            })
            .map_err(|e| format!("no NVIDIA CUDA driver: {e}"))?;
            macro_rules! get {
                ($name:literal) => {
                    *library
                        .get(concat!($name, "\0").as_bytes())
                        .map_err(|e| format!("{}: {e}", $name))?
                };
            }
            let init: unsafe extern "system" fn(c_uint) -> Result_ = get!("cuInit");
            let device_get: unsafe extern "system" fn(*mut Device, c_int) -> Result_ =
                get!("cuDeviceGet");
            let retain: unsafe extern "system" fn(*mut Context, Device) -> Result_ =
                get!("cuDevicePrimaryCtxRetain");
            let stream_create: unsafe extern "system" fn(*mut Stream, c_uint) -> Result_ =
                get!("cuStreamCreate");
            let push: unsafe extern "system" fn(Context) -> Result_ = get!("cuCtxPushCurrent_v2");
            let pop: unsafe extern "system" fn(*mut Context) -> Result_ =
                get!("cuCtxPopCurrent_v2");
            check("cuInit", init(0))?;
            let mut device = 0;
            check("cuDeviceGet", device_get(&mut device, 0))?;
            let mut context = std::ptr::null_mut();
            check("cuDevicePrimaryCtxRetain", retain(&mut context, device))?;
            check("cuCtxPushCurrent", push(context))?;
            let mut stream = std::ptr::null_mut();
            let made = check("cuStreamCreate", stream_create(&mut stream, 0));
            let mut popped = std::ptr::null_mut();
            pop(&mut popped);
            made?;
            Ok(Cuda {
                device,
                context,
                stream,
                push,
                pop,
                mem_alloc: get!("cuMemAlloc_v2"),
                mem_free: get!("cuMemFree_v2"),
                to_device: get!("cuMemcpyHtoD_v2"),
                to_host: get!("cuMemcpyDtoH_v2"),
                sync: get!("cuStreamSynchronize"),
                _library: library,
            })
        }
    }

    /// Runs `f` with the context current.
    pub(super) fn with<T>(&self, f: impl FnOnce() -> T) -> T {
        // SAFETY: the device's own context.
        unsafe { (self.push)(self.context) };
        let r = f();
        let mut popped = std::ptr::null_mut();
        // SAFETY: pops the context pushed above.
        unsafe { (self.pop)(&mut popped) };
        r
    }

    pub(super) fn alloc(&self, bytes: usize) -> Result<*mut c_void, String> {
        let mut p: DevicePtr = 0;
        self.with(|| {
            // SAFETY: an out pointer and a size.
            let r = unsafe { (self.mem_alloc)(&mut p, bytes.max(1)) };
            check("cuMemAlloc", r)
        })?;
        Ok(p as usize as *mut c_void)
    }

    pub(super) fn free(&self, memory: *mut c_void) {
        // SAFETY: memory `alloc` made.
        self.with(|| unsafe { (self.mem_free)(memory as usize as DevicePtr) });
    }

    pub(super) fn write(&self, memory: *mut c_void, bytes: &[u8]) -> Result<(), String> {
        self.with(|| {
            // SAFETY: the plug-ins' work first; then `bytes` into device
            // memory at least that long.
            unsafe {
                check("cuStreamSynchronize", (self.sync)(self.stream))?;
                check(
                    "cuMemcpyHtoD",
                    (self.to_device)(
                        memory as usize as DevicePtr,
                        bytes.as_ptr().cast(),
                        bytes.len(),
                    ),
                )
            }
        })
    }

    pub(super) fn read(&self, memory: *mut c_void, bytes: &mut [u8]) -> Result<(), String> {
        self.with(|| {
            // SAFETY: as in `write`, the other way.
            unsafe {
                check("cuStreamSynchronize", (self.sync)(self.stream))?;
                check(
                    "cuMemcpyDtoH",
                    (self.to_host)(
                        bytes.as_mut_ptr().cast(),
                        memory as usize as DevicePtr,
                        bytes.len(),
                    ),
                )
            }
        })
    }
}
