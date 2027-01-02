//! The per-tracker selection is saved in tracker.configure.
use bae_aex::stay::point::{self, Method, Runner, TrackFrame, TrackPoint};
use bae_gpu::{
    GpuContext,
    transfer::{TextureReadback, TextureRegion},
    wgpu,
};
use bae_track::worker::{Image, PointMatcher, PointRegion};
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

impl PointMatcher for Analysis {
    fn find(
        &mut self,
        device: &GpuContext,
        image: &Image,
        regions: &[PointRegion<'_>],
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

        let mut pictures = vec![(image.picture_id(), image)];
        for r in regions {
            let id = r.reference.picture_id();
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
                .map(|(_, t)| [t.texture().width(), t.texture().height()])
                .collect(),
            current: index(image.picture_id()),
            points: regions
                .iter()
                .map(|r| TrackPoint {
                    reference: index(r.reference.picture_id()),
                    feature: r.feature,
                    patch_offset: r.patch_offset,
                    search: r.search,
                    enabled: r.enabled,
                })
                .collect(),
        };
        let slots = &mut self.slots;
        let staging = &mut self.staging;
        self.runner
            .as_mut()
            .unwrap()
            .track_pictures(frame, |memory, ranges, reused| {
                let mut encoder = device.device().create_command_encoder(&Default::default());
                let mut copies = Vec::new();
                for (i, &(id, picture)) in pictures.iter().enumerate() {
                    let texture = picture.texture();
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
                let mut fresh = Vec::with_capacity(pending.len());
                for (i, copy) in pending {
                    let ready = copy.wait_mapped(device).map_err(|e| e.to_string())?;
                    let picture = pictures[i].1;
                    let row = picture.texture().width() as usize * 4;
                    let output = &mut memory[ranges[i].clone()];
                    ready
                        .with_rows(|bytes, stride| {
                            for (line, dst) in output.chunks_exact_mut(row).enumerate() {
                                dst.copy_from_slice(&bytes[line * stride..][..row]);
                            }
                        })
                        .map_err(|e| e.to_string())?;
                    fresh.push((i, picture.field()));
                    staging.push(ready.into_buffer());
                }
                slots.clear();
                slots.extend(
                    pictures
                        .iter()
                        .zip(ranges)
                        .map(|(&(id, _), range)| (id, range.start)),
                );
                Ok(fresh)
            })
            .map_err(|e| e.to_string())
    }
}

#[test]
fn an_unavailable_point_tracker_does_not_change_to_the_builtin() {
    assert_eq!(selected("").unwrap(), None);
    assert_eq!(
        selected("missing.test.tracker").unwrap_err(),
        "Missing tracker plug-in"
    );
}
