//! Optional, out-of-process path tracing. There is no Cycles code or device
//! discovery in the application. Non-rendered views never launch the helper.
mod cache;
mod client;
pub use cache::{Pending, Stream, View};
pub(crate) use cache::{composite, prefetch, resolve};
mod scene;

use client::Client;
use parking_lot::Mutex;
pub use scene::{Scene, enabled, selected};
use std::path::PathBuf;
use std::sync::{Arc, mpsc};

pub fn program() -> Option<PathBuf> {
    let name = if cfg!(windows) {
        "rimcycles.exe"
    } else {
        "rimcycles"
    };
    let base = std::env::current_exe()
        .ok()?
        .parent()?
        .join("components/rimcycles");
    [base.join(name), base.join("5.3.0").join(name)]
        .into_iter()
        .find(|p| p.is_file())
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Settings {
    width: u32,
    height: u32,
    samples: u32,
    final_only: bool,
    moving: bool,
}
impl Settings {
    fn bytes(self) -> usize {
        self.width as usize * self.height as usize * 16
    }
    fn preview(scene: &Scene, fast: bool) -> Self {
        let [w, h] = scene.size;
        let edge = if fast { 1280. } else { f64::from(w.max(h)) };
        let scale = (f64::from(w.max(h)) / edge).max(1.);
        Self {
            width: (f64::from(w) / scale).round().max(1.) as u32,
            height: (f64::from(h) / scale).round().max(1.) as u32,
            samples: if fast { 1 } else { scene.samples.max(32) },
            final_only: fast,
            moving: fast,
        }
    }
}

struct Image {
    size: [u32; 2],
    samples: u32,
    done: bool,
    device: String,
    pixels: Vec<[f32; 4]>,
    half: Vec<u8>,
}

fn display_channel(linear: f32, alpha: f32) -> f32 {
    let x = (linear / alpha.max(1e-6)).max(0.);
    // Soft shoulder above middle grey, then the sRGB transfer.
    let x = if x > 0.7 { 1. - 0.09 / (x - 0.4) } else { x };
    if x <= 0.0031308 {
        12.92 * x
    } else {
        1.055 * x.powf(1. / 2.4) - 0.055
    }
}

impl Image {
    fn display(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.size[0] as usize * self.size[1] as usize * 4);
        if !self.half.is_empty() {
            static LUT: std::sync::LazyLock<Vec<u8>> = std::sync::LazyLock::new(|| {
                (0..=u16::MAX)
                    .map(|h| {
                        (display_channel(half::f16::from_bits(h).to_f32(), 1.) * 255. + 0.5) as u8
                    })
                    .collect()
            });
            let lut = &*LUT;
            for p in self.half.as_chunks::<8>().0 {
                let c = |i: usize| u16::from_le_bytes([p[i], p[i + 1]]);
                if c(6) == 0 {
                    bytes.extend_from_slice(&[0; 4]);
                } else if c(6) == 0x3c00 {
                    bytes.extend_from_slice(&[
                        lut[c(0) as usize],
                        lut[c(2) as usize],
                        lut[c(4) as usize],
                        255,
                    ]);
                } else {
                    let a = half::f16::from_bits(c(6)).to_f32().clamp(0., 1.);
                    let one = |i| {
                        (display_channel(half::f16::from_bits(c(i)).to_f32(), a) * 255. + 0.5) as u8
                    };
                    bytes.extend_from_slice(&[one(0), one(2), one(4), (a * 255. + 0.5) as u8]);
                }
            }
            return bytes;
        }
        for &[r, g, b, a] in &self.pixels {
            let alpha = a.clamp(0., 1.);
            let one = |linear: f32| (display_channel(linear, alpha) * 255. + 0.5) as u8;
            bytes.extend_from_slice(&[one(r), one(g), one(b), (alpha * 255. + 0.5) as u8]);
        }
        bytes
    }
}

#[cfg(target_os = "macos")]
fn device(scene: &Arc<Scene>) -> &'static str {
    use std::sync::{
        Once,
        atomic::{AtomicBool, Ordering},
    };
    static WARM: Once = Once::new();
    static READY: AtomicBool = AtomicBool::new(false);
    WARM.call_once(|| {
        let scene = scene.clone();
        let _ = std::thread::Builder::new()
            .name("Cycles Metal warmup".into())
            .spawn(move || {
                let _ = Client::default().render(
                    "METAL",
                    &scene,
                    Settings::preview(&scene, true),
                    || false,
                    |image| {
                        READY.store(image.device == "METAL", Ordering::Release);
                    },
                );
            });
    });
    if READY.load(Ordering::Acquire) {
        "METAL"
    } else {
        "CPU"
    }
}

#[cfg(not(target_os = "macos"))]
fn device(_scene: &Arc<Scene>) -> &'static str {
    "AUTO"
}

pub struct PreviewFrame {
    pub size: [usize; 2],
    pub rgba: Vec<u8>,
    pub samples: u32,
    pub done: bool,
    pub device: String,
}

struct Readback {
    generation: u64,
    stream: u64,
    image: Result<Image, String>,
}

#[derive(Default)]
struct Mailbox {
    generation: u64,
    stream: u64,
    pending: Option<Readback>,
    reply: Option<Result<PreviewFrame, String>>,
}

impl Mailbox {
    // The generation selects the newest queued request. A stream groups
    // consecutive interactive updates at one playhead and project revision.
    // Once rendering starts it can finish while the pointer keeps moving.
    fn advance(&mut self, continuing: bool) -> (u64, u64) {
        self.generation = self.generation.wrapping_add(1);
        if continuing && let Some(Ok(frame)) = self.reply.as_mut() {
            frame.done = false;
        } else {
            self.reply = None;
        }
        if !continuing {
            self.pending = None;
            self.stream = self.stream.wrapping_add(1);
        }
        (self.generation, self.stream)
    }

    // Copying out of shared memory has already finished. Only the newest
    // unprocessed readback waits behind the one being converted for display.
    fn convert(mailbox: &Mutex<Mailbox>) -> bool {
        let pending = mailbox.lock().pending.take();
        let Some(Readback {
            generation,
            stream,
            image,
        }) = pending
        else {
            return false;
        };
        let reply = image.map(|f| {
            let _convert = crate::view_timing::span(crate::view_timing::Phase::CyclesConvert);
            PreviewFrame {
                rgba: f.display(),
                size: f.size.map(|v| v as usize),
                samples: f.samples,
                done: f.done,
                device: f.device,
            }
        });
        mailbox.lock().publish(generation, stream, reply);
        true
    }

    fn publish(&mut self, generation: u64, stream: u64, mut reply: Result<PreviewFrame, String>) {
        if self.stream != stream {
            return;
        }
        if self.generation != generation {
            let Ok(frame) = &mut reply else { return };
            frame.done = false;
        }
        self.reply = Some(reply);
    }
}

struct ViewportJob {
    mailbox: Arc<Mutex<Mailbox>>,
    convert: Option<mpsc::SyncSender<()>>,
    generation: u64,
    stream: u64,
    scene: Arc<Scene>,
    settings: Settings,
}
impl ViewportJob {
    fn stale(&self) -> bool {
        self.mailbox.lock().generation != self.generation
    }
    fn run(&self, client: &mut Client, device: &str) {
        let publish = |image| {
            let mut mailbox = self.mailbox.lock();
            if mailbox.stream != self.stream {
                return;
            }
            mailbox.pending = Some(Readback {
                generation: self.generation,
                stream: self.stream,
                image,
            });
            drop(mailbox);
            // A full channel means the display worker is already notified.
            if let Some(tx) = &self.convert
                && !matches!(tx.try_send(()), Err(mpsc::TrySendError::Disconnected(_)))
            {
                return;
            }
            Mailbox::convert(&self.mailbox);
        };
        let result = client.render(
            device,
            &self.scene,
            self.settings,
            || self.mailbox.lock().stream != self.stream,
            |f| publish(Ok(f)),
        );
        if let Err(e) = result {
            publish(Err(e.to_string()));
        }
    }
}

/// Viewport, edit and composite frames use the same persistent component.
#[derive(Default)]
pub struct Preview {
    mailbox: Arc<Mutex<Mailbox>>,
    convert: Option<mpsc::SyncSender<()>>,
    last: Option<(u64, Settings, &'static str, u64)>,
}

impl Preview {
    pub fn spawn() -> std::io::Result<Self> {
        Self::spawn_with_wake(|| {})
    }

    /// Keep the component available for the next camera while the last
    /// readback is converted. Notify the viewer once its pixels are ready.
    pub fn spawn_with_wake(wake: impl Fn() + Send + 'static) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::sync_channel(1);
        let mut preview = Self::default();
        let mailbox = preview.mailbox.clone();
        std::thread::Builder::new()
            .name("Cycles display".into())
            .spawn(move || {
                while rx.recv().is_ok() {
                    if Mailbox::convert(&mailbox) {
                        wake();
                    }
                }
            })?;
        preview.convert = Some(tx);
        Ok(preview)
    }

    /// Returns true when the viewport needs to start a new display stream.
    /// During a gesture retain the previous texture until a replacement is ready.
    pub fn request(&mut self, scene: Arc<Scene>, dragging: bool) -> bool {
        let settings = Settings::preview(&scene, dragging);
        let key = (scene.key, settings, device(&scene), scene.viewport_scope);
        if self.last == Some(key) {
            return false;
        }
        let continuing = dragging
            && self.last.is_some_and(|(_, prev, device, scope)| {
                prev == settings && device == key.2 && scope == key.3
            });
        self.last = Some(key);
        let (generation, stream) = self.mailbox.lock().advance(continuing);
        if let Err(e) = cache::viewport(ViewportJob {
            mailbox: self.mailbox.clone(),
            convert: self.convert.clone(),
            generation,
            stream,
            scene,
            settings,
        }) {
            self.mailbox.lock().reply = Some(Err(e.to_string()));
        }
        !continuing
    }
    pub fn take(&self) -> Option<Result<PreviewFrame, String>> {
        let reply = self.mailbox.lock().reply.take();
        if let Some(Ok(_)) = reply {
            crate::view_timing::count(crate::view_timing::Phase::CyclesShown, 1);
        }
        reply
    }
}
impl Drop for Preview {
    fn drop(&mut self) {
        self.mailbox.lock().advance(false);
    }
}

#[cfg(test)]
mod tests;
