//! Sampler management for DX12.
//!
//! BAE: upstream keeps every sampler once and has shaders find it by a number they read from a
//! buffer. Here the samplers of a bind group lie side by side, once for every list of samplers in
//! use, and shaders name them by register (`BAE-PATCH.md`).

use alloc::boxed::Box;

use hashbrown::HashMap;

use ordered_float::OrderedFloat;
use parking_lot::Mutex;
use range_alloc::RangeAllocator;
use windows::Win32::Graphics::Direct3D12::*;

use crate::dx12::HResult;

/// [`D3D12_SAMPLER_DESC`] is not hashable, so we wrap it in a newtype that is.
///
/// We use [`OrderedFloat`] to allow for floating point values to be compared and
/// hashed in a defined way.
#[derive(Debug, Copy, Clone)]
struct HashableSamplerDesc(D3D12_SAMPLER_DESC);

impl PartialEq for HashableSamplerDesc {
    fn eq(&self, other: &Self) -> bool {
        self.0.Filter == other.0.Filter
            && self.0.AddressU == other.0.AddressU
            && self.0.AddressV == other.0.AddressV
            && self.0.AddressW == other.0.AddressW
            && OrderedFloat(self.0.MipLODBias) == OrderedFloat(other.0.MipLODBias)
            && self.0.MaxAnisotropy == other.0.MaxAnisotropy
            && self.0.ComparisonFunc == other.0.ComparisonFunc
            && self.0.BorderColor.map(OrderedFloat) == other.0.BorderColor.map(OrderedFloat)
            && OrderedFloat(self.0.MinLOD) == OrderedFloat(other.0.MinLOD)
            && OrderedFloat(self.0.MaxLOD) == OrderedFloat(other.0.MaxLOD)
    }
}

impl Eq for HashableSamplerDesc {}

impl core::hash::Hash for HashableSamplerDesc {
    fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
        self.0.Filter.0.hash(state);
        self.0.AddressU.0.hash(state);
        self.0.AddressV.0.hash(state);
        self.0.AddressW.0.hash(state);
        OrderedFloat(self.0.MipLODBias).hash(state);
        self.0.MaxAnisotropy.hash(state);
        self.0.ComparisonFunc.0.hash(state);
        self.0.BorderColor.map(OrderedFloat).hash(state);
        OrderedFloat(self.0.MinLOD).hash(state);
        OrderedFloat(self.0.MaxLOD).hash(state);
    }
}

/// The samplers of a bind group, side by side in the heap.
struct CacheEntry {
    /// The index of the first of them.
    start: u32,
    ref_count: u32,
}

/// Container for the mutable management state of the sampler heap.
///
/// We have this separated, using interior mutability, to allow for the outside world
/// to access the heap directly without needing to take the lock.
struct SamplerHeapState {
    /// Mapping from the samplers of a bind group to their place within the heap and the refcount.
    mapping: HashMap<Box<[HashableSamplerDesc]>, CacheEntry>,
    /// What of the heap is free.
    ranges: RangeAllocator<u32>,
}

/// The samplers of a bind group ([`SamplerHeap::acquire`]).
#[derive(Debug)]
pub(crate) struct SamplerTable {
    samplers: Box<[HashableSamplerDesc]>,
    /// Where the first of them is.
    pub gpu: D3D12_GPU_DESCRIPTOR_HANDLE,
}

/// Global sampler heap for the device.
///
/// As D3D12 only allows 2048 samplers to be in a single heap, bind groups with the same samplers
/// share them.
pub(crate) struct SamplerHeap {
    /// Mutable management state of the sampler heap.
    state: Mutex<SamplerHeapState>,

    /// The heap itself.
    heap: ID3D12DescriptorHeap,
    /// The CPU-side handle to the first descriptor in the heap.
    ///
    /// Both the CPU and GPU handles point to the same descriptor, just in
    /// different contexts.
    heap_cpu_start_handle: D3D12_CPU_DESCRIPTOR_HANDLE,
    /// The GPU-side handle to the first descriptor in the heap.
    ///
    /// Both the CPU and GPU handles point to the same descriptor, just in
    /// different contexts.
    heap_gpu_start_handle: D3D12_GPU_DESCRIPTOR_HANDLE,

    /// This is the device-specific size of sampler descriptors.
    descriptor_stride: u32,
}

impl SamplerHeap {
    pub fn new(
        device: &ID3D12Device,
        private_caps: &super::PrivateCapabilities,
    ) -> Result<Self, crate::DeviceError> {
        profiling::scope!("SamplerHeap::new");

        // WARP can report this as 2M or more. We clamp it to 64k to be safe.
        const SAMPLER_HEAP_SIZE_CLAMP: u32 = 64 * 1024;

        let max_samplers = private_caps
            .max_sampler_descriptor_heap_size
            .min(SAMPLER_HEAP_SIZE_CLAMP);

        let desc = D3D12_DESCRIPTOR_HEAP_DESC {
            Type: D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER,
            NumDescriptors: max_samplers,
            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
            NodeMask: 0,
        };
        let heap = unsafe { device.CreateDescriptorHeap::<ID3D12DescriptorHeap>(&desc) }
            .into_device_result("Failed to create global GPU-Visible Sampler Descriptor Heap")?;

        let heap_cpu_start_handle = unsafe { heap.GetCPUDescriptorHandleForHeapStart() };
        let heap_gpu_start_handle = unsafe { heap.GetGPUDescriptorHandleForHeapStart() };

        let descriptor_stride =
            unsafe { device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER) };

        Ok(Self {
            state: Mutex::new(SamplerHeapState {
                mapping: HashMap::new(),
                ranges: RangeAllocator::new(0..max_samplers),
            }),
            heap,
            heap_cpu_start_handle,
            heap_gpu_start_handle,
            descriptor_stride,
        })
    }

    /// Returns a reference to the raw descriptor heap.
    pub fn heap(&self) -> &ID3D12DescriptorHeap {
        &self.heap
    }

    /// The given samplers, side by side in the heap.
    ///
    /// Written there if no other bind group has the same ones. If the heap is full, an error is
    /// returned.
    pub fn acquire(
        &self,
        device: &ID3D12Device,
        samplers: impl Iterator<Item = D3D12_SAMPLER_DESC>,
    ) -> Result<SamplerTable, crate::DeviceError> {
        profiling::scope!("SamplerHeap::acquire");

        let samplers: Box<[HashableSamplerDesc]> = samplers.map(HashableSamplerDesc).collect();

        // Eagerly dereference the lock to allow split borrows.
        let state = &mut *self.state.lock();

        let start = if let Some(entry) = state.mapping.get_mut(&samplers) {
            entry.ref_count += 1;
            entry.start
        } else {
            let range = state
                .ranges
                .allocate_range(samplers.len() as u32)
                .map_err(|_| {
                    log::error!(
                        "There is no more room in the global sampler heap: bind groups have {} different lists of samplers.",
                        state.mapping.len()
                    );
                    crate::DeviceError::OutOfMemory
                })?;
            for (index, desc) in range.clone().zip(samplers.iter()) {
                let handle = D3D12_CPU_DESCRIPTOR_HANDLE {
                    ptr: self.heap_cpu_start_handle.ptr
                        + self.descriptor_stride as usize * index as usize,
                };
                unsafe { device.CreateSampler(&desc.0, handle) };
            }
            state.mapping.insert(
                samplers.clone(),
                CacheEntry {
                    start: range.start,
                    ref_count: 1,
                },
            );
            range.start
        };

        Ok(SamplerTable {
            samplers,
            gpu: D3D12_GPU_DESCRIPTOR_HANDLE {
                ptr: self.heap_gpu_start_handle.ptr
                    + u64::from(self.descriptor_stride) * u64::from(start),
            },
        })
    }

    /// Gives back what [`Self::acquire`] gave. The place is free once nobody has it any more.
    pub fn release(&self, table: SamplerTable) {
        profiling::scope!("SamplerHeap::release");

        let state = &mut *self.state.lock();

        let Some(entry) = state.mapping.get_mut(&table.samplers) else {
            log::error!("Tried to give back samplers that are not in the heap: {table:?}");
            return;
        };
        entry.ref_count -= 1;
        if entry.ref_count == 0 {
            let start = entry.start;
            state
                .ranges
                .free_range(start..start + table.samplers.len() as u32);
            state.mapping.remove(&table.samplers);
        }
    }
}
