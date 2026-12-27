//! Which language the user's texts are in when a program starts.

use bae_i18n::Lang;

/// Environment variable forcing the language: `zh` or `en`.
pub const LANG_ENV: &str = "BAE_LANG";

/// Picks the system language: `BAE_LANG`, then `LC_ALL` / `LC_MESSAGES` / `LANG`, then the
/// system's preferred language (an app opened from Finder or the Start menu has no locale
/// variables).
pub fn init_from_env() {
    let locale = [LANG_ENV, "LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty()))
        .or_else(bae_platform::locale::preferred)
        .unwrap_or_default();
    let lang = Lang::from_locale(&locale);
    bae_i18n::set_system_lang(lang);
    set(lang);
}

/// Switches to the language Preferences > Appearance > Language picks
/// (`system`, `zh-CN`, `en`); the UI follows on the next frame.
pub fn apply_setting(value: &str) {
    set(bae_i18n::lang_for_setting(value));
}

fn set(lang: Lang) {
    bae_i18n::set_lang(lang);
    // New folders, comps, layers and shape contents are named in it (AE).
    bae_motion::names::set_chinese(lang == Lang::Zh);
}
