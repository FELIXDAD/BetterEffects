//! Tests only, not for a release: a card with less memory than there is.

use std::sync::OnceLock;

/// Environment variable: BAE takes the graphics card to have so many MiB of memory, of
/// which other programs have none (never more than there is).
pub const MEMORY_ENV: &str = "BAE_GPU_MEMORY";

/// The target of the log's lines about graphics memory: `BAE_LOG=info,bae::gpu_memory=debug`.
pub const MEMORY_LOG: &str = "bae::gpu_memory";

/// The card [`MEMORY_ENV`] asks for, in bytes.
pub fn pretended_card() -> Option<u64> {
    static SET: OnceLock<Option<u64>> = OnceLock::new();
    *SET.get_or_init(|| {
        let mib: u64 = std::env::var(MEMORY_ENV).ok()?.trim().parse().ok()?;
        mib.checked_mul(1 << 20).filter(|bytes| *bytes > 0)
    })
}

/// What Windows would let a program have of [`pretended_card`]: it keeps about a seventh.
pub fn pretended_budget() -> Option<u64> {
    pretended_card().map(|card| card / 100 * 86)
}

/// What BAE's textures and buffers take of the card, without what is unused of its blocks.
pub fn in_use() -> u64 {
    #[cfg(windows)]
    return wgpu_hal::dx12::IN_USE.load(std::sync::atomic::Ordering::Relaxed);
    #[cfg(not(windows))]
    0
}
