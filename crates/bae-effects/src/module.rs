//! [`EffectsModule`]: the built-in effects as an app module.
//!
//! Publishes every built-in effect in the app's runtime registries, next to
//! the plugin effects `bae-plugin` puts there (ARCHITECTURE §3, §14: built-ins
//! go through the same registration path as third-party effects):
//!
//! * `Registry<bae_model::EffectDef>`: parameter definitions (UI, agents, AE
//!   import), id = [`registry_id`] of the AE matchName;
//! * `Registry<dyn bae_render::Effect>`: implementations (renderers), same id;
//! * `Registry<EffectInfo>`: catalog entries (Chinese names, category,
//!   keywords) for the Effect menu and the Effects & Presets panel.
//!
//! They are the process-wide ones too ([`crate::registries`]): reading and writing AE projects
//! and expressions find an effect's parameters there, with or without a window.
//!
//! Renderers sync their [`bae_render::EffectLibrary`] from the registry
//! ([`bae_render::EffectLibrary::sync`]), so effects loaded later (plugins)
//! reach open viewers without a restart.

use std::sync::Arc;

use bae_app::{AppBuilder, AppModule};
use bae_model::EffectDef;
use bae_render::Effect;
use bae_render::effect::{
    BCC_MEDIAN_ID, BCC_RAYS_TEXTURED_ID, BCC_UNSHARP_ID, DEEP_GLOW_ID, FILM_GLOW_ID,
    FRAME_INTERPOLATOR_ID, GLOW_DARKS_ID, LONG_SHADOW_ID, MAGIC_SHARP_ID, registry_id,
};

use crate::catalog::EffectInfo;
use crate::registries::{self, EffectRegistries};

/// App module of the built-in effects.
#[derive(Debug, Default)]
pub struct EffectsModule;

/// Compiles the built-in effects' pipelines during the app's warm-up, before
/// the first effect is applied: RGBA16F (the default working format), then
/// RGBA32F where the GPU supports 32 bpc. Anything the UI needs earlier is
/// compiled on demand in the background (`gpu::Runtime::kernel`).
#[cfg(not(windows))]
struct WarmUp;

#[cfg(not(windows))]
impl bae_gpu::WarmUp for WarmUp {
    fn name(&self) -> &str {
        "effects"
    }

    fn priority(&self) -> u8 {
        20
    }

    fn waits(&self) -> bool {
        true
    }

    fn run(&self, gpu: &Arc<bae_gpu::GpuContext>) -> Result<(), String> {
        crate::prewarm(gpu, bae_render::WorkFormat::Rgba16Float.texture_format())
            .map_err(|e| e.to_string())?;
        // 32 bpc projects work in RGBA32F when the GPU can filter and blend
        // it (`Renderer::work_format` falls back to RGBA16F otherwise).
        let float32 = bae_gpu::wgpu::Features::FLOAT32_FILTERABLE
            | bae_gpu::wgpu::Features::FLOAT32_BLENDABLE;
        if gpu.device().features().contains(float32) {
            crate::prewarm(gpu, bae_render::WorkFormat::Rgba32Float.texture_format())
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

impl AppModule for EffectsModule {
    fn name(&self) -> &str {
        "bae-effects"
    }

    fn build(&self, app: &mut AppBuilder) {
        let owner = app.current_owner();
        let defs = app.registry::<EffectDef>();
        let effects = app.registry::<dyn Effect>();
        let infos = app.registry::<EffectInfo>();
        defs.batch(|tx| {
            for b in crate::builtins() {
                if let Err(e) = tx.register(
                    owner.clone(),
                    registry_id(&b.info.match_name),
                    b.registered_def(),
                ) {
                    tracing::warn!("effect definition not registered: {e}");
                }
            }
        });
        effects.batch(|tx| {
            if let Err(e) = tx.register_arc(
                owner.clone(),
                FRAME_INTERPOLATOR_ID,
                crate::effects::temporal::interpolator(),
            ) {
                tracing::warn!("frame interpolator not registered: {e}");
            }
            // What stands in for a plug-in's effect where that is installed (`bae-aex`).
            let glow = Arc::new(crate::effects::deep_glow::DeepGlow::default());
            if let Err(e) = tx.register_arc(owner.clone(), DEEP_GLOW_ID, glow) {
                tracing::warn!("Deep Glow is not registered: {e}");
            }
            let shadow = Arc::new(crate::effects::long_shadow::LongShadow::default());
            if let Err(e) = tx.register_arc(owner.clone(), LONG_SHADOW_ID, shadow) {
                tracing::warn!("Long Shadow is not registered: {e}");
            }
            let magic_sharp = Arc::new(crate::effects::magic_sharp::MagicSharp::default());
            if let Err(e) = tx.register_arc(owner.clone(), MAGIC_SHARP_ID, magic_sharp) {
                tracing::warn!("Magic Sharp is not registered: {e}");
            }
            let bcc_median = Arc::new(crate::effects::bcc_median::BccMedian::default());
            if let Err(e) = tx.register_arc(owner.clone(), BCC_MEDIAN_ID, bcc_median) {
                tracing::warn!("BCC Median is not registered: {e}");
            }
            let bcc_rays = Arc::new(crate::effects::bcc_rays::BccRaysTextured::default());
            if let Err(e) = tx.register_arc(owner.clone(), BCC_RAYS_TEXTURED_ID, bcc_rays) {
                tracing::warn!("BCC Rays Textured is not registered: {e}");
            }
            let glow_darks = Arc::new(crate::effects::glow_darks::GlowDarks::default());
            if let Err(e) = tx.register_arc(owner.clone(), GLOW_DARKS_ID, glow_darks) {
                tracing::warn!("BCC+ Glow Darks is not registered: {e}");
            }
            let film_glow = Arc::new(crate::effects::film_glow::FilmGlow::default());
            if let Err(e) = tx.register_arc(owner.clone(), FILM_GLOW_ID, film_glow) {
                tracing::warn!("BCC+ Film Glow is not registered: {e}");
            }
            let bcc_unsharp = Arc::new(crate::effects::bcc_unsharp::BccUnsharpMask::default());
            if let Err(e) = tx.register_arc(owner.clone(), BCC_UNSHARP_ID, bcc_unsharp) {
                tracing::warn!("BCC Unsharp Mask is not registered: {e}");
            }
            for b in crate::builtins() {
                if let Err(e) =
                    tx.register_arc(owner.clone(), registry_id(&b.info.match_name), b.effect())
                {
                    tracing::warn!("effect not registered: {e}");
                }
            }
        });
        #[cfg(not(windows))]
        if let Err(e) = app.register_arc::<dyn bae_gpu::WarmUp>("bae.effects", Arc::new(WarmUp)) {
            tracing::warn!("effects warm-up not registered: {e}");
        }
        infos.batch(|tx| {
            for b in crate::builtins() {
                let info: Arc<EffectInfo> = Arc::new(b.info.clone());
                if let Err(e) =
                    tx.register_arc(owner.clone(), registry_id(&b.info.match_name), info)
                {
                    tracing::warn!("effect catalog entry not registered: {e}");
                }
            }
        });
        // For who asks by name: panels, AE projects, expressions.
        let registries = EffectRegistries { defs, infos };
        registries::publish_first(registries.clone());
        app.insert_resource(registries);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registers_every_builtin() {
        let mut app = bae_app::AppBuilder::new();
        app.add_module(EffectsModule);
        let app = app.build();
        let n = crate::builtins().len();
        assert!(n >= 11);
        let defs = app.get_registry::<EffectDef>().expect("defs");
        let effects = app.get_registry::<dyn Effect>().expect("effects");
        let infos = app.get_registry::<EffectInfo>().expect("infos");
        assert_eq!(defs.len(), n);
        // (And the interpolator, and what stands in for Deep Glow, Long Shadow, Magic Sharp, BCC Median, BCC Rays Textured, Glow Darks, Film Glow and BCC Unsharp Mask.)
        assert_eq!(effects.len(), n + 9);
        assert_eq!(infos.len(), n);
        let mut library = bae_render::EffectLibrary::new();
        assert!(library.sync(&effects));
        assert!(!library.sync(&effects));
        assert!(library.frame_interpolator().is_some());
        assert_eq!(library.len(), n + 8);
        assert!(library.get("ADBE Gaussian Blur 2").is_some());
        for b in crate::builtins() {
            let name = b.info.match_name.as_str();
            let id = registry_id(name);
            assert_eq!(defs.get(&id).expect("def").match_name, name);
            assert_eq!(effects.get(&id).expect("effect").def().match_name, name);
        }
    }
}
