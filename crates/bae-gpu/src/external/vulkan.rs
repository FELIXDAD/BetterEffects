use super::{DeviceFrame, GpuContext};
use ash::{khr::external_memory_fd, vk};
use std::os::fd::FromRawFd;
use wgpu::hal::api::Vulkan;

// Never mix raw Vulkan commands into a wgpu encoder that already records
// compute passes. A separate submission on the same queue preserves ordering.
fn execute(gpu: &GpuContext, draw: impl FnOnce(vk::CommandBuffer)) -> Option<()> {
    let mut encoder = gpu.device().create_command_encoder(&Default::default());
    // SAFETY: this is a fresh raw-only encoder. Its handles are borrowed
    // just for this call and all referenced resources survive the wait.
    unsafe {
        encoder.as_hal_mut::<Vulkan, _, _>(|e| Some(draw(e?.raw_handle())))?;
    }
    let index = gpu.queue().submit([encoder.finish()]);
    gpu.device()
        .poll(wgpu::PollType::Wait {
            submission_index: Some(index),
            timeout: None,
        })
        .ok()?;
    Some(())
}

struct Allocation {
    device: ash::Device,
    buffer: vk::Buffer,
    memory: vk::DeviceMemory,
}
impl Drop for Allocation {
    fn drop(&mut self) {
        // SAFETY: sole owner on construction failure or after wgpu releases
        // the buffer. Vulkan permits a null handle for both calls.
        unsafe {
            self.device.destroy_buffer(self.buffer, None);
            self.device.free_memory(self.memory, None);
        }
    }
}

impl GpuContext {
    /// A dedicated allocation, exported as an opaque FD, for a helper that
    /// imports it on the very same adapter. No driver is loaded in the editor.
    pub fn export_device_frame(&self, bytes: u64) -> Option<DeviceFrame> {
        if bytes == 0 || !bytes.is_multiple_of(4) || bytes > self.device().limits().max_buffer_size
        {
            return None;
        }
        let kind = vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD;
        let usage = vk::BufferUsageFlags::STORAGE_BUFFER
            | vk::BufferUsageFlags::TRANSFER_DST
            | vk::BufferUsageFlags::TRANSFER_SRC;
        // SAFETY: guarded physical and logical devices from this GpuContext.
        // Query the exact buffer configuration first. The guard is dropped
        // before any further calls to wgpu.
        let (owner, adapter, file, allocation) = unsafe {
            let hal = self.device().as_hal::<Vulkan>()?;
            if !hal
                .enabled_device_extensions()
                .contains(&external_memory_fd::NAME)
            {
                return None;
            }
            let instance = hal.shared_instance().raw_instance();
            let physical = hal.raw_physical_device();
            let device = hal.raw_device();
            let mut props = vk::ExternalBufferProperties::default();
            let request = vk::PhysicalDeviceExternalBufferInfo::default()
                .usage(usage)
                .handle_type(kind);
            instance.get_physical_device_external_buffer_properties(physical, &request, &mut props);
            if !props
                .external_memory_properties
                .external_memory_features
                .contains(vk::ExternalMemoryFeatureFlags::EXPORTABLE)
            {
                return None;
            }
            let mut identity = vk::PhysicalDeviceIDProperties::default();
            instance.get_physical_device_properties2(
                physical,
                &mut vk::PhysicalDeviceProperties2::default().push_next(&mut identity),
            );
            let mut share = vk::ExternalMemoryBufferCreateInfo::default().handle_types(kind);
            let info = vk::BufferCreateInfo::default()
                .size(bytes)
                .usage(usage)
                .push_next(&mut share);
            let mut owner = Allocation {
                device: device.clone(),
                buffer: device.create_buffer(&info, None).ok()?,
                memory: vk::DeviceMemory::null(),
            };
            let req = device.get_buffer_memory_requirements(owner.buffer);
            let memory = instance.get_physical_device_memory_properties(physical);
            let index = (0..memory.memory_type_count).find(|i| {
                req.memory_type_bits & (1 << i) != 0
                    && memory.memory_types[*i as usize]
                        .property_flags
                        .contains(vk::MemoryPropertyFlags::DEVICE_LOCAL)
            })?;
            let mut export = vk::ExportMemoryAllocateInfo::default().handle_types(kind);
            let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().buffer(owner.buffer);
            let allocate = vk::MemoryAllocateInfo::default()
                .allocation_size(req.size)
                .memory_type_index(index)
                .push_next(&mut export)
                .push_next(&mut dedicated);
            owner.memory = device.allocate_memory(&allocate, None).ok()?;
            device
                .bind_buffer_memory(owner.buffer, owner.memory, 0)
                .ok()?;
            let desc = vk::MemoryGetFdInfoKHR::default()
                .memory(owner.memory)
                .handle_type(kind);
            let fd = external_memory_fd::Device::new(instance, device)
                .get_memory_fd(&desc)
                .ok()?;
            (
                owner,
                identity.device_uuid,
                std::fs::File::from_raw_fd(fd),
                req.size,
            )
        };
        // SAFETY: the aligned region is live and not yet exposed to wgpu or
        // the child. Initialize the whole buffer including inter-plane gaps.
        execute(self, |cmd| unsafe {
            owner.device.cmd_fill_buffer(cmd, owner.buffer, 0, bytes, 0);
        })?;
        let desc = wgpu::BufferDescriptor {
            label: Some("bae.device-frame"),
            size: bytes,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        };
        // SAFETY: initialized above, same device/usage, owner released only
        // after wgpu has finished using its buffer.
        let buffer = unsafe {
            let raw = wgpu::hal::vulkan::Buffer::from_raw_externally_owned(
                owner.buffer,
                Box::new(move || drop(owner)),
            );
            self.device().create_buffer_from_hal::<Vulkan>(raw, &desc)
        };
        Some(DeviceFrame {
            buffer,
            file,
            adapter,
            allocation,
        })
    }
}

/// Release to the external queue family before the request, or reacquire
/// after the helper has drained its stream. Never submit while the helper
/// owns this allocation.
///
/// # Safety
/// The buffer was exported by this device. Ownership transfers alternate,
/// starting with release, and no work on the other API is still pending.
pub unsafe fn transfer_frame(
    gpu: &GpuContext,
    buffer: &wgpu::Buffer,
    release: bool,
) -> Result<(), String> {
    let bad = || "GPU frame ownership transfer failed".to_owned();
    // SAFETY: both handles are borrowed from the same GPU. Drop the guards
    // before submitting. The caller retains the allocation through the wait.
    let (device, family, raw) = unsafe {
        let hal = gpu.device().as_hal::<Vulkan>().ok_or_else(bad)?;
        let b = buffer.as_hal::<Vulkan>().ok_or_else(bad)?;
        (
            hal.raw_device().clone(),
            hal.queue_family_index(),
            b.raw_handle(),
        )
    };
    let access = vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE;
    let barrier = vk::BufferMemoryBarrier::default()
        .buffer(raw)
        .size(vk::WHOLE_SIZE);
    let barrier = if release {
        barrier
            .src_queue_family_index(family)
            .dst_queue_family_index(vk::QUEUE_FAMILY_EXTERNAL)
            .src_access_mask(access)
    } else {
        barrier
            .src_queue_family_index(vk::QUEUE_FAMILY_EXTERNAL)
            .dst_queue_family_index(family)
            .dst_access_mask(access)
    };
    // SAFETY: a matched whole-buffer queue ownership transfer, serialized
    // against the other API by the editor fence and helper queue completion.
    execute(gpu, |cmd| unsafe {
        let stages = vk::PipelineStageFlags::ALL_COMMANDS;
        device.cmd_pipeline_barrier(
            cmd,
            stages,
            stages,
            vk::DependencyFlags::empty(),
            &[],
            &[barrier],
            &[],
        );
    })
    .ok_or_else(bad)
}

#[cfg(test)]
mod tests;
