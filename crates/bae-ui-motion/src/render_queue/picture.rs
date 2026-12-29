//! Per-item picture selection. Resolve against the render snapshot, never the
//! current panel selection, and never fall back to a full frame on a missing layer.
use super::*;
use bae_motion::query::{comp_layers, display_name_of};
use std::collections::BTreeSet;

/// Empty means the entire composition. Keep the IDs across renames and reordering.
#[derive(Clone, Debug, Default)]
pub(super) struct Scope(BTreeSet<i64>);

impl Scope {
    pub(super) fn resolve(
        &self,
        stage: &Stage,
        comp: &PrimPath,
        replaces_source: bool,
    ) -> Result<Vec<PrimPath>, RenderError> {
        if self.0.is_empty() {
            return Ok(Vec::new());
        }
        if replaces_source {
            return Err(RenderError::Other(
                tr("Choose the entire composition to replace footage or set a proxy.").into(),
            ));
        }
        let mut missing = self.0.clone();
        let mut paths = Vec::new();
        for path in comp_layers(stage, comp) {
            let id = stage.persistent_id(&path);
            if self.0.contains(&id) {
                if !missing.remove(&id) {
                    return Err(missing_layer());
                }
                paths.push(path);
            }
        }
        if !missing.is_empty() {
            return Err(missing_layer());
        }
        Ok(paths)
    }

    pub(super) fn menu(
        &mut self,
        ui: &mut egui::Ui,
        stage: &Stage,
        comp: &PrimPath,
        selection: &[PrimPath],
        name: &str,
    ) {
        let title = if self.0.is_empty() {
            tr("Entire Composition").to_owned()
        } else {
            tr("Layers: {n}").replace("{n}", &self.0.len().to_string())
        };
        let button =
            ui.button(format!("{title} ▾"))
                .labeled_value(egui::WidgetType::ComboBox, name, &title);
        egui::Popup::menu(&button)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_min_width(210.0);
                if ui
                    .radio(self.0.is_empty(), tr("Entire Composition"))
                    .clicked()
                {
                    self.0.clear();
                    ui.close();
                }
                let layers = comp_layers(stage, comp);
                let selected: BTreeSet<_> = selection
                    .iter()
                    .filter(|path| layers.contains(path))
                    .map(|path| stage.persistent_id(path))
                    .collect();
                if ui
                    .add_enabled(
                        !selected.is_empty(),
                        egui::Button::new(tr("Use Timeline Selection")),
                    )
                    .clicked()
                {
                    self.0 = selected;
                    ui.close();
                }
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height(280.0)
                    .show(ui, |ui| {
                        for (i, path) in layers.iter().enumerate() {
                            let id = stage.persistent_id(path);
                            let mut checked = self.0.contains(&id);
                            let label = format!("{}  {}", i + 1, display_name_of(stage, path));
                            // Only the explicit full-composition choice can clear the last layer.
                            if ui
                                .add_enabled(
                                    !checked || self.0.len() > 1,
                                    egui::Checkbox::new(&mut checked, label),
                                )
                                .changed()
                            {
                                if checked {
                                    self.0.insert(id);
                                } else {
                                    self.0.remove(&id);
                                }
                            }
                        }
                    });
                ui.separator();
                ui.weak(tr(
                    "Layer switches still apply. Audio follows the output module.",
                ));
            });
    }
}

fn missing_layer() -> RenderError {
    RenderError::Other(tr("A selected layer is missing. Choose the layers again.").into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bae_model::Value;
    use bae_render::fixture::{SceneBuilder, rect_path};

    #[test]
    fn missing_layers_and_partial_replacements_fail_before_writing() {
        let mut scene = SceneBuilder::new();
        let comp = scene
            .comp("main", 40, 20, FrameRate::FPS_30, Time::ONE_SECOND)
            .unwrap();
        let other = scene
            .comp("other", 40, 20, FrameRate::FPS_30, Time::ONE_SECOND)
            .unwrap();
        let layer = scene
            .solid_layer(&comp, "red", [1.; 4], [10, 10], [0.; 2])
            .unwrap();
        let stage = scene.into_stage();
        let scope = Scope([stage.persistent_id(&layer)].into());
        assert_eq!(scope.resolve(&stage, &comp, false).unwrap(), [layer]);
        assert!(scope.resolve(&stage, &other, false).is_err());
        assert!(scope.resolve(&stage, &comp, true).is_err());
        assert!(
            Scope::default()
                .resolve(&stage, &comp, true)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn one_batch_renders_masked_layers_then_the_whole_comp() {
        let Some(gpu) = bae_gpu::testing::shared_context() else {
            return;
        };
        let mut scene = SceneBuilder::new();
        let comp = scene
            .comp("main", 40, 20, FrameRate::FPS_30, Time::ONE_SECOND)
            .unwrap();
        let red = scene
            .solid_layer(&comp, "red", [1., 0., 0., 1.], [10, 10], [0.; 2])
            .unwrap();
        scene
            .mask(&red, "left", rect_path(0., 0., 5., 10.), "add")
            .unwrap();
        let green = scene
            .solid_layer(&comp, "green", [0., 1., 0., 1.], [10, 10], [20., 0.])
            .unwrap();
        scene
            .set(&green, "transform:opacity", Value::Float(50.))
            .unwrap();
        scene
            .solid_layer(&comp, "blue", [0., 0., 1., 1.], [40, 20], [0.; 2])
            .unwrap();
        let stage = scene.into_stage();
        let revision = stage.revision();
        let info = bae_motion::query::comp_info(&stage, &comp).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let queue = SharedRenderQueue::default();
        let frames = [vec![red.clone()], vec![red, green], vec![]];
        let file = |i: usize| dir.path().join(format!("scope{i}.png"));
        {
            let mut q = queue.lock();
            for (i, paths) in frames.iter().enumerate() {
                let id = q.add_with_format(&info, dir.path(), ExportFormat::Png);
                let item = q.item_mut(id).unwrap();
                item.picture = Scope(paths.iter().map(|p| stage.persistent_id(p)).collect());
                item.outputs[0].output = file(i).to_string_lossy().into_owned();
                item.outputs[0].channels = Channels::RgbAlpha;
                (item.start, item.end) = (0, 0);
            }
            assert!(q.begin());
        }
        run_worker(
            &queue,
            &crate::preview_snapshot::PreviewSnapshot::take(&stage),
            gpu,
            &[],
            None,
            AnimEvaluator::new(None),
            None,
        );
        for item in queue.lock().items() {
            assert!(
                matches!(item.status, ItemStatus::Done { .. }),
                "{:?}",
                item.status
            );
        }
        assert_eq!(revision, stage.revision());
        let alpha = |i| {
            let (_, _, pixels) = bae_render::png_out::read_rgba8(&file(i)).unwrap();
            [2, 8, 24, 35].map(|x| pixels[4 * (40 * 4 + x) + 3])
        };
        assert_eq!(alpha(0), [255, 0, 0, 0]);
        assert!(matches!(alpha(1), [255, 0, 127..=128, 0]));
        assert_eq!(alpha(2), [255; 4]);
    }
}
