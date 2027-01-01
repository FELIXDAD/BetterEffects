//! The per-tracker selection is saved in tracker.configure.
use bae_aex::stay::point::{self, Method, Runner, TrackFrame, TrackPoint};
use bae_gpu::{
    GpuContext,
    transfer::{TextureReadback, TextureRegion},
    wgpu,
};
use bae_track::{
    gpu::Region,
    worker::{Image, PointMatcher},
};
use bae_ui::{
    dialog::{self, Choice},
    tr,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub(super) fn choose(ui: &mut egui::Ui, key: &mut String) {
    let methods = point::methods();
    if methods.is_empty() && key.is_empty() {
        dialog::fixed_dropdown(ui, "plug_in", tr("Built-in"), 120.);
        return;
    }
    let mut choices = vec![Choice::Item(tr("Built-in"))];
    choices.extend(methods.iter().map(|m| Choice::Item(&m.name)));
    let mut at = if key.is_empty() {
        0
    } else if let Some(i) = methods.iter().position(|m| m.match_name == *key) {
        i + 1
    } else {
        choices.push(Choice::Item(key));
        choices.len() - 1
    };
    let before = at;
    dialog::dropdown(ui, "plug_in", &mut at, &choices, 120.);
    if before != at {
        *key = at
            .checked_sub(1)
            .and_then(|i| methods.get(i))
            .map(|m| m.match_name.clone())
            .unwrap_or_default();
    }
}

pub(super) fn selected(key: &str) -> Result<Option<Method>, String> {
    if key.is_empty() {
        return Ok(None);
    }
    point::methods()
        .iter()
        .find(|m| m.match_name == key)
        .cloned()
        .map(Some)
        .ok_or_else(|| "Missing tracker plug-in".into())
}

pub(super) fn saved(
    stage: &bae_model::Stage,
    tracker: &bae_model::PrimPath,
) -> Option<bae_model::Bytes> {
    match super::model::setting(stage, tracker, "tracker_options") {
        Some(bae_model::Value::Bytes(bytes)) if !bytes.is_empty() => Some(bytes),
        _ => None,
    }
}

fn edit(method: Method, data: Option<bae_model::Bytes>) -> Result<bae_model::Bytes, String> {
    let path = bae_aex::runner_exe().ok_or("Missing plug-in runner")?;
    let mut runner = Runner::start_for_user(&path, &method.plugin).map_err(|e| e.to_string())?;
    runner
        .restore_tracker(&method.plugin, method.match_name, data)
        .map_err(|e| e.to_string())?;
    let result = runner.tracker_options();
    runner.close_tracker().map_err(|e| e.to_string())?;
    result.map_err(|e| e.to_string())
}

/// Keep edits local to the outer options dialog until OK.
#[derive(Default)]
pub(super) struct Settings {
    pub data: Option<bae_model::Bytes>,
    pub edited: bool,
    pending: Option<std::thread::JoinHandle<Result<bae_model::Bytes, String>>>,
    error: bool,
}

impl Settings {
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    pub fn draw(&mut self, ui: &mut egui::Ui, key: &mut String) {
        if self.pending.as_ref().is_some_and(|job| job.is_finished()) {
            match self.pending.take().unwrap().join() {
                Ok(Ok(bytes)) => {
                    self.data = Some(bytes);
                    self.edited = true;
                }
                _ => self.error = true,
            }
        }
        let busy = self.busy();
        ui.add_enabled_ui(!busy, |ui| {
            let previous = key.clone();
            choose(ui, key);
            if previous != *key {
                *self = Self::default();
            }
            if let Ok(Some(method)) = selected(key)
                && method.options
                && ui.button(tr("Options...")).clicked()
            {
                let data = self.data.clone();
                let ctx = ui.ctx().clone();
                self.pending = std::thread::Builder::new()
                    .name("tracker-options".into())
                    .spawn(move || {
                        let result = edit(method, data);
                        ctx.request_repaint();
                        result
                    })
                    .ok();
                self.error = !self.busy();
            }
        });
        if self.busy() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    pub fn failed(&self) -> bool {
        self.error
    }
}

pub(super) fn matcher(method: Method, data: Option<bae_model::Bytes>) -> Box<dyn PointMatcher> {
    Box::new(Analysis {
        method,
        data,
        runner: None,
        slots: Vec::new(),
        staging: Vec::new(),
    })
}

struct Analysis {
    method: Method,
    data: Option<bae_model::Bytes>,
    runner: Option<Runner>,
    // A picture can be referenced by several points and again in a later frame.
    slots: Vec<(u64, usize)>,
    staging: Vec<wgpu::Buffer>,
}

fn rectangle([x, y]: [i32; 2], [w, h]: [u32; 2]) -> [f64; 4] {
    let (x, y) = (f64::from(x), f64::from(y));
    let (w, h) = (f64::from(w) * 0.5, f64::from(h) * 0.5);
    [x - w, y - h, x + w, y + h]
}

impl PointMatcher for Analysis {
    fn find(
        &mut self,
        device: &GpuContext,
        image: &Image,
        regions: &[Region<'_>],
        stop: &Arc<AtomicBool>,
    ) -> Result<Vec<[f32; 3]>, String> {
        if self.runner.is_none() {
            let path = bae_aex::runner_exe().ok_or("Missing plug-in runner")?;
            let mut runner =
                Runner::start_for(&path, &self.method.plugin).map_err(|e| e.to_string())?;
            runner
                .restore_tracker(
                    &self.method.plugin,
                    self.method.match_name.clone(),
                    self.data.take(),
                )
                .map_err(|e| e.to_string())?;
            let stop = stop.clone();
            runner.set_wanted(Some(Arc::new(move || !stop.load(Ordering::Relaxed))));
            self.runner = Some(runner);
        }

        let mut pictures = vec![(image.picture_id(), image.texture())];
        for r in regions {
            let id = r.picture.ok_or("Missing tracker reference")?;
            if !pictures.iter().any(|&(number, _)| number == id) {
                pictures.push((id, r.reference));
            }
        }
        // Keep last frame's unique pictures at the same offsets if possible.
        for (index, &(id, _)) in self.slots.iter().take(pictures.len()).enumerate() {
            if let Some(p) = pictures.iter().position(|&(k, _)| k == id) {
                pictures.swap(index, p);
            }
        }
        let index = |id| pictures.iter().position(|&(k, _)| k == id).unwrap();
        let frame = TrackFrame {
            pictures: pictures
                .iter()
                .map(|(_, t)| [t.width(), t.height()])
                .collect(),
            current: index(image.picture_id()),
            points: regions
                .iter()
                .map(|r| TrackPoint {
                    reference: index(r.picture.unwrap()),
                    feature: rectangle(r.center, r.feature),
                    search: rectangle(r.search_center, r.search),
                    enabled: true,
                })
                .collect(),
        };
        let slots = &mut self.slots;
        let staging = &mut self.staging;
        self.runner
            .as_mut()
            .unwrap()
            .track(frame, |memory, ranges, reused| {
                let mut encoder = device.device().create_command_encoder(&Default::default());
                let mut copies = Vec::new();
                for (i, &(id, texture)) in pictures.iter().enumerate() {
                    if reused && slots.get(i) == Some(&(id, ranges[i].start)) {
                        continue;
                    }
                    if texture.format() != wgpu::TextureFormat::Rgba8Unorm {
                        return Err("Tracker requires 8-bit pictures".into());
                    }
                    let copy = TextureReadback::record_reusing(
                        device,
                        &mut encoder,
                        texture,
                        TextureRegion::full(texture),
                        staging.pop(),
                    )
                    .map_err(|e| e.to_string())?;
                    copies.push((i, copy));
                }
                device.queue().submit([encoder.finish()]);
                let pending: Vec<_> = copies
                    .into_iter()
                    .map(|(i, copy)| (i, copy.map()))
                    .collect();
                for (i, copy) in pending {
                    let ready = copy.wait_mapped(device).map_err(|e| e.to_string())?;
                    let row = pictures[i].1.width() as usize * 4;
                    let output = &mut memory[ranges[i].clone()];
                    ready
                        .with_rows(|bytes, stride| {
                            for (src, dst) in
                                bytes.chunks_exact(stride).zip(output.chunks_exact_mut(row))
                            {
                                argb(&src[..row], dst);
                            }
                        })
                        .map_err(|e| e.to_string())?;
                    staging.push(ready.into_buffer());
                }
                slots.clear();
                slots.extend(
                    pictures
                        .iter()
                        .zip(ranges)
                        .map(|(&(id, _), range)| (id, range.start)),
                );
                Ok(())
            })
            .map_err(|e| e.to_string())
    }
}

// The display target is straight RGBA. Convert directly into shared memory.
fn argb(src: &[u8], dst: &mut [u8]) {
    for (&[r, g, b, a], out) in src
        .as_chunks::<4>()
        .0
        .iter()
        .zip(dst.as_chunks_mut::<4>().0)
    {
        let premul = |v: u8| ((u16::from(v) * u16::from(a) + 127) / 255) as u8;
        *out = [a, premul(r), premul(g), premul(b)];
    }
}

#[test]
fn tracker_pixels_are_premultiplied_once() {
    let mut row = [0; 12];
    argb(&[255, 128, 64, 128, 9, 10, 11, 0, 1, 2, 3, 255], &mut row);
    assert_eq!(row, [128, 128, 64, 32, 0, 0, 0, 0, 255, 1, 2, 3]);
}

#[test]
fn an_unavailable_point_tracker_does_not_change_to_the_builtin() {
    assert_eq!(selected("").unwrap(), None);
    assert_eq!(
        selected("missing.test.tracker").unwrap_err(),
        "Missing tracker plug-in"
    );
}
