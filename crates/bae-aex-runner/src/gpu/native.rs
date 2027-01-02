//! Platform drivers shared by the desktop and Linux helper entry points.
use super::{
    cuda,
    ofx_api::{Api, Device},
    opencl,
};
use std::{ffi::c_void, sync::OnceLock};
#[path = "import.rs"]
mod import;

pub(super) fn available() -> Vec<&'static dyn Device> {
    static CL: OnceLock<Option<opencl::OpenCl>> = OnceLock::new();
    static CUDA: OnceLock<Option<cuda::Cuda>> = OnceLock::new();
    let mut devices: Vec<&'static dyn Device> = Vec::new();
    if let Some(d) = CUDA.get_or_init(|| cuda::Cuda::open().ok()) {
        devices.push(d);
    }
    if let Some(d) = CL.get_or_init(|| opencl::OpenCl::open().ok()) {
        devices.push(d);
    }
    devices
}
type Handle = *mut c_void;
fn check(status: i32) -> Result<(), String> {
    if status == 0 {
        Ok(())
    } else {
        Err(format!("OpenFX frame mapping failed ({status})"))
    }
}
impl Device for opencl::OpenCl {
    #[cfg(target_os = "linux")]
    fn import(
        &'static self,
        desc: bae_ipc::shm::DeviceFrame,
        file: std::fs::File,
    ) -> Option<Box<dyn super::ofx_api::Resident>> {
        import::opencl(self, desc, file)
    }
    fn api(&self) -> Api {
        Api::OpenCl
    }
    fn queue(&self) -> Handle {
        self.queue
    }
    unsafe fn bind(
        &self,
        ptr: *mut u8,
        _len: usize,
        used: usize,
        _output: bool,
    ) -> Result<Handle, String> {
        // CL_MEM_USE_HOST_PTR. The region is page aligned and remains exclusively
        // assigned to this command queue until the matching unmap completes.
        let mut status = 0;
        // SAFETY: the render owns the region and the retained context.
        let buffer = unsafe { (self.buffer)(self.context, 1 | 8, used, ptr.cast(), &mut status) };
        check(status)?;
        if buffer.is_null() {
            return Err("OpenCL returned no buffer".into());
        }
        Ok(buffer)
    }
    unsafe fn release(
        &self,
        handle: Handle,
        _ptr: *mut u8,
        used: usize,
        output: bool,
    ) -> Result<(), String> {
        type Map = unsafe extern "system" fn(
            Handle,
            Handle,
            u32,
            u64,
            usize,
            usize,
            u32,
            *const Handle,
            *mut Handle,
            *mut i32,
        ) -> Handle;
        type Unmap = unsafe extern "system" fn(
            Handle,
            Handle,
            Handle,
            u32,
            *const Handle,
            *mut Handle,
        ) -> i32;
        type Finish = unsafe extern "system" fn(Handle) -> i32;
        let sync = || -> Result<(), String> {
            let missing = |e: libloading::Error| e.to_string();
            // SAFETY: the device owns the ICD for this command queue. Resolve
            // all three core 1.2 symbols before acquiring a mapped pointer.
            unsafe {
                let finish = self._library.get::<Finish>(b"clFinish").map_err(missing)?;
                if output {
                    let map = self
                        ._library
                        .get::<Map>(b"clEnqueueMapBuffer")
                        .map_err(missing)?;
                    let unmap = self
                        ._library
                        .get::<Unmap>(b"clEnqueueUnmapMemObject")
                        .map_err(missing)?;
                    let mut status = 0;
                    let mapped = map(
                        self.queue,
                        handle,
                        1,
                        1,
                        0,
                        used,
                        0,
                        std::ptr::null(),
                        std::ptr::null_mut(),
                        &mut status,
                    );
                    check(status)?;
                    if mapped.is_null() {
                        return Err("OpenCL map failed".into());
                    }
                    // On return from a blocking map, CL_MEM_USE_HOST_PTR also
                    // guarantees that the original pages contain the latest data.
                    check(unmap(
                        self.queue,
                        handle,
                        mapped,
                        0,
                        std::ptr::null(),
                        std::ptr::null_mut(),
                    ))?;
                    check(finish(self.queue))?;
                }
                Ok(())
            }
        };
        let result = sync();
        self.free(handle);
        result
    }
}
impl Device for cuda::Cuda {
    fn import(
        &'static self,
        desc: bae_ipc::shm::DeviceFrame,
        file: std::fs::File,
    ) -> Option<Box<dyn super::ofx_api::Resident>> {
        import::cuda(self, desc, file)
    }
    fn api(&self) -> Api {
        Api::Cuda
    }
    fn queue(&self) -> Handle {
        self.stream
    }
    fn scoped(&self, action: &mut dyn FnMut() -> Result<(), String>) -> Result<(), String> {
        self.with(action)
    }
    unsafe fn bind(
        &self,
        ptr: *mut u8,
        len: usize,
        _used: usize,
        _output: bool,
    ) -> Result<Handle, String> {
        type Register = unsafe extern "system" fn(Handle, usize, u32) -> i32;
        type Address = unsafe extern "system" fn(*mut u64, Handle, u32) -> i32;
        type Unregister = unsafe extern "system" fn(Handle) -> i32;
        self.with(|| {
            let missing = |e: libloading::Error| e.to_string();
            // SAFETY: only page-aligned disjoint regions from the shared frame;
            // device access ends before unregistration in release().
            unsafe {
                let register = self
                    ._library
                    .get::<Register>(b"cuMemHostRegister_v2")
                    .map_err(missing)?;
                let address = self
                    ._library
                    .get::<Address>(b"cuMemHostGetDevicePointer_v2")
                    .map_err(missing)?;
                let unregister = self
                    ._library
                    .get::<Unregister>(b"cuMemHostUnregister")
                    .map_err(missing)?;
                check(register(ptr.cast(), len, 2))?;
                let mut device = 0;
                let status = address(&mut device, ptr.cast(), 0);
                if status != 0 || device == 0 {
                    unregister(ptr.cast());
                    return Err(format!("CUDA mapping refused ({status})"));
                }
                Ok(device as usize as Handle)
            }
        })
    }
    unsafe fn release(
        &self,
        _handle: Handle,
        ptr: *mut u8,
        _used: usize,
        output: bool,
    ) -> Result<(), String> {
        type Unregister = unsafe extern "system" fn(Handle) -> i32;
        self.with(|| {
            // SAFETY: finish the plug-in stream before releasing any registered
            // page. The caller releases the output first.
            unsafe {
                let unregister = self
                    ._library
                    .get::<Unregister>(b"cuMemHostUnregister")
                    .map_err(|e| e.to_string())?;
                let status = if output { (self.sync)(self.stream) } else { 0 };
                check(unregister(ptr.cast()))?;
                check(status)
            }
        })
    }
}
