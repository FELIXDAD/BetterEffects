/// Test fixture shared by the synthetic and installed plug-in tests.
pub fn inventory_for_test(
    file: &Path,
    input: Vec<Result<EffectInfo, String>>,
    cache: PathBuf,
) -> Vec<(String, bool, String)> {
    let found = bae_aex_host::scan::scan_if(&[file.parent().unwrap().to_owned()], |p| p == file);
    let mut builder = bae_app::AppBuilder::new();
    builder.add_module(bae_effects::EffectsModule);
    let mut app = builder.build();
    let registries = AppEffectRegistries {
        definitions: app.registry(),
        effects: app.registry(),
    };
    let (_pending, registering) = bae_app::PendingRegistrations::start();
    let (done, _) = register_known(
        &registries,
        &Notices::default(),
        &std::env::current_exe().unwrap(),
        &CacheFile::new(cache),
        found,
        registering,
        Box::new(move |_, _| Ok(input.clone())),
        &Known::default(),
        false,
    );
    assert!(done.problems.is_empty(), "{:?}", done.problems);
    crate::effect::dialog::all()
        .into_iter()
        .map(|effect| {
            let version = effect
                .def
                .plugin
                .as_ref()
                .map(|p| p.version.clone())
                .unwrap_or_default();
            (
                effect.def.match_name.clone(),
                effect.ours.is_some(),
                version,
            )
        })
        .collect()
}
