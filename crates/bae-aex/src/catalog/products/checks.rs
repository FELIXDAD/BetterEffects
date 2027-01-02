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
    assert_eq!(known.drop_missing(&registries, &[old, new], &[]), 0);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(known.drop_missing(&registries, &[], &[]), 1);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

fn info(name: &str) -> bae_aex_host::ipc::EffectInfo {
    bae_aex_host::ipc::EffectInfo {
        native: None,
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

fn suite(dir: &Path) -> (Index, Vec<Installed>) {
    let dirs = bae_platform::AppDirs::under_root(dir.join("app"));
    let mut index = Index::default();
    index.attach(Discoveries::new(&dirs), &dirs);
    let items = ["S_First", "S_Second"]
        .map(|name| {
            let path = dir.join("Sapphire").join(format!("{name}.plugin"));
            let mut item = installed(path.clone(), name, 1);
            item.descriptor.category = "Sapphire Render".into();
            index
                .files
                .lock()
                .stamps
                .insert(path.clone(), Watch::read(&path));
            item
        })
        .to_vec();
    index.keep(&items, &[], &registry());
    (index, items)
}

#[test]
fn suite_installer_must_be_quiet_and_no_member_can_go_backwards() {
    use std::time::Instant;
    let root = tempfile::tempdir().unwrap();
    let (index, mut items) = suite(root.path());
    let mut files = index.files.lock();
    let start = Instant::now();
    let at = |s| start + Duration::from_secs(s);
    let id = "suite:Sapphire";
    let view = bae_platform::discovered::Products::default();
    let change = |files: &mut Files, item: &Installed, t| {
        let changed = BTreeSet::from([item.path.clone()]);
        assert!(!files.observe(&changed, &vec![item.clone()].into(), &view, at(t)));
    };
    items[0].descriptor.version.major = 3;
    change(&mut files, &items[0], 0);
    items[1].descriptor.version.major = 0;
    change(&mut files, &items[1], 6);
    files.settle(at(10));
    assert!(files.pending.is_empty() && files.broken.is_empty());
    files.settle(at(16));
    assert!(files.pending.is_empty() && files.broken.is_empty());
    items[1].descriptor.version.major = 2;
    change(&mut files, &items[1], 20);
    files.settle(at(29));
    assert!(files.pending.is_empty());
    files.settle(at(30));
    assert_eq!(files.pending.len(), 1);
    assert_eq!(files.pending[id], "3.0");
    let changed = BTreeSet::from([items[0].path.clone()]);
    assert!(!files.observe(&changed, &Found::default(), &view, at(31)));
    assert!(files.pending.is_empty() && files.broken.is_empty());
    files.settle(at(41));
    assert!(files.broken[id].contains("New version could not be opened"));
    assert_eq!(files.rows[id].version, "1.0");
}

#[test]
fn adding_and_removing_suite_files_restarts_the_same_quiet_period() {
    use std::time::Instant;
    let root = tempfile::tempdir().unwrap();
    let (index, mut items) = suite(root.path());
    let mut files = index.files.lock();
    let view = bae_platform::discovered::Products::default();
    let start = Instant::now();
    let at = |s| start + Duration::from_secs(s);
    let id = "suite:Sapphire";
    items[0].descriptor.version.major = 2;
    let one = |item: &Installed| BTreeSet::from([item.path.clone()]);
    let mut third = installed(root.path().join("Sapphire/S_Third.plugin"), "S_Third", 7);
    third.descriptor.category = "Sapphire Render".into();
    files.observe(
        &one(&items[0]),
        &vec![items[0].clone()].into(),
        &view,
        at(0),
    );
    files
        .stamps
        .insert(third.path.clone(), Watch::read(&third.path));
    assert!(!files.observe(&one(&third), &vec![third.clone()].into(), &view, at(5)));
    files.stamps.remove(&items[1].path);
    files.observe(&one(&items[1]), &Found::default(), &view, at(12));
    files.settle(at(21));
    assert!(files.pending.is_empty());
    files.settle(at(22));
    assert_eq!(files.pending[id], "2.0");
    let gone = BTreeSet::from([items[0].path.clone(), third.path]);
    files.stamps.clear();
    files.observe(&gone, &Found::default(), &view, at(23));
    assert!(files.settle(at(32)).is_empty());
    assert_eq!(files.settle(at(33)).len(), 2);
    assert!(files.pending.is_empty() && files.edits.is_empty());
}

#[test]
fn failed_description_keeps_both_effects_then_commits_the_whole_suite_at_idle() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Instant;

    let root = tempfile::tempdir().unwrap();
    let (index, mut items) = suite(root.path());
    let known = Known {
        products: index,
        ..Known::default()
    };
    let registries = registry();
    let notices = bae_plugin::Notices::default();
    let runner = root.path().join("runner");
    let learned = Arc::new(crate::learned::Learned::load(
        root.path().join("learned.json"),
    ));
    let id = "suite:Sapphire";
    for item in &items {
        let name = item.descriptor.match_name.as_str();
        assert!(
            super::super::register(&registries, &notices, &runner, item, &info(name), &learned)
                .unwrap()
        );
        known
            .effects
            .lock()
            .insert(name.to_owned(), known.source(item));
    }
    let old = registries.effects.snapshot();
    let old_defs = registries.definitions.snapshot();
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    assert!(
        known
            .products
            .busy
            .set(Box::new(move || count.fetch_add(1, Ordering::SeqCst) == 0))
            .is_ok()
    );
    let now = Instant::now();
    for (n, item) in items.iter_mut().enumerate() {
        item.descriptor.version.major = n as u16 + 2;
    }
    let found = Found::from(items.clone());
    {
        let mut files = known.products.files.lock();
        let paths = items.iter().map(|i| i.path.clone()).collect();
        files.observe(&paths, &found, &Default::default(), now);
        files.settle(now + Duration::from_secs(10));
        assert!(files.pending.contains_key(id));
    }
    let mut installer = install::Installer {
        known: &known,
        registries: &registries,
        runner: &runner,
        notices: &notices,
        learned,
        describe: Box::new(|path, _| {
            let name = path.file_stem().unwrap().to_str().unwrap();
            Ok(vec![if name == "S_Second" {
                Err("Failed at setup".into())
            } else {
                Ok(info(name))
            }])
        }),
    };
    installer.apply(id, |_, paths| {
        assert_eq!(paths.len(), 2);
        found
    });
    let why = known.products.files.lock().broken[id].clone();
    assert!(why.contains("New version could not be opened") && why.contains("Failed at setup"));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(old.generation(), registries.effects.generation());
    assert_eq!(old_defs.generation(), registries.definitions.generation());
    for name in ["S_First", "S_Second"] {
        assert!(Arc::ptr_eq(
            old.get(name).unwrap(),
            &registries.effects.get(name).unwrap()
        ));
    }
    installer.describe =
        Box::new(|path, _| Ok(vec![Ok(info(path.file_stem().unwrap().to_str().unwrap()))]));
    installer.apply(id, |_, _| items.clone().into());
    assert!(calls.load(Ordering::SeqCst) >= 2);
    assert_eq!(old.generation() + 1, registries.effects.generation());
    assert_eq!(
        old_defs.generation() + 1,
        registries.definitions.generation()
    );
    for name in ["S_First", "S_Second"] {
        assert!(!Arc::ptr_eq(
            old.get(name).unwrap(),
            &registries.effects.get(name).unwrap()
        ));
    }
    assert!(known.products.files.lock().broken.is_empty());

    // A vendor can retire one effect as part of the next update.
    let removed = items.pop().unwrap();
    items[0].descriptor.version.major = 4;
    let found = Found::from(items);
    {
        let mut files = known.products.files.lock();
        files.stamps.remove(&removed.path);
        let paths = BTreeSet::from([removed.path, found.effects[0].path.clone()]);
        files.observe(&paths, &found, &Default::default(), now);
        files.settle(now + Duration::from_secs(10));
    }
    installer.apply(id, |_, paths| {
        assert_eq!(paths.len(), 1);
        found
    });
    assert!(registries.effects.contains("S_First"));
    assert!(!registries.effects.contains("S_Second"));
    assert!(!registries.definitions.contains("S_Second"));
    assert_eq!(known.products.files.lock().rows[id].effects.len(), 1);
}

#[test]
fn an_old_frame_cannot_restore_an_uninstalled_replacement() {
    let dir = tempfile::tempdir().unwrap();
    let item = installed(dir.path().join("Deep.plugin"), "PEDG", 1);
    let known = Known::default();
    let registries = registry();
    let learned = Arc::new(crate::learned::Learned::load(
        dir.path().join("learned.json"),
    ));
    assert!(
        super::super::register(
            &registries,
            &bae_plugin::Notices::default(),
            &dir.path().join("runner"),
            &item,
            &info("PEDG"),
            &learned,
        )
        .unwrap()
    );
    known
        .effects
        .lock()
        .insert("PEDG".into(), known.source(&item));
    let old = crate::effect::dialog::find("PEDG").unwrap();
    assert_eq!(known.drop_missing(&registries, &[], &[]), 1);
    old.again(None);
    assert!(!registries.effects.contains("PEDG"));
    assert!(!registries.definitions.contains("PEDG"));
    assert!(
        !crate::effect::dialog::all()
            .iter()
            .any(|e| Arc::ptr_eq(&old, e))
    );
}
