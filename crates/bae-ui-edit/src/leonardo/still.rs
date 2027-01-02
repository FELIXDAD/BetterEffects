//! Copy the actual program texture once. The UI, wipe and overlays are never
//! captured. No CPU readback or filesystem access is needed for comparison.
use bae_gpu::{
    GpuContext,
    viewport::{ViewportTextureId, ViewportTextureRegistry},
    wgpu,
};
use bae_ui::PanelContext;
use std::sync::Arc;

pub(super) struct Still {
    registry: Arc<ViewportTextureRegistry>,
    id: ViewportTextureId,
    pub size: egui::Vec2,
}

impl Still {
    pub fn grab(ui: &egui::Ui, cx: &PanelContext<'_>) -> Option<Self> {
        let gpu = cx.resources.get::<Arc<GpuContext>>()?;
        let registry = cx.resources.get::<Arc<ViewportTextureRegistry>>()?.clone();
        let (source, _) = ui
            .ctx()
            .data(|d| d.get_temp::<(wgpu::Texture, u64)>(egui::Id::new("grade.scope")))?;
        if !source.usage().contains(wgpu::TextureUsages::COPY_SRC) {
            return None;
        }
        let size = source.size();
        let format = source.format();
        let still = gpu.device().create_texture(&wgpu::TextureDescriptor {
            label: Some("grade.reference"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let mut encoder = gpu.device().create_command_encoder(&Default::default());
        encoder.copy_texture_to_texture(source.as_image_copy(), still.as_image_copy(), size);
        gpu.queue().submit([encoder.finish()]);
        let shot = Self {
            id: registry.create("grade.still"),
            registry,
            size: egui::vec2(size.width as f32, size.height as f32),
        };
        shot.registry
            .publish_view(
                shot.id,
                still.create_view(&Default::default()),
                [size.width, size.height],
                format,
                wgpu::FilterMode::Linear,
            )
            .ok()?;
        Some(shot)
    }

    pub fn texture(&self) -> Option<egui::TextureId> {
        self.registry
            .display_handle(self.id)
            .map(egui::TextureId::User)
    }
}

impl Drop for Still {
    fn drop(&mut self) {
        self.registry.remove(self.id);
    }
}
