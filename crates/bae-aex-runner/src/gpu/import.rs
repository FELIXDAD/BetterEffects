//! Dedicated device frames from the editor, on the same adapter. One
//! allocation per frame-memory generation, not one per plane or callback.
use super::{Handle, check, cuda::Cuda, ofx_api::Resident};
use bae_ipc::shm::DeviceFrame;
use std::{fs::File, ptr::null_mut};

fn symbol<T: Copy>(library: &libloading::Library, name: &[u8]) -> Option<T> {
    // SAFETY: private to this module. Each invocation below pairs a driver
    // entry point with its C ABI. Devices and their libraries are static.
    unsafe { library.get::<T>(name).ok().map(|f| *f) }
}

#[repr(C)]
struct CudaImport {
    kind: u32,
    handle: [usize; 2],
    size: u64,
    flags: u32,
    reserved: [u32; 16],
}
#[repr(C)]
struct CudaBuffer {
    offset: u64,
    size: u64,
    flags: u32,
    reserved: [u32; 16],
}

struct CudaFrame {
    device: &'static Cuda,
    external: Handle,
    destroy: unsafe extern "system" fn(Handle) -> i32,
    base: u64,
    bytes: u64,
}

pub(super) fn cuda(
    device: &'static Cuda,
    desc: DeviceFrame,
    file: File,
) -> Option<Box<dyn Resident>> {
    let lib = &device._library;
    let import: unsafe extern "system" fn(*mut Handle, *const CudaImport) -> i32 =
        symbol(lib, b"cuImportExternalMemory")?;
    let map: unsafe extern "system" fn(*mut u64, Handle, *const CudaBuffer) -> i32 =
        symbol(lib, b"cuExternalMemoryGetMappedBuffer")?;
    let destroy = symbol(lib, b"cuDestroyExternalMemory")?;
    let mut adapter = [0u8; 16];
    #[cfg(target_os = "linux")]
    let (kind, handle) = {
        use std::os::fd::AsRawFd;
        let uuid: unsafe extern "system" fn(*mut u8, i32) -> i32 =
            symbol(lib, b"cuDeviceGetUuid_v2").or_else(|| symbol(lib, b"cuDeviceGetUuid"))?;
        // SAFETY: CUDA writes the adapter's sixteen-byte UUID.
        check(unsafe { uuid(adapter.as_mut_ptr(), device.device) }).ok()?;
        (1, file.as_raw_fd() as usize)
    };
    #[cfg(windows)]
    let (kind, handle) = {
        use std::os::windows::io::AsRawHandle;
        let luid: unsafe extern "system" fn(*mut u8, *mut u32, i32) -> i32 =
            symbol(lib, b"cuDeviceGetLuid")?;
        let mut node = 0;
        // SAFETY: LUID uses eight bytes of the zero-extended identifier.
        check(unsafe { luid(adapter.as_mut_ptr(), &mut node, device.device) }).ok()?;
        if node & 1 == 0 {
            return None;
        }
        (5, file.as_raw_handle() as usize)
    };
    if adapter != desc.adapter {
        return None;
    }
    let spec = CudaImport {
        kind,
        handle: [handle, 0],
        size: desc.allocation,
        flags: 1,
        reserved: [0; 16],
    };
    let buffer = CudaBuffer {
        offset: 0,
        size: desc.bytes,
        flags: 0,
        reserved: [0; 16],
    };
    let mut external = null_mut();
    // SAFETY: one dedicated allocation exported by this adapter, and a
    // writable output handle. CUDA consumes the FD only on successful import.
    check(device.with(|| unsafe { import(&mut external, &spec) })).ok()?;
    #[cfg(target_os = "linux")]
    std::mem::forget(file);
    let mut frame = CudaFrame {
        device,
        external,
        destroy,
        base: 0,
        bytes: desc.bytes,
    };
    // SAFETY: the mapped prefix never exceeds the imported allocation.
    check(device.with(|| unsafe { map(&mut frame.base, external, &buffer) })).ok()?;
    Some(Box::new(frame))
}

impl Drop for CudaFrame {
    fn drop(&mut self) {
        if self.base != 0 {
            self.device.free(self.base as Handle);
        }
        // SAFETY: only this owner destroys the import, after freeing its mapping.
        self.device
            .with(|| unsafe { (self.destroy)(self.external) });
    }
}
impl Resident for CudaFrame {
    fn acquire(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn plane(&mut self, offset: usize, len: usize) -> Result<Handle, String> {
        if offset
            .checked_add(len)
            .is_none_or(|n| n as u64 > self.bytes)
        {
            return Err("Invalid CUDA plane".into());
        }
        Ok((self.base + offset as u64) as Handle)
    }
    fn release(&mut self) -> Result<(), String> {
        // SAFETY: finish this frame on the device's live stream.
        check(
            self.device
                .with(|| unsafe { (self.device.sync)(self.device.stream) }),
        )
    }
    fn read(&self, bytes: &mut [u8]) -> Result<(), String> {
        if bytes.len() as u64 > self.bytes {
            return Err("Short CUDA frame".into());
        }
        self.device.read(self.base as Handle, bytes)
    }
    fn write(&self, bytes: &[u8]) -> Result<(), String> {
        if bytes.len() as u64 > self.bytes {
            return Err("Short CUDA frame".into());
        }
        self.device.write(self.base as Handle, bytes)
    }
}

#[cfg(target_os = "linux")]
pub(super) use cl::opencl;
#[cfg(target_os = "linux")]
mod cl {
    use super::super::super::opencl::OpenCl;
    use super::*;
    use std::{ffi::CStr, os::fd::AsRawFd, ptr::null};
    type Access = unsafe extern "system" fn(
        Handle,
        u32,
        *const Handle,
        u32,
        *const Handle,
        *mut Handle,
    ) -> i32;
    type SubBuffer = unsafe extern "system" fn(Handle, u64, u32, *const usize, *mut i32) -> Handle;
    type Finish = unsafe extern "system" fn(Handle) -> i32;
    struct ClFrame {
        device: &'static OpenCl,
        base: Handle,
        bytes: u64,
        acquire: Access,
        release: Access,
        sub: SubBuffer,
        finish: Finish,
        views: Vec<Handle>,
    }
    pub(crate) fn opencl(
        device: &'static OpenCl,
        desc: DeviceFrame,
        file: File,
    ) -> Option<Box<dyn Resident>> {
        let lib = &device._library;
        let info: unsafe extern "system" fn(Handle, u32, usize, Handle, *mut usize) -> i32 =
            symbol(lib, b"clGetDeviceInfo")?;
        let mut adapter = [0u8; 16];
        let mut kinds = [0u32; 16];
        // SAFETY: use only the selected device. Its UUID and supported handle
        // list must be queryable before attempting a cl_khr_external_memory import.
        unsafe {
            check(info(
                device.device,
                0x106a,
                adapter.len(),
                adapter.as_mut_ptr().cast(),
                null_mut(),
            ))
            .ok()?;
            check(info(
                device.device,
                0x204f,
                size_of_val(&kinds),
                kinds.as_mut_ptr().cast(),
                null_mut(),
            ))
            .ok()?;
        }
        if adapter != desc.adapter || !kinds.contains(&0x2060) {
            return None;
        }
        let lookup: unsafe extern "system" fn(Handle, *const std::ffi::c_char) -> Handle =
            symbol(lib, b"clGetExtensionFunctionAddressForPlatform")?;
        let access = |name: &CStr| {
            // SAFETY: resolved for this platform and one of the two KHR
            // access functions below. Their prototypes are identical.
            let ptr = unsafe { lookup(device.platform, name.as_ptr()) };
            if ptr.is_null() {
                return None;
            }
            // SAFETY: same ABI as clEnqueue{Acquire,Release}ExternalMemObjectsKHR.
            Some(unsafe { std::mem::transmute::<Handle, Access>(ptr) })
        };
        let acquire = access(c"clEnqueueAcquireExternalMemObjectsKHR")?;
        let release = access(c"clEnqueueReleaseExternalMemObjectsKHR")?;
        let finish = symbol(lib, b"clFinish")?;
        let sub = symbol(lib, b"clCreateSubBuffer")?;
        let create: unsafe extern "system" fn(
            Handle,
            *const isize,
            u64,
            usize,
            Handle,
            *mut i32,
        ) -> Handle = symbol(lib, b"clCreateBufferWithProperties")?;
        let props = [0x2060, file.as_raw_fd() as isize, 0];
        let mut status = 0;
        // SAFETY: single-device context. CL_EXTERNAL_MEMORY_HANDLE_OPAQUE_FD_KHR
        // transfers ownership only after the call succeeds.
        let base = unsafe {
            create(
                device.context,
                props.as_ptr(),
                0,
                desc.bytes as usize,
                null_mut(),
                &mut status,
            )
        };
        if status != 0 || base.is_null() {
            return None;
        }
        std::mem::forget(file);
        Some(Box::new(ClFrame {
            device,
            base,
            bytes: desc.bytes,
            acquire,
            release,
            sub,
            finish,
            views: Vec::new(),
        }))
    }
    impl ClFrame {
        fn access(&self, action: Access) -> Result<(), String> {
            // SAFETY: a single imported object on the retained in-order queue.
            check(unsafe { action(self.device.queue, 1, &self.base, 0, null(), null_mut()) })
        }
    }
    impl Resident for ClFrame {
        fn acquire(&mut self) -> Result<(), String> {
            self.access(self.acquire)
        }
        fn plane(&mut self, offset: usize, len: usize) -> Result<Handle, String> {
            if offset
                .checked_add(len)
                .is_none_or(|n| n as u64 > self.bytes)
            {
                return Err("Invalid OpenCL frame region".into());
            }
            let mut status = 0;
            let region = [offset, len];
            // SAFETY: CL_BUFFER_CREATE_TYPE_REGION describes a non-overlapping
            // cl_buffer_region (origin, size) inside this frame.
            let view = unsafe { (self.sub)(self.base, 0, 0x1220, region.as_ptr(), &mut status) };
            check(status)?;
            if view.is_null() {
                return Err("No OpenCL plane".into());
            }
            self.views.push(view);
            Ok(view)
        }
        fn release(&mut self) -> Result<(), String> {
            let released = self.access(self.release);
            // SAFETY: the editor cannot reacquire the buffer until all prior
            // work and the ownership release have completed.
            let done = check(unsafe { (self.finish)(self.device.queue) });
            for view in self.views.drain(..) {
                self.device.free(view);
            }
            released.and(done)
        }
        fn read(&self, bytes: &mut [u8]) -> Result<(), String> {
            if bytes.len() as u64 > self.bytes {
                return Err("Short OpenCL frame".into());
            }
            self.device.read(self.base, bytes)
        }
        fn write(&self, bytes: &[u8]) -> Result<(), String> {
            if bytes.len() as u64 > self.bytes {
                return Err("Short OpenCL frame".into());
            }
            self.device.write(self.base, bytes)
        }
    }
    impl Drop for ClFrame {
        fn drop(&mut self) {
            for view in self.views.drain(..) {
                self.device.free(view);
            }
            self.device.free(self.base);
        }
    }
}
