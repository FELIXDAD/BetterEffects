//! VRAM-aware tiled frame planning and CPU stitching for large-canvas exports.

use crate::export::ReadFrame;
use crate::geom::IRect;

/// Minimum tile dimension in output pixels along either axis.
pub(super) const MIN_TILE_DIM: u32 = 512;

/// Maximum number of tiles per axis (up to 8×8 = 64 tiles).
pub(super) const MAX_TILES_PER_AXIS: u32 = 8;

/// Conservative multiplier applied to a single working-format frame buffer
/// (`width × height × work_bpp`) to estimate peak GPU memory during
/// compositing (pool textures, precomps, effects, decoded frames, and readback).
const ESTIMATED_BUFFERS_PER_FRAME: u64 = 16;

/// Number of horizontal and vertical tiles for a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TileGrid {
    pub cols: u32,
    pub rows: u32,
}

/// One tile to render and where its pixels land in the full output frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Tile {
    /// Region of interest in full-resolution comp pixels.
    pub comp_roi: IRect,
    /// Destination X offset in the stitched output frame (pixels).
    pub dst_x: u32,
    /// Destination Y offset in the stitched output frame (pixels).
    pub dst_y: u32,
    /// Expected tile width in output pixels.
    pub width: u32,
    /// Expected tile height in output pixels.
    pub height: u32,
}

impl TileGrid {
    /// Untiled (whole-frame) rendering.
    pub const SINGLE: Self = Self { cols: 1, rows: 1 };

    /// True when the frame is split into more than one tile.
    pub fn is_tiled(self) -> bool {
        self.cols > 1 || self.rows > 1
    }

    /// Picks the smallest tile grid whose estimated per-tile GPU memory fits
    /// within `vram_budget_bytes`. Returns [`Self::SINGLE`] when the full frame
    /// fits or when splitting would drop below [`MIN_TILE_DIM`].
    pub fn choose(width: u32, height: u32, work_bpp: u32, vram_budget_bytes: u64) -> Self {
        if width == 0 || height == 0 || work_bpp == 0 || vram_budget_bytes == 0 {
            return Self::SINGLE;
        }
        let full_est = u64::from(width)
            .saturating_mul(u64::from(height))
            .saturating_mul(u64::from(work_bpp))
            .saturating_mul(ESTIMATED_BUFFERS_PER_FRAME);
        let mut grid = Self::SINGLE;
        while full_est / u64::from(grid.cols * grid.rows) > vram_budget_bytes {
            let Some(next) = grid.subdivide(width, height) else {
                break;
            };
            grid = next;
        }
        grid
    }

    /// Splits the longer tile axis by one step while keeping each tile at least
    /// [`MIN_TILE_DIM`] pixels and at most [`MAX_TILES_PER_AXIS`] per axis.
    pub fn subdivide(self, width: u32, height: u32) -> Option<Self> {
        let can_split_x = self.cols < MAX_TILES_PER_AXIS && width / (self.cols + 1) >= MIN_TILE_DIM;
        let can_split_y =
            self.rows < MAX_TILES_PER_AXIS && height / (self.rows + 1) >= MIN_TILE_DIM;
        if !can_split_x && !can_split_y {
            return None;
        }
        let tile_w = width.div_ceil(self.cols);
        let tile_h = height.div_ceil(self.rows);
        let prefer_x = tile_w > tile_h || (tile_w == tile_h && self.cols <= self.rows);
        if can_split_x && (!can_split_y || prefer_x) {
            Some(Self {
                cols: self.cols + 1,
                rows: self.rows,
            })
        } else {
            Some(Self {
                cols: self.cols,
                rows: self.rows + 1,
            })
        }
    }

    /// Partitions `out_rect` (output texels, before final odd-size trim) into
    /// exact, non-overlapping tiles mapped back to full-resolution comp pixels
    /// via `factor` (`Resolution::factor()`).
    pub fn tiles(self, out_rect: IRect, comp_size: [u32; 2], factor: u32) -> Vec<Tile> {
        let factor = factor.max(1) as i32;
        let out_w = out_rect.width();
        let out_h = out_rect.height();
        if out_w == 0 || out_h == 0 {
            return Vec::new();
        }
        let cols = self.cols.clamp(1, out_w);
        let rows = self.rows.clamp(1, out_h);
        let comp_w = comp_size[0] as i32;
        let comp_h = comp_size[1] as i32;

        let mut tiles = Vec::with_capacity((cols * rows) as usize);
        for ty in 0..rows {
            let y0 = (u64::from(ty) * u64::from(out_h) / u64::from(rows)) as u32;
            let y1 = (u64::from(ty + 1) * u64::from(out_h) / u64::from(rows)) as u32;
            if y1 <= y0 {
                continue;
            }
            let oy0 = out_rect.y0 + y0 as i32;
            let oy1 = out_rect.y0 + y1 as i32;
            let cy0 = (oy0 * factor).clamp(0, comp_h);
            let cy1 = (oy1 * factor).clamp(0, comp_h);
            for tx in 0..cols {
                let x0 = (u64::from(tx) * u64::from(out_w) / u64::from(cols)) as u32;
                let x1 = (u64::from(tx + 1) * u64::from(out_w) / u64::from(cols)) as u32;
                if x1 <= x0 {
                    continue;
                }
                let ox0 = out_rect.x0 + x0 as i32;
                let ox1 = out_rect.x0 + x1 as i32;
                let cx0 = (ox0 * factor).clamp(0, comp_w);
                let cx1 = (ox1 * factor).clamp(0, comp_w);
                tiles.push(Tile {
                    comp_roi: IRect::new(cx0, cy0, cx1, cy1),
                    dst_x: x0,
                    dst_y: y0,
                    width: x1 - x0,
                    height: y1 - y0,
                });
            }
        }
        tiles
    }
}

/// Computes the target GPU memory budget for a single frame when deciding
/// whether to auto-tile. Returns `None` when GPU memory telemetry is
/// unavailable (e.g. builds without the `media` feature).
pub(super) fn target_frame_vram_budget() -> Option<u64> {
    #[cfg(feature = "media")]
    {
        let mem = bae_media::memory::gpu_memory()?;
        let limit = mem.limit();
        // Reserve half of BAE's GPU limit for caches, decoders, and the UI,
        // and also respect the current free headroom under the limit.
        let headroom = limit.saturating_sub(mem.used);
        Some(headroom.min(limit / 2).max(256 << 20))
    }
    #[cfg(not(feature = "media"))]
    {
        None
    }
}

/// Copies a rendered tile into the tightly-packed destination buffer `dst`
/// of dimensions `dst_w × dst_h` with `bpp` bytes per pixel.
/// Any pixels outside `dst_w × dst_h` (such as odd-size trim for H.264/HEVC)
/// are clipped cleanly.
pub(super) fn blit_tile(
    dst: &mut [u8],
    dst_w: u32,
    dst_h: u32,
    tile: &ReadFrame,
    dst_x: u32,
    dst_y: u32,
) {
    if dst_x >= dst_w || dst_y >= dst_h || tile.width == 0 || tile.height == 0 {
        return;
    }
    let bpp = tile.format.bytes_per_pixel() as usize;
    let copy_w = tile.width.min(dst_w - dst_x) as usize;
    let copy_h = tile.height.min(dst_h - dst_y) as usize;
    let copy_bytes = copy_w * bpp;
    let src_stride = tile.width as usize * bpp;
    let dst_stride = dst_w as usize * bpp;
    let dst_x_bytes = dst_x as usize * bpp;

    for row in 0..copy_h {
        let src_start = row * src_stride;
        let dst_start = (dst_y as usize + row) * dst_stride + dst_x_bytes;
        dst[dst_start..dst_start + copy_bytes]
            .copy_from_slice(&tile.data[src_start..src_start + copy_bytes]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::ReadbackFormat;
    use crate::renderer::OutputAlpha;
    use std::time::Duration;

    const GIB: u64 = 1 << 30;

    #[test]
    fn normal_resolutions_stay_untiled_on_8gb_card() {
        // 8 GB card, ~2.8 GiB target budget per frame.
        let budget = 2870 << 20;
        assert_eq!(TileGrid::choose(1920, 1080, 8, budget), TileGrid::SINGLE);
        assert_eq!(TileGrid::choose(3840, 2160, 8, budget), TileGrid::SINGLE);
    }

    #[test]
    fn large_canvas_splits_along_longer_axis() {
        // 8000×4000 RGBA16F: 244 MiB * 16 = 3906 MiB > 2870 MiB -> 2×1 (two 4000×4000 tiles).
        let budget = 2870 << 20;
        assert_eq!(
            TileGrid::choose(8000, 4000, 8, budget),
            TileGrid { cols: 2, rows: 1 }
        );
        // Very tight budget (1 GiB): 3906 / 4 = 976 MiB <= 1024 MiB -> 2×2.
        assert_eq!(
            TileGrid::choose(8000, 4000, 8, GIB),
            TileGrid { cols: 2, rows: 2 }
        );
    }

    #[test]
    fn tiny_frames_never_split() {
        assert_eq!(TileGrid::choose(24, 16, 8, 1024), TileGrid::SINGLE);
        assert_eq!(TileGrid::SINGLE.subdivide(24, 16), None);
    }

    #[test]
    fn tiles_cover_output_rect_without_gaps_or_overlap() {
        let grid = TileGrid { cols: 3, rows: 2 };
        let out = IRect::new(0, 0, 1001, 501);
        let tiles = grid.tiles(out, [2001, 1001], 2);
        assert_eq!(tiles.len(), 6);
        let mut covered = vec![0u8; 1001 * 501];
        for tile in &tiles {
            for y in tile.dst_y..tile.dst_y + tile.height {
                for x in tile.dst_x..tile.dst_x + tile.width {
                    covered[(y * 1001 + x) as usize] += 1;
                }
            }
        }
        assert!(covered.iter().all(|&c| c == 1));
    }

    #[test]
    fn blit_tile_stitches_exact_pixels_and_clips_odd_trim() {
        let mut dst = vec![0u8; 4 * 2 * 4];
        let mk = |w: u32, h: u32, val: u8| ReadFrame {
            width: w,
            height: h,
            format: ReadbackFormat::Rgba8,
            alpha: OutputAlpha::Straight,
            data: vec![val; (w * h * 4) as usize],
            tag: 0,
            wait: Duration::ZERO,
            copy: Duration::ZERO,
        };
        blit_tile(&mut dst, 4, 2, &mk(2, 2, 10), 0, 0);
        // Right tile is 3 px wide (e.g. odd source width 5 trimmed to 4).
        blit_tile(&mut dst, 4, 2, &mk(3, 2, 20), 2, 0);
        for y in 0..2 {
            for x in 0..4 {
                let idx = (y * 4 + x) * 4;
                let expected = if x < 2 { 10 } else { 20 };
                assert_eq!(&dst[idx..idx + 4], &[expected; 4]);
            }
        }
    }
}
