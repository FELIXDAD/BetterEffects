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

/// What a program without a window has in the interface's place: its scripts, their view of
/// what is open and selected, the render queue they fill, and the commands.
pub struct WindowlessModule;

impl AppModule for WindowlessModule {
    fn name(&self) -> &str {
        "bae-windowless"
    }

    fn build(&self, app: &mut AppBuilder) {
        app.add_module(bae_motion::MotionModule)
            .add_module(bae_script::ScriptModule)
            .add_module(ModelCliModule)
            .add_module(McpCliModule)
            .add_module(PackCliModule);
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
