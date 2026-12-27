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

/// Puts the Chinese of what this crate says into the table.
pub fn register_words() {
    bae_i18n::register(zh::ZH);
}
