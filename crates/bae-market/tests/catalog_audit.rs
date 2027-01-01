//! Verify actual packages with isolated stores. No scripted actions are invoked.
use bae_market::{Catalog, Level, Origin, Source, Store, pack};
use bae_platform::AppDirs;
use std::path::{Path, PathBuf};

fn repo() -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("../..") }
fn install(group:&str, path:&Path, signed:Option<(&str,Level,&str,&[String])>) {
    let home=tempfile::tempdir().unwrap();
    let mut dirs=AppDirs::under_root(home.path().join("home"));
    dirs.bundled_plugins=None;
    dirs.create_all().unwrap();
    let store=Store::new(&dirs);
    let mut staged=store.stage(path).unwrap_or_else(|e|panic!("{path:?}: {}",e.sentence()));
    if path.is_dir() {
        let zip=pack(&staged,home.path()).unwrap();
        staged=store.stage(&zip.file).unwrap();
    }
    let id=staged.id().to_owned();
    let level=staged.level();
    let m=staged.manifest();
    let before=if level==Level::Native {Level::Native} else if m.script.is_some() || !m.commands.is_empty() || !m.automations.is_empty() || !m.panels.is_empty() {Level::Script} else {Level::Content};
    let ask=staged.ask();
    let permissions:Vec<String>=ask.as_ref().map(|a|a.grants.iter().map(|g|g.key.clone()).collect()).unwrap_or_default();
    if let Some((expected,grade,hash,keys))=signed {
        assert_eq!(id,expected);
        assert_eq!(level,grade,"{id}");
        assert_eq!(staged.fingerprint,hash,"{id}");
        assert_eq!(permissions,keys,"{id}");
    }
    assert_eq!(ask.is_some(),level!=Level::Content);
    let approval=ask.as_ref().map(|a|a.approval.as_str());
    store.install(staged,Origin::File,approval).unwrap_or_else(|e|panic!("{id}: {}",e.sentence()));
    assert_eq!(store.get(&id).unwrap().record.approval.as_deref(),approval);
    store.remove(&id).unwrap();
    assert!(store.get(&id).is_err());
    println!("PASSED {group} {id} {before:?} -> {level:?} {permissions:?}");
}
#[test]
fn signed_market() {
    let root=repo().join("market");
    let text=std::fs::read_to_string(root.join("catalog.signed")).unwrap();
    let catalog=Catalog::read(&text,&Source::bae().keys).unwrap();
    assert_eq!(catalog.plugins.len(),20);
    for p in &catalog.plugins {
        let v=&p.versions[0];
        let path=if v.package.url.starts_with("https://") {
            PathBuf::from(std::env::var("RUNNER_TEMP").unwrap()).join("physics.baeplugin")
        }else{root.join(&v.package.url)};
        assert_eq!(bae_update::signature::measure(&path).unwrap(),(v.package.size,v.package.sha256.clone()));
        install("catalog",&path,Some((&p.id,v.level,&v.fingerprint,&v.permissions)));
    }
}
#[test]
fn author_examples(){
    let mut n=0;
    for name in ["panel-align","node-graph","stagger","bspline","framing","portrait-safe"]{
        install("sample",&repo().join("plugins/examples").join(name),None);
        n+=1;
    }
    for d in std::fs::read_dir(repo().join("check-samples")).unwrap().flatten() {
        install("sample",&d.path(),None);
        n+=1;
    }
    assert_eq!(n,27);
}
#[test]
fn bundled_sources(){
    for d in std::fs::read_dir(repo().join("plugins/market")).unwrap().flatten() {
        if d.path().is_dir() { install("ours",&d.path(),None); }
    }
}
