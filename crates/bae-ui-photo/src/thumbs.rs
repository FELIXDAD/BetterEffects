//! Small pictures of layers and masks for the Layers panel: the whole canvas, with what is in the
//! layer on it. They are made on other threads and only where a layer changed.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, mpsc};

use bae_blocks::{Blocks, OpenBlocks};
use bae_model::{BlockName, PrimPath, Tiles, Value};
use bae_photo::compose::steps::{self, Channel};
use bae_photo::query::PhotoInfo;
use bae_photo::tiles::SIDE;
use bae_ui::PanelContext;
use egui::{ColorImage, TextureHandle, TextureOptions, Ui};
use rustc_hash::FxHasher;

/// Pixels of the screen on the longer side.
const MOST: usize = 64;
/// So many are being made at a time.
const MAKING: usize = 4;

struct Made {
    of: PrimPath,
    stamp: u64,
    picture: ColorImage,
    /// Pixels were not there: it is made again.
    again: bool,
}

struct Thumb {
    stamp: u64,
    texture: TextureHandle,
}

pub struct Thumbs {
    all: HashMap<PrimPath, Thumb>,
    making: HashMap<PrimPath, u64>,
    made: (mpsc::Sender<Made>, mpsc::Receiver<Made>),
    /// What it was asked for at a revision of the project: the same is not looked at again.
    stamps: HashMap<PrimPath, (u64, Option<u64>)>,
}

impl Default for Thumbs {
    fn default() -> Self {
        Thumbs {
            all: HashMap::new(),
            making: HashMap::new(),
            made: mpsc::channel(),
            stamps: HashMap::new(),
        }
    }
}

/// What a picture is made of.
struct Job {
    of: PrimPath,
    stamp: u64,
    tiles: Arc<Tiles>,
    /// Where its pixels begin on the canvas.
    at: [i32; 2],
    is_mask: bool,
    /// A mask shows what is where it has no pixels.
    outside: bool,
    info: PhotoInfo,
}

impl Thumbs {
    /// The picture of a layer or a mask, as it was last until the new one is there. `None`: there
    /// is nothing in it, or not yet.
    pub fn of(
        &mut self,
        ui: &Ui,
        cx: &PanelContext<'_>,
        info: &PhotoInfo,
        of: &PrimPath,
        is_mask: bool,
    ) -> Option<&TextureHandle> {
        for made in self.made.1.try_iter() {
            self.making.remove(&made.of);
            let stamp = if made.again { 0 } else { made.stamp };
            let options = TextureOptions::LINEAR;
            match self.all.get_mut(&made.of) {
                Some(thumb) => {
                    thumb.texture.set(made.picture, options);
                    thumb.stamp = stamp;
                }
                None => {
                    let texture = ui.ctx().load_texture("layer", made.picture, options);
                    self.all.insert(made.of, Thumb { stamp, texture });
                }
            }
        }
        let revision = cx.stage.revision();
        let known = self.stamps.get(of).filter(|(at, _)| *at == revision);
        let stamp = match known {
            Some((_, stamp)) => *stamp,
            None => {
                let stamp = job(cx, info, of, is_mask).map(|job| job.stamp);
                self.stamps.insert(of.clone(), (revision, stamp));
                stamp
            }
        };
        let stamp = stamp?;
        let there = self.all.get(of).is_some_and(|thumb| thumb.stamp == stamp);
        if !there && !self.making.contains_key(of) && self.making.len() < MAKING {
            let blocks = cx.resources.get::<OpenBlocks>().and_then(OpenBlocks::get);
            if let (Some(blocks), Some(job)) = (blocks, job(cx, info, of, is_mask)) {
                self.making.insert(of.clone(), stamp);
                let (tell, ctx) = (self.made.0.clone(), ui.ctx().clone());
                rayon::spawn(move || {
                    let _ = tell.send(make(&job, &blocks));
                    ctx.request_repaint();
                });
            }
        }
        self.all.get(of).map(|thumb| &thumb.texture)
    }

    /// Those of layers that are gone are not kept.
    pub fn keep(&mut self, is_there: impl Fn(&PrimPath) -> bool) {
        self.all.retain(|path, _| is_there(path));
        self.stamps.retain(|path, _| is_there(path));
    }
}

fn job(cx: &PanelContext<'_>, info: &PhotoInfo, of: &PrimPath, is_mask: bool) -> Option<Job> {
    let view = cx.stage.prim(of)?;
    let tiles = match view.value("pixels") {
        Some(Value::Tiles(tiles)) => tiles.clone(),
        _ if is_mask => Arc::new(Tiles::new(bae_photo::tiles::mask_format(info.depth))),
        _ => return None,
    };
    let at = match view.value("position") {
        Some(Value::Vec2(v)) => v.map(|v| v.round() as i32),
        _ => [0; 2],
    };
    let at = [0, 1].map(|i| at[i] - info.origin[i]);
    let outside = view.value("outside") != Some(&Value::Bool(false));
    let mut hasher = FxHasher::default();
    (at, info.size, outside).hash(&mut hasher);
    for place in tiles.places() {
        for tile in place {
            (tile.at, tile.content).hash(&mut hasher);
        }
    }
    Some(Job {
        of: of.clone(),
        // (0 is one that is made again.)
        stamp: hasher.finish().max(1),
        tiles,
        at,
        is_mask,
        outside,
        info: info.clone(),
    })
}

/// How large the picture of a canvas is.
fn size_of(canvas: [u32; 2]) -> [usize; 2] {
    let long = canvas[0].max(canvas[1]).max(1) as usize;
    canvas.map(|v| (v as usize * MOST / long).clamp(1, MOST))
}

fn make(job: &Job, blocks: &Blocks) -> Made {
    let size = size_of(job.info.size);
    let scale = job.info.size[0] as f32 / size[0] as f32;
    // (At most twice as many pixels as are shown are looked at each way.)
    let level = (scale.log2().floor().max(0.0) as u32).min(6);
    let every = f32::from(1u16 << level);
    let side = i32::from(SIDE);
    let mut tiles: HashMap<[i32; 2], Vec<u8>> = HashMap::new();
    let mut again = false;
    let mut pixels = Vec::with_capacity(size[0] * size[1]);
    for y in 0..size[1] {
        for x in 0..size[0] {
            // The middle of the pixel, in those of the layer at this level.
            let at = [x, y].map(|v| (v as f32 + 0.5) * scale);
            let own = [0, 1].map(|i| ((at[i] - job.at[i] as f32) / every).floor() as i32);
            let tile = own.map(|v| v.div_euclid(side));
            let loaded = tiles.entry(tile).or_insert_with(|| {
                let mut read = |name: BlockName| blocks.read(name).ok();
                if steps::key(&job.tiles, tile, level).is_none() {
                    return Vec::new();
                }
                let mode = job.info.mode;
                let (bytes, missing) = steps::load(
                    &job.tiles,
                    mode,
                    job.is_mask,
                    tile,
                    level,
                    Channel::Byte,
                    &mut read,
                );
                again |= !missing.is_empty();
                bytes
            });
            let from = (own[1].rem_euclid(side) * side + own[0].rem_euclid(side)) as usize * 4;
            let [r, g, b, a] = match loaded.get(from..from + 4) {
                Some(pixel) => [pixel[0], pixel[1], pixel[2], pixel[3]],
                None => [0; 4],
            };
            pixels.push(match job.is_mask {
                true => {
                    let outside = if job.outside { 255.0 } else { 0.0 };
                    let part = f32::from(a) / 255.0;
                    let v = f32::from(r) * part + outside * (1.0 - part);
                    egui::Color32::from_gray((v + 0.5) as u8)
                }
                false => egui::Color32::from_rgba_unmultiplied(r, g, b, a),
            });
        }
    }
    Made {
        of: job.of.clone(),
        stamp: job.stamp,
        picture: ColorImage::new(size, pixels),
        again,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bae_blocks::Record;
    use bae_model::tiles::Content;
    use bae_photo::query::ColorMode;

    fn job(size: [u32; 2], at: [i32; 2], blocks: &Blocks, is_mask: bool) -> Job {
        let format = match is_mask {
            true => bae_photo::tiles::mask_format(8),
            false => bae_photo::tiles::format(ColorMode::Rgb, 8),
        };
        // One tile: red, or black on a mask.
        let pixel: &[u8] = if is_mask { &[0] } else { &[255, 0, 0, 255] };
        let record = Record::new(format, pixel.repeat(256 * 256)).unwrap();
        let mut tiles = Tiles::new(format);
        tiles.put([([0, 0], Content::Block(blocks.put(record)))]);
        Job {
            of: PrimPath::root(),
            stamp: 1,
            tiles: Arc::new(tiles),
            at,
            is_mask,
            outside: true,
            info: PhotoInfo {
                path: PrimPath::root(),
                name: String::new(),
                size,
                origin: [0; 2],
                resolution: 72.0,
                mode: ColorMode::Rgb,
                depth: 8,
            },
        }
    }

    #[test]
    fn a_layer_is_where_it_is_on_the_canvas() {
        let dir = tempfile::tempdir().unwrap();
        let blocks = Blocks::new(dir.path(), None);
        // A quarter of the width and half of the height, in the middle.
        let made = make(&job([1024, 512], [384, 128], &blocks, false), &blocks);
        assert_eq!(made.picture.size, [64, 32]);
        let red = egui::Color32::RED;
        let count = made.picture.pixels.iter().filter(|p| **p == red).count();
        assert_eq!(count, 16 * 16);
        assert_eq!(made.picture[(24, 8)], red);
        assert_eq!(made.picture[(23, 8)], egui::Color32::TRANSPARENT);
        assert!(!made.again);
        let mask = make(&job([1024, 512], [0, 0], &blocks, true), &blocks);
        assert_eq!(mask.picture[(0, 0)], egui::Color32::BLACK);
        assert_eq!(mask.picture[(63, 31)], egui::Color32::WHITE);
        // As high as it is wide at most, however large.
        assert_eq!(size_of([30_000, 1]), [64, 1]);
    }
}
