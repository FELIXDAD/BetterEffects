//! What BAE's programs do with projects, with and without a window: reading and saving them,
//! BAE's own and After Effects', and saying in the user's words what went wrong.

pub mod aep;
pub mod copies;
mod drawings;
pub mod file_error;
pub mod files;
pub mod import;
pub mod xmp;
mod zh;

/// Puts the Chinese of what this crate says into the table.
pub fn register_words() {
    bae_i18n::register(zh::ZH);
    bae_i18n::register(drawings::ZH);
}
