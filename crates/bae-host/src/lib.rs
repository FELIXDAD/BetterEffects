//! What BAE's programs do with projects, with and without a window: reading and saving them,
//! BAE's own and After Effects', and saying in the user's words what went wrong.

mod ae_prefs;
pub mod ae_report;
pub mod aep;
pub mod copies;
mod drawings;
pub mod effect_names;
pub mod file_error;
pub mod files;
pub mod import;
pub mod installed_effects;
pub mod language;
pub mod prefs;
pub mod render_queue;
pub mod script_services;
pub mod snapshot;
pub mod view;
pub mod xmp;
mod zh;

/// Puts the Chinese of what this crate says into the table.
pub fn register_words() {
    bae_i18n::register(zh::ZH);
    bae_i18n::register(ae_report::ZH);
    bae_i18n::register(drawings::ZH);
    bae_i18n::register(render_queue::zh::ZH);
}
