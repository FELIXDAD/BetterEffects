//! Two logical devices in separate processes. The child sees only the
//! exported FD and uses the GPU to copy the first half into the second.
use super::*;
use std::os::fd::{AsFd, AsRawFd};

const BYTES: u64 = 65536;
const HALF: u64 = BYTES / 2;

#[test]
#[ignore = "requires VK_KHR_external_memory_fd and a matching device in both processes"]
fn device_frame_round_trip() {
    let gpu = GpuContext::new_headless(crate::GpuContextDescriptor::default().with_env()).unwrap();
    if std::env::var_os("BAE_FRAME_TEST_CHILD").is_some() {
        let fd = std::io::stdin().as_fd().try_clone_to_owned().unwrap();
        let buffer = import(&gpu, fd);
        // SAFETY: both processes synchronize exclusive access via child exit.
        unsafe { transfer_frame(&gpu, &buffer, false) }.unwrap();
        // SAFETY: this test owns both handles. No CPU access to the data
        // in this process, even on software drivers.
        let (device, raw) = unsafe {
            let hal = gpu.device().as_hal::<Vulkan>().unwrap();
            let b = buffer.as_hal::<Vulkan>().unwrap();
            (hal.raw_device().clone(), b.raw_handle())
        };
        // SAFETY: source and destination are disjoint halves of this buffer.
        execute(&gpu, |cmd| unsafe {
            let copy = vk::BufferCopy::default().dst_offset(HALF).size(HALF);
            device.cmd_copy_buffer(cmd, raw, raw, &[copy]);
        })
        .unwrap();
        // SAFETY: both processes synchronize exclusive access via child exit.
        unsafe { transfer_frame(&gpu, &buffer, true) }.unwrap();
        return;
    }
    let exported = gpu
        .export_device_frame(BYTES)
        .expect("opaque FD not exportable");
    let source: Vec<_> = (0..HALF).map(|i| (i * 43 + 19) as u8).collect();
    gpu.queue().write_buffer(&exported.buffer, 0, &source);
    gpu.queue().submit([]);
    // SAFETY: both processes synchronize exclusive access via child exit.
    unsafe { transfer_frame(&gpu, &exported.buffer, true) }.unwrap();
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "device_frame_round_trip",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("BAE_FRAME_TEST_CHILD", "1")
        .stdin(exported.file)
        .status()
        .unwrap();
    assert!(result.success());
    // SAFETY: both processes synchronize exclusive access via child exit.
    unsafe { transfer_frame(&gpu, &exported.buffer, false) }.unwrap();
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: BYTES,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device().create_command_encoder(&Default::default());
    encoder.copy_buffer_to_buffer(&exported.buffer, 0, &staging, 0, BYTES);
    gpu.queue().submit([encoder.finish()]);
    staging
        .slice(..)
        .map_async(wgpu::MapMode::Read, |r| r.unwrap());
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    let view = staging.slice(..).get_mapped_range().unwrap();
    for (i, &v) in view.iter().enumerate() {
        assert_eq!(v, source[i % source.len()], "mismatched byte at {i}");
    }
}

fn import(gpu: &GpuContext, fd: std::os::fd::OwnedFd) -> wgpu::Buffer {
    let kind = vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD;
    // SAFETY: the parent set stdin to its live FD and waits for this
    // process. Use identical creation parameters, adapter and memory type.
    let owner = unsafe {
        let hal = gpu.device().as_hal::<Vulkan>().unwrap();
        let device = hal.raw_device();
        let mut external = vk::ExternalMemoryBufferCreateInfo::default().handle_types(kind);
        let desc = vk::BufferCreateInfo::default()
            .size(BYTES)
            .usage(
                vk::BufferUsageFlags::STORAGE_BUFFER
                    | vk::BufferUsageFlags::TRANSFER_DST
                    | vk::BufferUsageFlags::TRANSFER_SRC,
            )
            .push_next(&mut external);
        let mut owner = Allocation {
            device: device.clone(),
            buffer: device.create_buffer(&desc, None).unwrap(),
            memory: vk::DeviceMemory::null(),
        };
        let req = device.get_buffer_memory_requirements(owner.buffer);
        let memory = hal
            .shared_instance()
            .raw_instance()
            .get_physical_device_memory_properties(hal.raw_physical_device());
        let index = (0..memory.memory_type_count)
            .find(|i| {
                req.memory_type_bits & (1 << i) != 0
                    && memory.memory_types[*i as usize]
                        .property_flags
                        .contains(vk::MemoryPropertyFlags::DEVICE_LOCAL)
            })
            .unwrap();
        let mut import = vk::ImportMemoryFdInfoKHR::default()
            .handle_type(kind)
            .fd(fd.as_raw_fd());
        let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().buffer(owner.buffer);
        let desc = vk::MemoryAllocateInfo::default()
            .allocation_size(req.size)
            .memory_type_index(index)
            .push_next(&mut import)
            .push_next(&mut dedicated);
        owner.memory = device.allocate_memory(&desc, None).unwrap();
        std::mem::forget(fd);
        device
            .bind_buffer_memory(owner.buffer, owner.memory, 0)
            .unwrap();
        owner
    };
    let desc = wgpu::BufferDescriptor {
        label: None,
        size: BYTES,
        usage: wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::COPY_DST
            | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    };
    // SAFETY: the parent initialized the imported allocation, retained by
    // this buffer's drop callback until all child-side work finishes.
    unsafe {
        let raw = wgpu::hal::vulkan::Buffer::from_raw_externally_owned(
            owner.buffer,
            Box::new(move || drop(owner)),
        );
        gpu.device().create_buffer_from_hal::<Vulkan>(raw, &desc)
    }
}
