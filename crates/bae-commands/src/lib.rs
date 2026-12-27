//! BAE's commands that need no window: `export-json`, `pack` and `mcp`, and the projects
//! they open. Both of BAE's programs have them, the one with windows and the one for agents.
//!
//! Apart from `bae-model` and `bae-agent`, which must not depend on `bae-platform` (where the
//! command line is).

pub mod agent_render;
pub mod endpoint;
pub mod mcp_cli;
pub mod model_cli;
pub mod pack_cli;
pub mod windowless;
mod zh;

pub use mcp_cli::McpCliModule;
pub use model_cli::ModelCliModule;
pub use pack_cli::PackCliModule;

use std::sync::Arc;

use bae_app::{AppBuilder, AppModule};
use bae_render::SourceProvider;
use bae_text::render::TextProvider;

/// Adds what BAE is with and without a window: the commands, the compositor, the effects, the
/// project commands, plug-ins, and the layers other crates draw (shapes, text, vector footage).
pub fn add_engine(builder: &mut AppBuilder) -> Arc<TextProvider> {
    builder
        .add_module(bae_platform::PlatformModule)
        .add_module(bae_gpu::GpuModule)
        .add_module(ModelCliModule)
        .add_module(McpCliModule)
        .add_module(PackCliModule)
        .add_module(bae_render::RenderModule)
        // Built-in effects in the effect registries renderers and the UI read.
        .add_module(bae_effects::EffectsModule)
        // Motion commands (comp.create, layer.create, key.ease …) for menus and agents.
        .add_module(bae_motion::MotionModule)
        // `bae plugin check|list`; plugin effects in the app registries.
        .add_module(bae_plugin::PluginModule);
    let text = TextProvider::shared();
    // Expressions' `sourceRectAtTime` measures text and shapes with it.
    text.measure_expressions();
    let sources: [(&str, Arc<dyn SourceProvider>); 4] = [
        (
            bae_vector::SHAPE_PROVIDER,
            Arc::new(bae_vector::render::ShapeProvider::new()),
        ),
        (
            bae_render::VECTOR_FOOTAGE_PROVIDER,
            Arc::new(bae_interop_ai::render::VectorFootageProvider::new()),
        ),
        (bae_text::TEXT_PROVIDER, text.clone()),
        // AE's colour bars, with the item's name, for footage that cannot be shown.
        (
            bae_render::PLACEHOLDER_PROVIDER,
            bae_text::render::PlaceholderProvider::shared(),
        ),
    ];
    for (id, source) in sources {
        if let Err(error) = builder.register_arc::<dyn SourceProvider>(id, source) {
            tracing::warn!("layer source {id} not registered: {error}");
        }
    }
    text
}

/// What a program without a window has in the interface's place: its scripts, their view of
/// what is open and selected, and the render queue they fill.
pub struct WindowlessModule;

impl AppModule for WindowlessModule {
    fn name(&self) -> &str {
        "bae-windowless"
    }

    fn build(&self, app: &mut AppBuilder) {
        app.add_module(bae_motion::MotionModule)
            .add_module(bae_script::ScriptModule);
        bae_i18n::register(bae_catalog::menu_zh());
        bae_i18n::register(bae_render::ZH);
        bae_host::register_words();
        register_words();
        app.insert_resource::<Arc<dyn bae_script::ScriptView>>(Arc::new(
            bae_host::view::View::default(),
        ));
        app.insert_resource(bae_script::ScriptWindows::default());
        app.insert_resource(bae_host::render_queue::SharedRenderQueue::default());
        bae_host::render_queue::templates::register(app);
        bae_host::script_services::install(app);
    }
}

/// Puts the Chinese of what this crate says into the table.
pub fn register_words() {
    bae_i18n::register(zh::ZH);
}
