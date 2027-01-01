//! The shell owns the device list and native windows. No video window is an
//! egui viewport, a dock target, a source of input or a playback clock.

mod blit;
mod output;
mod screen;

use std::sync::Arc;
use std::time::{Duration, Instant};

use bae_prefs::{
    Preferences,
    keys::{TRANSMIT, TRANSMIT_BACKGROUND},
};
use bae_ui_motion::transmit::Feed;
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::WindowId;

use super::{Shell, follow_displays, surface_color, tr};
use output::Output;

#[derive(Default)]
pub(super) struct Video {
    pub enabled: bool,
    prefs: Option<Arc<Preferences>>,
    next: Option<Instant>,
    screens: Vec<screen::Screen>,
    outputs: Vec<Output>,
    front: bool,
    failed: bool,
}

impl Video {
    pub fn new(prefs: &Preferences) -> Self {
        Self {
            enabled: prefs.bool(TRANSMIT),
            ..Default::default()
        }
    }

    pub fn resumed(&mut self) {
        if self.next.is_some() {
            self.next = Some(Instant::now());
            for output in &self.outputs {
                output.invalidate();
            }
        }
    }

    pub fn running(&self) -> bool {
        !self.outputs.is_empty()
    }

    pub fn request_redraw(&self) {
        if let Some(output) = self.outputs.first() {
            output.window.request_redraw();
        }
    }

    pub fn formats(&self) -> impl Iterator<Item = output::Format> + '_ {
        self.outputs.iter().map(Output::format)
    }

    pub fn submit(&self, feed: &Feed) {
        let frame = feed.take();
        for output in &self.outputs {
            output.submit(&frame);
        }
    }
}

fn toggle(prefs: &mut Preferences, first: Option<&str>) -> bool {
    let unselected = prefs.video_devices().next().is_none();
    let enable = unselected || !prefs.bool(TRANSMIT);
    if unselected {
        let Some(id) = first else { return false };
        prefs.set_video_device(id, true);
    }
    prefs.set(TRANSMIT, enable);
    true
}

impl Shell {
    pub(super) fn toggle_video(&mut self) {
        if let Some(view) = &self.view {
            let editing = self.workspace.preferences_open();
            let mut prefs = if editing {
                self.workspace.settings_draft().clone()
            } else {
                (*self.prefs.current()).clone()
            };
            let first = if prefs.video_devices().next().is_none() {
                screen::list(&view.window)
                    .into_iter()
                    .find(|s| !s.device.main)
            } else {
                None
            };
            if !toggle(&mut prefs, first.as_ref().map(|s| s.device.id.as_str())) {
                self.set_notice(tr("No second display").to_owned());
            } else if editing {
                self.workspace.settings_dialog().preview_video(&prefs);
            } else if let Err(error) = self.prefs.set(prefs) {
                let inv = bae_ui::panel::settings_not_saved(&error);
                self.set_notice(inv.params["text"].as_str().unwrap_or_default().into());
            }
        }
        self.request_redraw();
    }

    /// Events for video windows must never reach normal window handling, even
    /// when the editor uses native floating panels.
    pub(super) fn video_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        id: WindowId,
        event: &WindowEvent,
    ) -> bool {
        let Some(view) = self.view.as_mut() else {
            return false;
        };
        let video = &mut view.video;
        if !video.running() {
            return false;
        }
        if id == view.window.id() {
            match event {
                WindowEvent::Occluded(false) => video.resumed(),
                WindowEvent::Occluded(true) => video.request_redraw(),
                WindowEvent::Resized(size) if size.width == 0 || size.height == 0 => {
                    video.request_redraw()
                }
                _ => {}
            }
        }
        let output = video.outputs.iter().find(|o| o.window.id() == id);
        if matches!(event, WindowEvent::KeyboardInput { event, .. }
            if event.state.is_pressed() && !event.repeat && event.physical_key == PhysicalKey::Code(KeyCode::Escape))
            && (output.is_some()
                || video
                    .outputs
                    .iter()
                    .any(|o| o.screen.under_pointer(&o.window)))
        {
            self.toggle_video();
            return true;
        }
        let Some(output) = output else { return false };
        match event {
            WindowEvent::CloseRequested => self.toggle_video(),
            WindowEvent::RedrawRequested => self.redraw(event_loop),
            WindowEvent::Resized(_)
            | WindowEvent::Moved(_)
            | WindowEvent::ScaleFactorChanged { .. }
            | WindowEvent::Occluded(false) => {
                output.invalidate();
                view.window.request_redraw();
            }
            _ => {}
        }
        true
    }

    /// Reconcile monitor changes, sleep/wake, focus and Preferences preview
    /// (including Cancel). Disabled output has no timer or monitor enumeration.
    pub(super) fn sync_video(
        &mut self,
        event_loop: &ActiveEventLoop,
        now: Instant,
    ) -> Option<Instant> {
        let view = self.view.as_mut()?;
        let video = &mut view.video;
        let editing = self.workspace.preferences_open();
        if !video.enabled && !editing && video.next.is_none() {
            return None;
        }
        let prefs = self.prefs.display();
        let enabled = prefs.bool(TRANSMIT);
        let page = editing && self.workspace.settings_dialog().page() == "video";
        if !enabled && !page {
            if video.next.take().is_some() {
                let running = video.running();
                *video = Video::new(&self.prefs.current());
                if running {
                    self.app.remove_resource::<Feed>();
                    follow_displays(view, &self.floats.borrow());
                    view.window.request_redraw();
                }
            }
            return None;
        }
        let front = !prefs.bool(TRANSMIT_BACKGROUND)
            || view.window.has_focus()
            || self.floats.borrow().any_focused();
        let poll = video.next.is_none_or(|t| t <= now);
        let changed = video.prefs.as_ref().is_none_or(|p| !Arc::ptr_eq(p, &prefs));
        if !poll && !changed && front == video.front {
            return video.next;
        }
        video.front = front;
        let mut redraw = false;
        if poll {
            let screens = screen::list(&view.window);
            if screens != video.screens {
                self.workspace.settings_dialog().video_devices =
                    screens.iter().map(|s| s.device.clone()).collect();
                video.screens = screens;
                redraw = true;
            }
            video.next = Some(now + Duration::from_secs(1));
        }
        let next = video.next;
        let selected = |s: &screen::Screen| {
            enabled && front && !s.device.main && prefs.video_devices().any(|id| id == s.device.id)
        };
        let color = surface_color(&prefs);
        let count = video.outputs.len();
        video.outputs.retain(|o| {
            o.running()
                && o.color == color
                && selected(&o.screen)
                && video.screens.contains(&o.screen)
        });
        let mut failed = false;
        for screen in video.screens.iter().filter(|s| selected(s)) {
            if video.outputs.iter().any(|o| o.screen == *screen) {
                continue;
            }
            match Output::new(event_loop, &view.gpu, &view.window, screen, color) {
                Ok(output) => {
                    tracing::info!(main = ?view.surface.color_space(), video = ?output.format().1, "video display spaces");
                    video.outputs.push(output);
                    redraw = true;
                }
                Err(error) => {
                    if !video.failed {
                        tracing::warn!("cannot open video output: {error}");
                    }
                    failed = true;
                }
            }
        }
        let unavailable = failed && !video.failed;
        video.failed = failed;
        let single = enabled
            && video.screens.iter().all(|s| s.device.main)
            && video.prefs.as_ref().is_none_or(|p| !p.bool(TRANSMIT));
        video.prefs = Some(prefs);
        if count == 0 && video.running() {
            self.app.insert_resource(Feed::default());
        } else if count > 0 && !video.running() {
            self.app.remove_resource::<Feed>();
        }
        let redraw = redraw || count != video.outputs.len();
        if redraw || video.running() {
            if redraw {
                self.hidden = None;
            }
            follow_displays(view, &self.floats.borrow());
        }
        if redraw {
            view.video.request_redraw();
            view.window.request_redraw();
        }
        if unavailable {
            self.set_notice(tr("Output device unavailable").into());
        } else if single && !editing {
            self.set_notice(tr("No second display").into());
        }
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_selects_once_and_never_redirects_a_disconnected_monitor() {
        let mut p = Preferences::default();
        assert!(!toggle(&mut p, None));
        assert!(!p.bool(TRANSMIT));
        p.set(TRANSMIT, true); // Enabled in Preferences without a device yet.
        assert!(toggle(&mut p, Some("A")));
        assert!(p.bool(TRANSMIT));
        assert!(toggle(&mut p, None));
        assert!(!p.bool(TRANSMIT));
        assert!(toggle(&mut p, Some("B")));
        assert_eq!(p.video_devices().collect::<Vec<_>>(), ["A"]);
    }
}
