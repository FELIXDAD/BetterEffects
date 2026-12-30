//! The pictures a frame reads besides its input, gathered some at a time.
//!
//! A simulation that starts late reads its layer at every step before: two hundred pictures of
//! a few seconds in 4K, which as textures are 14 GB of the graphics card's. So they are drawn in
//! lots ([`bae_render::Effect::layers_at_once`]): each is written into the memory the plug-in
//! will read it from, and its textures are free for the next. That memory then becomes the
//! runner's.

use std::sync::Arc;

use bae_aex_host::ipc::{
    Depth, Frame, FrameLayout, FrameMemory, LayerTime, OtherFrame, REGION_ALIGN, WORLD_SLACK,
    memory_of,
};
use bae_gpu::GpuContext;
use bae_ipc::shm::Shm;
use bae_render::effect::LayerDependency;
use bae_render::{EncodeContext, GpuImage};
use parking_lot::Mutex;

use crate::effect::same_image;
use crate::gpu_frame::{FrameBuffers, FramePasses};

/// Bytes of pictures drawn at a time.
const LOT: u64 = 1 << 30;
/// How many those are at least, whatever their size: a plug-in that looks at a few frames
/// around its own gets them all at once.
const LEAST: u64 = 8;
const MOST: u64 = 64;

/// Environment variable with how many pictures are drawn at a time instead (measurements,
/// tests; 0: all).
pub const PICTURES_ENV: &str = "BAE_AEX_PICTURES";

static SET: Mutex<Option<usize>> = Mutex::new(None);

/// [`PICTURES_ENV`] for a test that needs several.
#[doc(hidden)]
pub fn set_pictures_at_once(pictures: Option<usize>) {
    *SET.lock() = pictures;
}

/// The layer parameter of a picture the plug-in does not ask for: BAE's own effect does, if
/// the plug-in fails.
const NOBODY: u32 = u32::MAX;

/// How many pictures of `bytes` are drawn at a time.
pub fn at_once(bytes: u64) -> Option<usize> {
    let set = || std::env::var(PICTURES_ENV).ok()?.parse().ok();
    match SET.lock().or_else(set) {
        Some(0) => None,
        Some(n) => Some(n),
        None => Some((LOT / bytes.max(1)).clamp(LEAST, MOST) as usize),
    }
}

/// Another picture a frame reads: what the plug-in is told of it, without its size, and what
/// BAE draws for it (`None`: there is nothing to draw).
#[derive(Clone, Debug)]
pub struct Wanted {
    pub frame: OtherFrame,
    pub dep: Option<LayerDependency>,
    /// It is a layer parameter's now, of which the plug-in is not told if it is not there.
    pub of_param: bool,
}

impl Wanted {
    /// The effect's own layer at another time.
    pub fn is_own(&self) -> bool {
        self.frame.param == 0 && self.frame.render.is_none()
    }

    /// It with the size of `image`.
    pub fn sized(&self, image: &GpuImage) -> OtherFrame {
        let [width, height] = image.texel_size();
        OtherFrame {
            width,
            height,
            origin: crate::effect::origin_of(image),
            ..self.frame
        }
    }
}

/// How the pictures of a frame are written.
#[derive(Clone, Copy)]
pub struct How {
    pub depth: Depth,
    pub hidden_colors: bool,
    /// Bytes of the input, which comes first, and of the output, which comes last.
    pub input: usize,
    pub output: usize,
}

/// `end` bytes and a world of `len` after it: where the next one starts ([`FrameLayout`]).
fn after(end: usize, len: usize) -> usize {
    (end + len + WORLD_SLACK).next_multiple_of(REGION_ALIGN)
}

/// Memory nobody has yet, and its buffers.
struct Block {
    gpu: Arc<GpuContext>,
    /// (The buffers go first.)
    it: Option<(FrameBuffers, Shm)>,
}

impl Block {
    fn new(gpu: &Arc<GpuContext>, len: usize) -> Result<Block, String> {
        let mut shm = Shm::create(len.next_multiple_of(REGION_ALIGN))
            .map_err(|e| format!("cannot make frame memory: {e}"))?;
        let frames = FrameBuffers::new(gpu, memory_of(&mut shm, 0))?;
        Ok(Block {
            gpu: gpu.clone(),
            it: Some((frames, shm)),
        })
    }

    fn frames(&self) -> &FrameBuffers {
        &self.it.as_ref().expect("until it is taken").0
    }

    fn len(&self) -> usize {
        self.it.as_ref().map_or(0, |(_, shm)| shm.map.len())
    }

    fn memory(&mut self) -> FrameMemory {
        memory_of(&mut self.it.as_mut().expect("until it is taken").1, 0)
    }
}

impl Drop for Block {
    fn drop(&mut self) {
        // The frame was given up: the graphics card may still write into it.
        if self.it.is_some() {
            let _ = self.gpu.wait_idle();
        }
    }
}

/// A picture that is written.
struct Picture {
    /// What BAE drew it for.
    deps: Vec<LayerDependency>,
    /// The effect's own layer at another time.
    own: bool,
    content: Option<u64>,
    size: OtherFrame,
    start: usize,
}

/// What is gathered of a frame so far.
#[derive(Default)]
pub struct Gathered {
    block: Option<Block>,
    pictures: Vec<Picture>,
    /// The last one, which is the same as the next if the layer stands still.
    last: Option<GpuImage>,
    /// Where the next one starts.
    end: usize,
    /// How many came, and the most one took.
    came: usize,
    largest: usize,
    /// Why there will be no frame.
    pub failed: Option<String>,
}

/// A frame's pictures, all of them.
pub struct Whole {
    pub others: Vec<OtherFrame>,
    pub same: Vec<(u32, u32, LayerTime)>,
    pub frames: FrameBuffers,
    pub shm: Shm,
}

impl Gathered {
    pub fn failed(why: String) -> Gathered {
        Gathered {
            failed: Some(why),
            ..Default::default()
        }
    }

    /// Writes the pictures that are there now, of `all` there are of this frame. `fits` says
    /// why there may not be so much memory.
    pub fn take(
        &mut self,
        ctx: &mut EncodeContext<'_>,
        how: How,
        all: usize,
        is_own: impl Fn(&LayerDependency) -> bool,
        fits: impl Fn(usize) -> Result<(), String>,
    ) -> Result<(), String> {
        for (dep, image) in ctx.effect_layers().to_vec() {
            self.came += 1;
            let own = is_own(&dep);
            let content = image.content_key();
            let last = self.pictures.len().wrapping_sub(1);
            // (A layer that stands still is one picture at all times.)
            let same = |(i, p): (usize, &Picture)| {
                let last = self.last.as_ref().filter(|_| i == last);
                p.own == own
                    && (last.is_some_and(|last| same_image(Some(last), Some(&image)))
                        || content.is_some() && p.content == content)
            };
            if let Some(there) = self.pictures.iter().enumerate().position(same) {
                self.pictures[there].deps.push(dep);
                continue;
            }
            let [width, height] = image.texel_size();
            let size = OtherFrame {
                width,
                height,
                origin: crate::effect::origin_of(&image),
                ..OtherFrame::empty(NOBODY, LayerTime { time: 0, scale: 1 })
            };
            let start = self.room_for(ctx, how, size.len(how.depth), all, &fits)?;
            let block = self.block.as_ref().expect("there is room");
            FramePasses::get(ctx.gpu).to_ae(
                ctx.gpu,
                ctx.encoder(),
                &image.texture,
                ([0, 0], [width, height]),
                [width, height],
                (image.alpha, how.hidden_colors && own),
                how.depth,
                block.frames().target(),
                start as u64,
            );
            self.pictures.push(Picture {
                deps: vec![dep],
                own,
                content,
                size,
                start,
            });
            self.last = Some(image);
        }
        Ok(())
    }

    /// Where a picture of `len` bytes goes. The memory is made for all of them as if the ones
    /// to come were as large as the largest so far, and anew if they are larger.
    fn room_for(
        &mut self,
        ctx: &mut EncodeContext<'_>,
        how: How,
        len: usize,
        all: usize,
        fits: impl Fn(usize) -> Result<(), String>,
    ) -> Result<usize, String> {
        self.end = self.end.max(after(0, how.input));
        self.largest = self.largest.max(len);
        let (start, next) = (self.end, after(self.end, len));
        if self.block.as_ref().map_or(0, Block::len) < after(next, how.output) {
            let to_come = all.saturating_sub(self.came);
            let all = next + to_come * after(0, self.largest);
            self.grow(ctx, after(all, how.output), &fits)?;
        }
        self.end = next;
        Ok(start)
    }

    fn grow(
        &mut self,
        ctx: &mut EncodeContext<'_>,
        len: usize,
        fits: impl Fn(usize) -> Result<(), String>,
    ) -> Result<(), String> {
        fits(len)?;
        let mut new = Block::new(ctx.gpu, len)?;
        if let Some(mut old) = self.block.take() {
            crate::effect::flush(ctx)?;
            let (from, to) = (old.memory(), new.memory());
            (old.frames()).copy_to(ctx.gpu, from, 0..self.end, (new.frames(), to, 0));
        }
        self.block = Some(new);
        Ok(())
    }

    /// There are no more: with what `frame` needs besides, and as what the plug-in `wants`
    /// them, its layer parameters' first.
    pub fn whole(
        mut self,
        ctx: &mut EncodeContext<'_>,
        how: How,
        frame: &Frame,
        wants: &[Wanted],
        fits: impl Fn(usize) -> Result<(), String>,
    ) -> Result<Whole, String> {
        let mut labels: Vec<Option<OtherFrame>> = vec![None; self.pictures.len()];
        // Those that are one more thing to the plug-in, which has to have them as that, too.
        let mut again: Vec<(usize, OtherFrame)> = Vec::new();
        let mut empty: Vec<OtherFrame> = Vec::new();
        let (mut same, mut same_empty) = (Vec::new(), Vec::new());
        for want in wants {
            let (is_render, at) = (want.frame.render.is_some(), want.frame.at);
            let there = want.dep.as_ref().and_then(|dep| {
                let mut pictures = self.pictures.iter();
                pictures.position(|p| p.deps.contains(dep))
            });
            let Some(i) = there else {
                let own = want.is_own();
                let one = |o: &OtherFrame| o.render.is_none() && (o.param == 0) == own;
                match empty.iter().position(one).filter(|_| !is_render) {
                    _ if want.of_param => {}
                    Some(at_one) => same_empty.push((at_one, want.frame.param, at)),
                    None => empty.push(want.frame),
                }
                continue;
            };
            let label = OtherFrame {
                param: want.frame.param,
                at,
                render: want.frame.render,
                ..self.pictures[i].size
            };
            match &labels[i] {
                None => labels[i] = Some(label),
                Some(_) if is_render || want.of_param => again.push((i, label)),
                Some(l) if l.render.is_some() || (l.param == 0) != want.is_own() => {
                    again.push((i, label));
                }
                Some(_) => same.push((i, want.frame.param, at)),
            }
        }
        let written = labels.iter().zip(&self.pictures);
        let mut others: Vec<OtherFrame> = written.map(|(l, p)| l.unwrap_or(p.size)).collect();
        others.extend(again.iter().map(|(_, label)| *label));
        let before_empty = others.len();
        others.extend(empty);
        let same_empty = same_empty.into_iter();
        same.extend(same_empty.map(|(i, param, at)| (before_empty + i, param, at)));
        // (Counted without the layer renders.)
        let plain = |i: usize| others[..i].iter().filter(|o| o.render.is_none()).count() as u32;
        let same = same.into_iter().map(|(i, param, at)| (plain(i), param, at));
        let same = same.collect();

        let layout = FrameLayout::new(frame, &others);
        if self.block.as_ref().map_or(0, Block::len) < layout.len {
            self.end = self.end.max(after(0, how.input));
            self.grow(ctx, layout.len, &fits)?;
        }
        // The graphics card is done with it before the plug-in gets it.
        crate::effect::flush(ctx)?;
        let block = self.block.as_mut().expect("there is one by now");
        let places = self.pictures.iter().zip(&layout.others);
        if places.clone().any(|(p, r)| p.start != r.start) {
            return Err("the frame's pictures are not where they should be".into());
        }
        let memory = block.memory();
        for ((i, _), to) in again.iter().zip(&layout.others[self.pictures.len()..]) {
            let from = layout.others[*i].clone();
            let frames = block.frames();
            frames.copy_to(ctx.gpu, memory, from, (frames, memory, to.start));
        }
        let (frames, shm) = block.it.take().expect("until it is taken");
        Ok(Whole {
            others,
            same,
            frames,
            shm,
        })
    }
}
