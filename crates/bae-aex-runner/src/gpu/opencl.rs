//! OpenCL 2.0+ buffers on the runner's in-order command queue.
//! Resolve the system ICD only after the preferred devices are declined.
use libloading::Library;
use std::ffi::c_void;
use std::ptr::{null, null_mut};

type Handle = *mut c_void;
type Release = unsafe extern "system" fn(Handle) -> i32;
type Transfer<P> = unsafe extern "system" fn(
    Handle,
    Handle,
    u32,
    usize,
    usize,
    P,
    u32,
    *const Handle,
    *mut Handle,
) -> i32;
type ContextNotice =
    unsafe extern "system" fn(*const std::ffi::c_char, *const c_void, usize, Handle);

pub(super) struct OpenCl {
    pub platform: Handle,
    pub device: Handle,
    pub context: Handle,
    pub queue: Handle,
    buffer: unsafe extern "system" fn(Handle, u64, usize, Handle, *mut i32) -> Handle,
    read: Transfer<Handle>,
    write: Transfer<*const c_void>,
    free: Release,
    release_queue: Release,
    release_context: Release,
    _library: Library,
}

// SAFETY: OpenCL 2+ permits calls on a queue and context from multiple
// threads. The handles are immutable and kept until the last use.
unsafe impl Send for OpenCl {}
// SAFETY: OpenCL operations here do not modify any host-side state.
unsafe impl Sync for OpenCl {}

fn check(op: &str, code: i32) -> Result<(), String> {
    if code == 0 {
        Ok(())
    } else {
        Err(format!("{op}: OpenCL {code}"))
    }
}

fn ids(list: impl Fn(u32, *mut Handle, *mut u32) -> i32) -> Result<Vec<Handle>, String> {
    let mut count = 0;
    check("enumeration", list(0, null_mut(), &mut count))?;
    if count == 0 || count > 1024 {
        return Err("invalid OpenCL enumeration count".into());
    }
    let mut items = vec![null_mut(); count as usize];
    check("enumeration", list(count, items.as_mut_ptr(), null_mut()))?;
    items.retain(|h| !h.is_null());
    Ok(items)
}

impl OpenCl {
    pub(super) fn open(kind: u64) -> Result<Self, String> {
        // SAFETY: Only the system OpenCL loader is loaded. Each entry point
        // is used with its Khronos C ABI, and cannot outlive this library.
        unsafe {
            #[cfg(windows)]
            let library: Library = {
                use libloading::os::windows::{LOAD_LIBRARY_SEARCH_SYSTEM32, Library as Dll};
                Dll::load_with_flags("OpenCL.dll", LOAD_LIBRARY_SEARCH_SYSTEM32)
                    .map_err(|e| e.to_string())?
                    .into()
            };
            #[cfg(target_os = "linux")]
            let library = Library::new("libOpenCL.so.1").map_err(|e| e.to_string())?;
            macro_rules! get {
                ($name:literal) => {
                    *library
                        .get(concat!($name, "\0").as_bytes())
                        .map_err(|e| e.to_string())?
                };
            }
            let platforms: unsafe extern "system" fn(u32, *mut Handle, *mut u32) -> i32 =
                get!("clGetPlatformIDs");
            let devices: unsafe extern "system" fn(Handle, u64, u32, *mut Handle, *mut u32) -> i32 =
                get!("clGetDeviceIDs");
            let info: unsafe extern "system" fn(Handle, u32, usize, Handle, *mut usize) -> i32 =
                get!("clGetDeviceInfo");
            let create: unsafe extern "system" fn(
                *const isize,
                u32,
                *const Handle,
                Option<ContextNotice>,
                Handle,
                *mut i32,
            ) -> Handle = get!("clCreateContext");
            let queue: unsafe extern "system" fn(Handle, Handle, *const u64, *mut i32) -> Handle =
                get!("clCreateCommandQueueWithProperties");
            // Resolve every symbol before creating the first object.
            let buffer = get!("clCreateBuffer");
            let read = get!("clEnqueueReadBuffer");
            let write = get!("clEnqueueWriteBuffer");
            let free = get!("clReleaseMemObject");
            let release_context: Release = get!("clReleaseContext");
            let release_queue = get!("clReleaseCommandQueue");
            for platform in ids(|n, p, c| platforms(n, p, c))? {
                let Ok(list) = ids(|n, p, c| devices(platform, kind, n, p, c)) else {
                    continue;
                };
                for device in list {
                    let mut version = [0u8; 256];
                    const DEVICE_VERSION: u32 = 0x102f;
                    if info(
                        device,
                        DEVICE_VERSION,
                        version.len(),
                        version.as_mut_ptr().cast(),
                        null_mut(),
                    ) != 0
                        || !supported(&version)
                    {
                        continue;
                    }
                    const CONTEXT_PLATFORM: isize = 0x1084;
                    let props = [CONTEXT_PLATFORM, platform as isize, 0];
                    let mut error = 0;
                    let context = create(props.as_ptr(), 1, &device, None, null_mut(), &mut error);
                    if context.is_null() {
                        continue;
                    }
                    let queue = queue(context, device, null(), &mut error);
                    if queue.is_null() {
                        release_context(context);
                        continue;
                    }
                    return Ok(Self {
                        platform,
                        device,
                        context,
                        queue,
                        buffer,
                        read,
                        write,
                        free,
                        release_queue,
                        release_context,
                        _library: library,
                    });
                }
            }
        }
        Err("no suitable OpenCL 2.0 device".into())
    }

    pub(super) fn alloc(&self, len: usize) -> Result<Handle, String> {
        let mut code = 0;
        // SAFETY: a live context, read/write access, no borrowed host pointer.
        let memory = unsafe { (self.buffer)(self.context, 1, len.max(1), null_mut(), &mut code) };
        check("clCreateBuffer", code)?;
        if memory.is_null() {
            return Err("missing OpenCL buffer".into());
        }
        Ok(memory)
    }

    pub(super) fn free(&self, memory: Handle) {
        if !memory.is_null() {
            // SAFETY: a buffer created for this world. Queued work holds its own references.
            unsafe {
                (self.free)(memory);
            }
        }
    }

    pub(super) fn write(&self, memory: Handle, bytes: &[u8]) -> Result<(), String> {
        if bytes.is_empty() {
            return Ok(());
        }
        // SAFETY: blocking upload. The driver reads the slice only during this call.
        check("clEnqueueWriteBuffer", unsafe {
            (self.write)(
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

    pub(super) fn read(&self, memory: Handle, bytes: &mut [u8]) -> Result<(), String> {
        if bytes.is_empty() {
            return Ok(());
        }
        // SAFETY: the blocking read on the plug-in's queue waits for earlier commands.
        check("clEnqueueReadBuffer", unsafe {
            (self.read)(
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

fn supported(version: &[u8]) -> bool {
    version
        .strip_prefix(b"OpenCL ")
        .and_then(|v| v.first())
        .is_some_and(|v| matches!(v, b'2'..=b'9'))
}

impl Drop for OpenCl {
    fn drop(&mut self) {
        // SAFETY: the queue and context each own one reference. The library
        // is still loaded until after this method returns.
        unsafe {
            (self.release_queue)(self.queue);
            (self.release_context)(self.context);
        }
    }
}

#[test]
fn opencl_versions_match_the_ae_26_minimum() {
    assert!(!supported(b"OpenCL 1.2"));
    assert!(!supported(b""));
    assert!(supported(b"OpenCL 2.0 vendor"));
    assert!(supported(b"OpenCL 3.0"));
}

#[cfg(all(test, target_os = "linux"))]
#[test]
#[ignore = "requires a CPU OpenCL ICD"]
fn opencl_world_is_writable_by_an_external_queue_client() {
    use super::{Backend, Device, new_world};
    let cl = OpenCl::open(2).unwrap();
    let device = Device {
        backend: Backend::OpenCl(cl),
        host: Default::default(),
    };
    let info = device.info();
    assert_eq!(super::framework_name(info.device_framework), "OpenCL");
    assert!(!info.platformPV.is_null() && !info.devicePV.is_null() && !info.contextPV.is_null());
    let a = new_world(&device, 7, 3, false).unwrap();
    let b = new_world(&device, 7, 3, true).unwrap();
    let src = a.data.cast();
    let dst = b.data.cast();
    let data: Vec<u8> = (0..7 * 3 * 16).map(|i| (i % 253) as u8).collect();
    device.write(src, &data).unwrap();
    let mut output = vec![1; data.len()];
    device.read(dst, &mut output).unwrap();
    assert!(output.iter().all(|v| *v == 0));
    // SAFETY: a client uses only the supplied queue and the two live cl_mem
    // objects. The command uses the public clEnqueueCopyBuffer ABI.
    unsafe {
        let library = Library::new("libOpenCL.so.1").unwrap();
        let copy: unsafe extern "system" fn(
            Handle,
            Handle,
            Handle,
            usize,
            usize,
            usize,
            u32,
            *const Handle,
            *mut Handle,
        ) -> i32 = *library.get(b"clEnqueueCopyBuffer\0").unwrap();
        assert_eq!(
            copy(
                info.command_queuePV,
                src,
                dst,
                0,
                0,
                data.len(),
                0,
                null(),
                null_mut()
            ),
            0
        );
    }
    device.read(dst, &mut output).unwrap();
    assert_eq!(output, data);
    device.free(src);
    device.free(dst);
}

#[cfg(all(test, target_os = "linux"))]
#[test]
#[ignore = "requires a CPU OpenCL ICD and BAE_TEST_OPENCL_CPU"]
fn enumerate_opencl_before_gpu_device_setup() {
    use after_effects_sys as ae;
    use std::ptr::null_mut;
    let basic = crate::host::suites();
    let name = ae::kPFGPUDeviceSuite.as_ptr().cast();
    let mut suite = std::ptr::null();
    let mut count = 0;
    // SAFETY: the suite is acquired from the live runner and used before
    // release. These device queries do not require a render instance.
    unsafe {
        assert_eq!((*basic).AcquireSuite.unwrap()(name, 1, &mut suite), 0);
        let s = &*suite.cast::<ae::PF_GPUDeviceSuite1>();
        assert_eq!(s.GetDeviceCount.unwrap()(null_mut(), &mut count), 0);
        assert_eq!(count, 1);
        let mut info: ae::PF_GPUDeviceInfo = std::mem::zeroed();
        assert_eq!(s.GetDeviceInfo.unwrap()(null_mut(), 0, &mut info), 0);
        assert_eq!(
            info.device_framework,
            ae::PF_GPU_Framework_OPENCL as ae::PF_GPU_Framework
        );
        assert!(!info.platformPV.is_null() && !info.devicePV.is_null());
        assert!(!info.contextPV.is_null() && !info.command_queuePV.is_null());
        assert_ne!(s.GetDeviceInfo.unwrap()(null_mut(), 1, &mut info), 0);
        assert_eq!((*basic).ReleaseSuite.unwrap()(name, 1), 0);
    }
}
