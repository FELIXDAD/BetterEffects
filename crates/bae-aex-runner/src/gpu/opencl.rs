//! OpenCL buffers on the runner's in-order command queue. No driver is bundled.
//! The API is loaded only when higher-priority devices were declined.
use libloading::Library;
use std::ffi::{c_char, c_void};
use std::ptr::{null, null_mut};

type Handle = *mut c_void;
type Notify = unsafe extern "system" fn(*const c_char, *const c_void, usize, Handle);
type Release = unsafe extern "system" fn(Handle) -> i32;
type Transfer<T> = unsafe extern "system" fn(
    Handle,
    Handle,
    u32,
    usize,
    usize,
    T,
    u32,
    *const Handle,
    *mut Handle,
) -> i32;

pub(super) struct OpenCl {
    pub platform: Handle,
    pub device: Handle,
    pub context: Handle,
    pub queue: Handle,
    pub(super) buffer: unsafe extern "system" fn(Handle, u64, usize, Handle, *mut i32) -> Handle,
    upload: Transfer<*const c_void>,
    download: Transfer<Handle>,
    release: Release,
    release_queue: Release,
    release_context: Release,
    pub(super) _library: Library,
}

// SAFETY: OpenCL queues, contexts and memory objects can be used from other
// threads. This instance owns the queue and context until the last borrow ends.
unsafe impl Send for OpenCl {}
// SAFETY: no mutable Rust data is accessed through these opaque handles.
unsafe impl Sync for OpenCl {}

fn check(code: i32) -> Result<(), String> {
    if code == 0 {
        Ok(())
    } else {
        Err(format!("OpenCL error {code}"))
    }
}

fn loader() -> Result<Library, libloading::Error> {
    // SAFETY: load the operating system's OpenCL dispatch library only.
    #[cfg(windows)]
    unsafe {
        let flags = windows_sys::Win32::System::LibraryLoader::LOAD_LIBRARY_SEARCH_SYSTEM32;
        libloading::os::windows::Library::load_with_flags("OpenCL.dll", flags).map(Into::into)
    }
    #[cfg(target_os = "linux")]
    // SAFETY: same ICD interface for the Linux test runner.
    unsafe {
        Library::new("libOpenCL.so.1")
    }
}

impl OpenCl {
    pub fn open() -> Result<Self, String> {
        let library = loader().map_err(|e| e.to_string())?;
        let missing = |e: libloading::Error| e.to_string();
        type Platforms = unsafe extern "system" fn(u32, *mut Handle, *mut u32) -> i32;
        type Devices = unsafe extern "system" fn(Handle, u64, u32, *mut Handle, *mut u32) -> i32;
        type Context = unsafe extern "system" fn(
            *const isize,
            u32,
            *const Handle,
            Option<Notify>,
            Handle,
            *mut i32,
        ) -> Handle;
        type Queue = unsafe extern "system" fn(Handle, Handle, u64, *mut i32) -> Handle;
        // SAFETY: the OpenCL 1.2 entry points have these signatures. Resolve all
        // symbols before owning any resources. Each handle is valid for this ICD.
        unsafe {
            let platforms = *library
                .get::<Platforms>(b"clGetPlatformIDs")
                .map_err(missing)?;
            let devices = *library.get::<Devices>(b"clGetDeviceIDs").map_err(missing)?;
            let context = *library
                .get::<Context>(b"clCreateContext")
                .map_err(missing)?;
            let queue = *library
                .get::<Queue>(b"clCreateCommandQueue")
                .map_err(missing)?;
            let release_context = *library
                .get::<Release>(b"clReleaseContext")
                .map_err(missing)?;
            let release_queue = *library.get(b"clReleaseCommandQueue").map_err(missing)?;
            let release = *library.get(b"clReleaseMemObject").map_err(missing)?;
            let buffer = *library.get(b"clCreateBuffer").map_err(missing)?;
            let upload = *library.get(b"clEnqueueWriteBuffer").map_err(missing)?;
            let download = *library.get(b"clEnqueueReadBuffer").map_err(missing)?;

            const GPU: u64 = 1 << 2;
            let kind = GPU;
            #[cfg(target_os = "linux")]
            let kind = if std::env::var_os("BAE_AEX_SOFTWARE_OPENCL").is_some() {
                1 << 1
            } else {
                kind
            };
            let mut ids = [null_mut(); 16];
            check(platforms(ids.len() as u32, ids.as_mut_ptr(), null_mut()))?;
            for platform in ids.into_iter().filter(|id| !id.is_null()) {
                let mut candidates = [null_mut(); 16];
                if devices(
                    platform,
                    kind,
                    candidates.len() as u32,
                    candidates.as_mut_ptr(),
                    null_mut(),
                ) != 0
                {
                    continue;
                }
                const CONTEXT_PLATFORM: isize = 0x1084;
                let props = [CONTEXT_PLATFORM, platform as isize, 0];
                for device in candidates.into_iter().filter(|d| !d.is_null()) {
                    let mut code = 0;
                    let ctx = context(props.as_ptr(), 1, &device, None, null_mut(), &mut code);
                    if code != 0 || ctx.is_null() {
                        continue;
                    }
                    // Zero properties request an in-order queue. The blocking read
                    // below consequently observes all the plug-in's earlier commands.
                    let q = queue(ctx, device, 0, &mut code);
                    if code != 0 || q.is_null() {
                        release_context(ctx);
                        continue;
                    }
                    return Ok(Self {
                        platform,
                        device,
                        context: ctx,
                        queue: q,
                        buffer,
                        upload,
                        download,
                        release,
                        release_queue,
                        release_context,
                        _library: library,
                    });
                }
            }
        }
        Err("no available OpenCL device".into())
    }

    pub fn alloc(&self, bytes: usize) -> Result<Handle, String> {
        let mut code = 0;
        // SAFETY: CL_MEM_READ_WRITE, driver-owned storage, valid context.
        let memory = unsafe { (self.buffer)(self.context, 1, bytes.max(1), null_mut(), &mut code) };
        check(code)?;
        if memory.is_null() {
            return Err("null OpenCL buffer".into());
        }
        Ok(memory)
    }

    pub fn free(&self, memory: Handle) {
        if !memory.is_null() {
            // SAFETY: the caller returns a cl_mem allocated by this device.
            unsafe { (self.release)(memory) };
        }
    }

    pub fn write(&self, memory: Handle, bytes: &[u8]) -> Result<(), String> {
        if bytes.is_empty() {
            return Ok(());
        }
        // SAFETY: a blocking write keeps the pointer valid until the transfer is complete.
        check(unsafe {
            (self.upload)(
                self.queue,
                memory,
                1,
                0,
                bytes.len(),
                bytes.as_ptr().cast(),
                0,
                null(),
                null_mut(),
            )
        })
    }

    pub fn read(&self, memory: Handle, bytes: &mut [u8]) -> Result<(), String> {
        if bytes.is_empty() {
            return Ok(());
        }
        // SAFETY: a blocking read writes at most the length of the exclusive output slice.
        check(unsafe {
            (self.download)(
                self.queue,
                memory,
                1,
                0,
                bytes.len(),
                bytes.as_mut_ptr().cast(),
                0,
                null(),
                null_mut(),
            )
        })
    }
}

impl Drop for OpenCl {
    fn drop(&mut self) {
        // SAFETY: these are our references and the loader still lives.
        unsafe {
            (self.release_queue)(self.queue);
            (self.release_context)(self.context);
        }
    }
}

#[test]
#[ignore = "requires an installed OpenCL implementation"]
fn opencl_buffers_preserve_all_slots_and_reject_oversized_reads() {
    let cl = OpenCl::open().unwrap();
    let data: Vec<u8> = (0..=255).cycle().take(17 * 5 * 16).collect();
    let p = cl.alloc(data.len()).unwrap();
    cl.write(p, &data).unwrap();
    let mut result = vec![0; data.len()];
    cl.read(p, &mut result).unwrap();
    assert_eq!(result, data);
    result.push(0);
    assert!(cl.read(p, &mut result).is_err());
    cl.free(p);
}
