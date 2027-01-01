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
