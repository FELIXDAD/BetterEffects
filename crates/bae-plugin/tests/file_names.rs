//! Language changes while a plug-in stays loaded. The language is process-wide.

use std::path::Path;

use bae_app::AppBuilder;
use bae_i18n::{Lang, set_lang};
use bae_plugin::host::Scope;
use bae_plugin::{DirSource, PluginModule, PluginRuntime};

#[test]
fn file_names_follow_the_language_without_reloading() {
    let mut builder = AppBuilder::new();
    builder
        .add_module(bae_platform::PlatformModule)
        .add_module(PluginModule);
    let app = builder.build();
    let runtime = app.resource::<PluginRuntime>().unwrap();
    let sample =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/plugins/samples/soft-start");
    runtime.load(&DirSource::new(sample), Scope::User).unwrap();
    for (lang, name) in [
        (Lang::En, "Soft Start"),
        (Lang::Zh, "柔和出现"),
        (Lang::En, "Soft Start"),
    ] {
        set_lang(lang);
        assert_eq!(runtime.presets()[0].name, name);
    }
}
