//! The shell installs a feed only while a video window is listening. Capture the
//! exact view each panel paints, before guides, tools and other egui primitives.

use std::sync::{Arc, Mutex};

use bae_gpu::viewport::{ViewportTexture, ViewportTextureId, ViewportTextureRegistry};
use bae_ui::{PanelContext, PanelId};

use crate::ExtendedDisplay;
use crate::gpu_preview::PreviewImage;

#[derive(Clone, Default)]
pub enum Frame {
    /// No viewer in the workbench.
    #[default]
    Black,
    /// Waiting for an image, or intentionally showing a draft.
    Hold,
    Picture {
        image: ViewportTexture,
        space: Option<ExtendedDisplay>,
        aspect: f32,
        /// Part of the full aperture covered by the texture, in fractions.
        rect: [f32; 4],
        /// Keep a playback cache slot out of the free list until queue submission.
        lease: Option<Arc<dyn Send + Sync>>,
    },
}

#[derive(Default)]
pub struct Feed(Mutex<Selection>);

#[derive(Default)]
struct Selection {
    last: Option<PanelId>,
    next: Option<(u8, PanelId, Frame)>,
}

impl Selection {
    fn offer(&mut self, panel: &PanelId, focused: bool, frame: impl FnOnce() -> Frame) {
        // A control in another panel (e.g. the timeline) keeps the last viewer.
        let priority = if focused {
            3
        } else if self.last.as_ref() == Some(panel) {
            2
        } else {
            u8::from(panel.kind() == "composition")
        };
        if self.next.as_ref().is_none_or(|(p, ..)| priority >= *p) {
            self.next = Some((priority, panel.clone(), frame()));
        }
    }

    fn take(&mut self) -> Frame {
        if let Some((_, panel, frame)) = self.next.take() {
            self.last = Some(panel);
            frame
        } else {
            self.last = None;
            Frame::Black
        }
    }
}

impl Feed {
    pub fn take(&self) -> Frame {
        self.0.lock().unwrap().take()
    }

    pub(crate) fn preview(
        &self,
        cx: &PanelContext<'_>,
        image: Option<PreviewImage>,
        [w, h]: [u32; 2],
        pixel_aspect: f32,
        lease: Option<&Arc<dyn Send + Sync>>,
    ) {
        let (w, h) = (w.max(1) as f32, h.max(1) as f32);
        let rect = image.map_or([0.0, 0.0, 1.0, 1.0], |i| {
            let r = i.rect;
            [
                r.x0 as f32 / w,
                r.y0 as f32 / h,
                r.x1 as f32 / w,
                r.y1 as f32 / h,
            ]
        });
        self.offer(
            cx,
            image.map(|i| i.viewport),
            w * pixel_aspect / h,
            rect,
            lease,
        );
    }

    pub(crate) fn offer(
        &self,
        cx: &PanelContext<'_>,
        id: Option<ViewportTextureId>,
        aspect: f32,
        rect: [f32; 4],
        lease: Option<&Arc<dyn Send + Sync>>,
    ) {
        self.0.lock().unwrap().offer(cx.panel, cx.focused, || {
            let Some(image) =
                id.and_then(|id| cx.resources.get::<Arc<ViewportTextureRegistry>>()?.get(id))
            else {
                return Frame::Hold;
            };
            let space = if image.format == bae_gpu::wgpu::TextureFormat::Rgba16Float {
                crate::display_color::extended_display()
            } else {
                None
            };
            Frame::Picture {
                image,
                space,
                aspect,
                rect,
                lease: lease.cloned(),
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_beats_draw_order_and_other_panels_keep_the_last_viewer() {
        let mut s = Selection::default();
        for kind in ["layer", "footage", "composition:locked"] {
            let panel = PanelId::new(kind);
            for focus in [true, false] {
                s.offer(&panel, focus, || Frame::Hold);
                s.offer(&"composition".into(), false, || Frame::Black);
                assert!(matches!(s.take(), Frame::Hold));
                assert_eq!(s.last.as_ref(), Some(&panel));
            }
        }
        assert!(matches!(s.take(), Frame::Black));
    }
}
