use super::*;
use bae_aex_host::{binary, testing};
use bae_plugin::AppEffectRegistries;

fn registry() -> AppEffectRegistries {
    AppEffectRegistries {
        definitions: Arc::new(bae_app::Registry::default()),
        effects: Arc::new(bae_app::Registry::default()),
    }
}

fn installed(path: PathBuf, name: &str, version: u32) -> Installed {
    testing::effect_bundle(&path, name, name, version);
    let descriptor = binary::read_plugin(&path).unwrap().effects.remove(0);
    Installed {
        path,
        descriptor,
        effect: 0,
        in_ae: false,
    }
}

#[test]
fn detects_changes_inside_bundles_without_touching_the_bundle_root() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Demo.plugin");
    testing::effect_bundle(&path, "Demo", "Demo", 1);
    let root = stamp(&path);
    let mut files = Files::default();
    for file in [
        "Contents/MacOS/Demo",
        "Contents/Resources/Demo.rsrc",
        "Contents/Info.plist",
    ] {
        files.stamps.insert(path.clone(), Watch::read(&path));
        assert!(!files.changed());
        std::fs::write(path.join(file), "new contents").unwrap();
        assert_eq!(stamp(&path), root);
        assert!(files.changed());
    }
}

#[test]
fn a_similar_folder_or_category_does_not_make_a_suite() {
    let dir = tempfile::tempdir().unwrap();
    for (folder, category) in [
        ("NotSapphire", "Sapphire Render"),
        ("Sapphire", "SapphireLike"),
    ] {
        let path = dir.path().join(folder).join("A.plugin");
        let mut item = installed(path, "S_Example", 1);
        item.descriptor.category = category.into();
        assert_eq!(identify(&item).1, None);
    }
}

#[test]
fn additions_do_not_consult_the_idle_probe_but_removal_does() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let temp = tempfile::tempdir().unwrap();
    let known = Known::default();
    let index = known.products.clone();
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    assert!(
        index
            .busy
            .set(Box::new(move || count.fetch_add(1, Ordering::SeqCst) == 0))
            .is_ok()
    );
    let old = installed(temp.path().join("old.plugin"), "Old", 1);
    let new = installed(temp.path().join("new.plugin"), "New", 1);
    known
        .effects
        .lock()
        .insert("Old".into(), known.source(&old));
    let registries = registry();
    assert_eq!(known.drop_missing(&registries, &[old, new]), 0);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(known.drop_missing(&registries, &[]), 1);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

fn info(name: &str) -> bae_aex_host::ipc::EffectInfo {
    bae_aex_host::ipc::EffectInfo {
        version: None,
        match_name: name.into(),
        name: name.into(),
        category: "Test".into(),
        caps: Default::default(),
        params: Vec::new(),
        options_button: None,
        idle: false,
        commands: Vec::new(),
    }
}

#[test]
fn upgrade_reuses_all_legacy_descriptions_then_detects_inner_changes() {
    use super::super::{CacheFile, Describe, register_known};
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let cache = dir.join("plugins.json");
    let dirs = bae_platform::AppDirs::under_root(dir.join("app"));
    let items = (0..64)
        .map(|k| {
            let name = format!("Example{k}");
            installed(dir.join(format!("{name}.plugin")), &name, 1)
        })
        .collect::<Vec<_>>();
    let scan = |known: &Known, describe: Describe| {
        let (_pending, registering) = bae_app::PendingRegistrations::start();
        let (done, _) = register_known(
            &registry(),
            &bae_plugin::Notices::default(),
            &dir.join("runner"),
            &CacheFile::new(cache.clone()),
            items.clone().into(),
            registering,
            describe,
            known,
            false,
        );
        assert_eq!(done.effects, items.len());
    };
    let describe: Describe =
        Box::new(|path, _| Ok(vec![Ok(info(path.file_stem().unwrap().to_str().unwrap()))]));
    // The old format uses only the root directory for every cache entry.
    scan(&Known::default(), describe);
    let load = || {
        let mut known = Known::default();
        known.products.attach(Discoveries::new(&dirs), &dirs);
        for item in &items {
            known
                .products
                .files
                .lock()
                .stamps
                .insert(item.path.clone(), Watch::read(&item.path));
        }
        known
    };
    let known = load();
    scan(
        &known,
        Box::new(|_, _| panic!("the upgrade started a runner")),
    );
    let persisted: super::super::Cache =
        serde_json::from_slice(&std::fs::read(&cache).unwrap()).unwrap();
    for item in &items {
        assert_eq!(
            persisted.files[&item.path].stamp,
            known.products.stamp(&item.path)
        );
        assert_ne!(persisted.files[&item.path].stamp, stamp(&item.path));
    }
    std::fs::write(items[0].path.join("Contents/MacOS/Example0"), "new").unwrap();
    let path = items[0].path.clone();
    scan(
        &load(),
        Box::new(move |changed, _| {
            assert_eq!(changed, path);
            Ok(vec![Ok(info("Example0"))])
        }),
    );
}
