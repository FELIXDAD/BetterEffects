use super::{DeviceFrame, GpuContext};
use std::os::windows::io::FromRawHandle;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC};

impl GpuContext {
    /// Export a committed default-heap resource for the matching CUDA or
    /// OpenCL adapter. No cross-adapter heap or CPU mapping is involved.
    pub fn export_device_frame(&self, bytes: u64) -> Option<DeviceFrame> {
        if bytes == 0 || bytes > self.device().limits().max_buffer_size {
            return None;
        }
        // SAFETY: all interfaces come from this live device. CreateSharedHandle
        // returns one owned NT handle and the committed heap starts zeroed.
        let (raw, file, allocation, adapter) = unsafe {
            let hal = self.device().as_hal::<wgpu::hal::api::Dx12>()?;
            let device = hal.raw_device();
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                Width: bytes,
                Height: 1,
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: DXGI_FORMAT_UNKNOWN,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                ..Default::default()
            };
            let heap = D3D12_HEAP_PROPERTIES {
                Type: D3D12_HEAP_TYPE_DEFAULT,
                CreationNodeMask: 1,
                VisibleNodeMask: 1,
                ..Default::default()
            };
            let mut resource: Option<ID3D12Resource> = None;
            device
                .CreateCommittedResource(
                    &heap,
                    D3D12_HEAP_FLAG_SHARED,
                    &desc,
                    D3D12_RESOURCE_STATE_COMMON,
                    None,
                    &mut resource,
                )
                .ok()?;
            let raw = resource?;
            let allocation = device.GetResourceAllocationInfo(0, &[desc]).SizeInBytes;
            let luid = device.GetAdapterLuid();
            let mut adapter = [0; 16];
            adapter[..4].copy_from_slice(&luid.LowPart.to_le_bytes());
            adapter[4..8].copy_from_slice(&luid.HighPart.to_le_bytes());
            let handle = device
                .CreateSharedHandle(&raw, None, 0x10000000, windows::core::PCWSTR::null())
                .ok()?;
            (
                raw,
                std::fs::File::from_raw_handle(handle.0),
                allocation,
                adapter,
            )
        };
        let desc = wgpu::BufferDescriptor {
            label: Some("bae.device-frame"),
            size: bytes,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        };
        // SAFETY: the initialized buffer from this device has the stated length
        // and UAV usage. Ownership of the resource moves to wgpu.
        let buffer = unsafe {
            let b = wgpu::hal::dx12::Device::buffer_from_raw(raw, bytes);
            self.device()
                .create_buffer_from_hal::<wgpu::hal::api::Dx12>(b, &desc)
        };
        Some(DeviceFrame {
            buffer,
            file,
            allocation,
            adapter,
        })
    }
}
