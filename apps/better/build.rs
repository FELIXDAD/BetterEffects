//! The preview uses the same artwork as BetterEffects on both platforms.
//! bae.res contains icon group 1 compiled from the matching bae.ico.
#[path = "../windows_resources.rs"]
mod windows_resources;

fn main() {
    windows_resources::link("bae", "BetterEffects");
}
