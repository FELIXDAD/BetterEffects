//! One presenter per screen. Only the mailbox is shared with the event loop.
//! No lock is held during acquire, queue submission, presentation or pacing.

use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use bae_gpu::{
    GpuContext, GpuError, PresentModePreference, SurfaceColorPreference, SurfaceOptions,
    WindowSurface, wgpu,
};
use bae_ui_motion::transmit::Frame;
use winit::{event_loop::ActiveEventLoop, window::Window};

use super::super::{extended_display, refresh_interval};
use super::{blit::Blit, screen::Screen};

pub(super) type Format = (wgpu::TextureFormat, wgpu::SurfaceColorSpace);

struct Slot {
    pending: Option<Frame>,
    last: Option<(u64, f32, [f32; 4])>,
    format: Format,
    stop: bool,
}

impl Slot {
    // Return the previous cache lease so its last reference is dropped outside
    // the mailbox lock, even when a monitor is far behind.
    fn offer(&mut self, frame: &Frame) -> (bool, Option<Frame>) {
        let stamp = match frame {
            Frame::Hold => return (false, None),
            Frame::Black => (0, 0.0, [0.0; 4]),
            Frame::Picture {
                image,
                aspect,
                rect,
                ..
            } => (image.generation, *aspect, *rect),
        };
        if self.last == Some(stamp) {
            return (false, None);
        }
        self.last = Some(stamp);
        (true, self.pending.replace(frame.clone()))
    }
}

pub(super) struct Output {
    pub screen: Screen,
    pub window: Arc<Window>,
    pub color: SurfaceColorPreference,
    slot: Arc<Mutex<Slot>>,
    worker: JoinHandle<()>,
}

impl Output {
    pub fn new(
        event_loop: &ActiveEventLoop,
        gpu: &Arc<GpuContext>,
        main: &Arc<Window>,
        screen: &Screen,
        color: SurfaceColorPreference,
    ) -> anyhow::Result<Self> {
        let window = Arc::new(screen.window(event_loop)?);
        // Keep the viewer's device even on a hybrid system. The native swapchain
        // handles cross-adapter presentation. Reject an unsupported surface.
        let raw = gpu.create_surface(window.clone())?;
        let size = window.inner_size();
        let mut surface = WindowSurface::new(
            gpu,
            raw,
            size.width,
            size.height,
            SurfaceOptions {
                present_mode: PresentModePreference::LowLatency,
                frame_latency: 1,
                color,
            },
        )?;
        #[cfg(windows)]
        if let Some(hwnd) = super::super::dialogs::hwnd(&window) {
            surface.of_window(hwnd.0 as isize);
        }
        let slot = Arc::new(Mutex::new(Slot {
            pending: None,
            last: None,
            format: (surface.format(), surface.color_space()),
            stop: false,
        }));
        let mailbox = slot.clone();
        let editor = main.clone();
        let period = refresh_interval(screen.rate.filter(|r| *r >= 1000));
        let worker = thread::Builder::new()
            .name("video output".into())
            .spawn(move || {
                if let Err(error) = present(&mut surface, period, &mailbox, &editor) {
                    tracing::warn!("video output stopped: {error}");
                }
                drop(surface);
                tracing::info!("video output thread exited");
                editor.request_redraw();
            })?;
        tracing::info!(
            width = size.width,
            height = size.height,
            "video output opened"
        );
        Ok(Self {
            window,
            screen: screen.clone(),
            color,
            slot,
            worker,
        })
    }

    pub fn running(&self) -> bool {
        !self.worker.is_finished()
    }

    pub fn format(&self) -> Format {
        self.slot.lock().unwrap().format
    }

    pub fn invalidate(&self) {
        self.slot.lock().unwrap().last = None;
    }

    pub fn submit(&self, frame: &Frame) {
        let (wake, previous) = self.slot.lock().unwrap().offer(frame);
        if wake {
            self.worker.thread().unpark();
        }
        drop(previous);
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        // Never join a thread waiting for a drawable on the event loop.
        self.window.set_visible(false);
        tracing::info!("video output closed");
        self.slot.lock().unwrap().stop = true;
        self.worker.thread().unpark();
    }
}

fn present(
    surface: &mut WindowSurface,
    period: Duration,
    mailbox: &Mutex<Slot>,
    main: &Window,
) -> Result<(), GpuError> {
    let gpu = surface.context().clone();
    if gpu.is_lost() {
        return Ok(());
    }
    let mut blit = Blit::new(gpu.device(), surface.format());
    let mut first = true;
    let mut due = Instant::now();
    loop {
        let now = Instant::now();
        if gpu.is_lost() {
            return Ok(());
        }
        if surface.look_at_display(now, true) {
            {
                let mut slot = mailbox.lock().unwrap();
                slot.format = (surface.format(), surface.color_space());
                slot.last = None;
            }
            main.request_redraw();
        }
        let wait = {
            let slot = mailbox.lock().unwrap();
            if slot.stop {
                return Ok(());
            }
            if slot.pending.is_some() {
                due.saturating_duration_since(now)
            } else {
                Duration::from_secs(1)
            }
        };
        if !wait.is_zero() {
            thread::park_timeout(wait);
            continue;
        }
        if blit.format != surface.format() {
            blit = Blit::new(gpu.device(), surface.format());
        }
        let Some(target) = surface.acquire()? else {
            due = Instant::now() + period;
            continue;
        };
        // A faster main display may have replaced the frame during acquire.
        let frame = {
            let mut slot = mailbox.lock().unwrap();
            if slot.stop {
                return Ok(());
            }
            slot.pending.take().unwrap()
        };
        if gpu.is_lost() {
            return Ok(());
        }
        let start = Instant::now();
        blit.draw(
            &gpu,
            target.view(),
            extended_display(surface.color_space()),
            surface.white(),
            &frame,
        );
        let suboptimal = target.is_suboptimal();
        target.present();
        if first && let Frame::Picture { image, .. } = &frame {
            tracing::info!(source = ?image.size, source_format = ?image.format,
                display = ?surface.color_space(), "video output first picture");
            first = false;
        }
        drop(frame);
        if suboptimal {
            surface.handle_suboptimal();
        }
        due = if start.duration_since(due) >= period {
            start + period
        } else {
            due + period
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bae_gpu::viewport::ViewportTexture;

    #[test]
    fn slow_display_keeps_one_frame_and_holds_it_through_a_draft() {
        let Some(gpu) = bae_gpu::testing::shared_context() else {
            return;
        };
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let texture = gpu.device().create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d::default(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let mut slot = Slot {
            pending: None,
            last: None,
            format: (format, wgpu::SurfaceColorSpace::Auto),
            stop: false,
        };
        let lease = Arc::new(());
        for generation in 1..=144 {
            let frame = Frame::Picture {
                image: ViewportTexture {
                    view: texture.create_view(&Default::default()),
                    size: [1, 1],
                    format,
                    filter: wgpu::FilterMode::Linear,
                    generation,
                },
                space: None,
                aspect: 1.,
                rect: [0., 0., 1., 1.],
                lease: Some(lease.clone()),
            };
            assert!(slot.offer(&frame).0);
            assert!(!slot.offer(&frame).0);
            drop(frame);
            assert_eq!(Arc::strong_count(&lease), 2);
        }
        assert!(!slot.offer(&Frame::Hold).0);
        let Some(Frame::Picture { image, .. }) = slot.pending.take() else {
            panic!("no frame")
        };
        assert_eq!(image.generation, 144);
        assert_eq!(Arc::strong_count(&lease), 1);
    }
}
