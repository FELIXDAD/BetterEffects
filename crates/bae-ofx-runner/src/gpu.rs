//! GPU buffers are borrowed for a single render on the helper's command queue.
//! A frame registered for this path is already bottom-up, straight RGBA32F:
//! the two editor compute passes do the swizzle and the vertical flip.
use crate::native::{Module, Plane, Sample};
use bae_aex_host::ipc::{Depth, FrameLayout, REGION_ALIGN};
use std::ffi::c_void;
use std::sync::OnceLock;

#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Api {
    Cuda = 1,
    Metal = 2,
    OpenCl = 4,
}

/// One import of an editor allocation. Plane handles only live between
/// acquire and release. CPU copies are reserved for a failed GPU render.
pub trait Resident {
    fn acquire(&mut self) -> Result<(), String>;
    fn plane(&mut self, offset: usize, len: usize) -> Result<*mut c_void, String>;
    fn release(&mut self) -> Result<(), String>;
    fn read(&self, bytes: &mut [u8]) -> Result<(), String>;
    fn write(&self, bytes: &[u8]) -> Result<(), String>;
}

/// Implemented by the AE helper's existing device. Handles never leave its process.
pub trait Device: Send + Sync {
    fn api(&self) -> Api;
    fn queue(&self) -> *mut c_void;
    fn import(
        &'static self,
        _desc: bae_ipc::shm::DeviceFrame,
        _file: std::fs::File,
    ) -> Option<Box<dyn Resident>> {
        None
    }
    fn scoped(&self, action: &mut dyn FnMut() -> Result<(), String>) -> Result<(), String> {
        action()
    }
    /// # Safety
    /// The mapping holds `len` whole pages. It remains exclusively borrowed
    /// until the matching release, including asynchronous work on the queue.
    unsafe fn bind(
        &self,
        ptr: *mut u8,
        len: usize,
        used: usize,
        output: bool,
    ) -> Result<*mut c_void, String>;
    /// # Safety
    /// The handle was returned by bind for this device. The output, when
    /// present, borrows the same mapping until the queued operations complete.
    unsafe fn release(
        &self,
        handle: *mut c_void,
        ptr: *mut u8,
        used: usize,
        output: bool,
    ) -> Result<(), String>;
}

static DEVICES: OnceLock<Vec<&'static dyn Device>> = OnceLock::new();
pub fn install(devices: Vec<&'static dyn Device>) {
    let _ = DEVICES.set(devices);
}

// Exact same ICD, in-order queue and shared mappings as the
// desktop helper. The Linux package has no AE runtime.
#[cfg(target_os = "linux")]
#[allow(dead_code)]
#[path = "../../bae-aex-runner/src/gpu/opencl.rs"]
mod opencl;

#[cfg(target_os = "linux")]
#[allow(dead_code)]
#[path = "../../bae-aex-runner/src/gpu/cuda.rs"]
mod cuda;
#[cfg(target_os = "linux")]
use crate::gpu as ofx_api;
#[cfg(target_os = "linux")]
#[path = "../../bae-aex-runner/src/gpu/native.rs"]
mod native;

#[cfg(target_os = "macos")]
/// Borrow the shared offscreen context on the render thread.
/// # Safety
/// The pointer must be null or a CGL context retained until process exit.
pub unsafe fn set_gl(context: *mut c_void) {
    unsafe extern "C" {
        fn ofx_set_gl(context: *mut c_void);
    }
    // SAFETY: this just records the helper-owned CGL context for later use.
    unsafe { ofx_set_gl(context) }
}

fn devices() -> &'static [&'static dyn Device] {
    #[cfg(target_os = "linux")]
    {
        DEVICES.get_or_init(native::available)
    }
    #[cfg(not(target_os = "linux"))]
    {
        DEVICES.get_or_init(Vec::new)
    }
}
pub(crate) fn supported() -> u32 {
    devices().iter().fold(0, |mask, d| mask | d.api() as u32)
}

pub(crate) fn import(
    module: &Module,
    desc: bae_ipc::shm::DeviceFrame,
    file: std::fs::File,
) -> Option<Box<dyn Resident>> {
    if desc.bytes == 0 || desc.bytes > desc.allocation || desc.adapter == [0; 16] {
        return None;
    }
    devices()
        .iter()
        .find(|d| d.api() as u32 == module.accelerator())?
        .import(desc, file)
}

struct Buffer {
    device: &'static dyn Device,
    handle: *mut c_void,
    ptr: *mut u8,
    used: usize,
    output: bool,
}
impl Buffer {
    fn finish(&mut self) -> Result<(), String> {
        if self.handle.is_null() {
            return Ok(());
        }
        let handle = std::mem::replace(&mut self.handle, std::ptr::null_mut());
        // SAFETY: uniquely paired with the successful bind below. The helper
        // does not unmap or give back any region before this scope exits.
        unsafe {
            self.device
                .release(handle, self.ptr, self.used, self.output)
        }
    }
}
impl Drop for Buffer {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

pub(crate) fn render(
    module: &mut Module,
    q: &bae_ofx_host::Sample,
    s: &Sample,
    layout: &FrameLayout,
    map: &mut [u8],
    resident: Option<&mut (dyn Resident + 'static)>,
) -> Result<bool, String> {
    let mut submitted = false;
    let result = run(module, q, s, layout, map, resident, &mut submitted);
    if !submitted && result.is_err() && module.cpu_supported() {
        // No GPU action ran. A driver may have gone away after discovery
        // or the instance may have requested a non-RGBA clip format.
        return Ok(false);
    }
    result
}

fn run(
    module: &mut Module,
    q: &bae_ofx_host::Sample,
    s: &Sample,
    layout: &FrameLayout,
    map: &mut [u8],
    mut resident: Option<&mut (dyn Resident + 'static)>,
    submitted: &mut bool,
) -> Result<bool, String> {
    let device = *devices()
        .iter()
        .find(|d| d.api() as u32 == module.accelerator())
        .ok_or("OpenFX GPU device changed, rescan the bundle")?;
    let f = q.frame;
    if f.depth != Depth::Float {
        return Err("GPU interchange requires RGBA float".into());
    }
    let mut buffers = Vec::new();
    let mut planes = Vec::new();
    // Disjoint aligned regions in the order FrameLayout allocated them.
    let mut rest = map;
    let mut position = 0;
    let mut push = |port,
                    time,
                    origin: [i32; 2],
                    size: [u32; 2],
                    range: std::ops::Range<usize>|
     -> Result<(), String> {
        let (depth, channels) = module.format(q.instance, port);
        if channels == 0 || size.contains(&0) {
            return Ok(());
        }
        if depth != 3 || channels != 4 {
            return Err("Unsupported OpenFX GPU plane format".into());
        }
        let used = range.len();
        let len = used.next_multiple_of(REGION_ALIGN);
        let start = range
            .start
            .checked_sub(position)
            .ok_or("Overlapping OpenFX GPU regions")?;
        if start + len > rest.len() {
            return Err("Short GPU frame mapping".into());
        }
        let (bytes, tail) = std::mem::take(&mut rest)[start..].split_at_mut(len);
        rest = tail;
        position = range.start + len;
        let output = port == u32::MAX;
        let handle = if let Some(frame) = &mut resident {
            frame.plane(range.start, used)?
        } else {
            // SAFETY: disjoint, page-aligned mapping retained in this render. The
            // cancellation byte is after all pixel regions and outside this slice.
            let handle = unsafe { device.bind(bytes.as_mut_ptr(), len, used, output) }?;
            buffers.push(Buffer {
                device,
                handle,
                ptr: bytes.as_mut_ptr(),
                used,
                output,
            });
            handle
        };
        planes.push(Plane {
            port,
            x: origin[0],
            y: origin[1],
            w: size[0] as i32,
            h: size[1] as i32,
            stride: f.depth.row_bytes(size[0]) as i32,
            time,
            data: handle.cast(),
        });
        Ok(())
    };
    push(
        0,
        s.time,
        f.origin,
        [f.width, f.height],
        layout.input.clone(),
    )?;
    for (other, range) in q.others.iter().zip(&layout.others) {
        push(
            other.param,
            other.at.seconds() * s.rate,
            other.origin,
            [other.width, other.height],
            range.clone(),
        )?;
    }
    let out = f.output;
    push(
        u32::MAX,
        s.time,
        [out.left, out.top],
        [out.width(), out.height()],
        layout.output.clone(),
    )?;
    *submitted = true;
    let mut rendered = false;
    let status = device.scoped(&mut || {
        rendered = module.render_on(q.instance, &planes, s, device.queue())?;
        Ok(())
    });
    // The output's queue fence precedes the lifetime end of every input.
    for buffer in buffers.iter_mut().rev() {
        buffer.finish()?;
    }
    status.map(|()| rendered)
}
