//! An isolated process: the directory of this computer's state is global.
use bae_model::{Bytes, Project, asset::keep_in};

#[test]
fn the_source_block_follows_the_local_save_but_not_the_shared_file() {
    let dir = tempfile::tempdir().unwrap();
    let locations = |user: &str| dir.path().join(user).join("footage-places");
    let file = dir.path().join("clip.bae");
    let folder = dir.path().join("old-folder.bae");
    let data: Bytes = b"\0private-output/sequence.mov\0\xff".to_vec().into();
    keep_in(&locations("first"));
    let mut project = Project::new();
    project.stage.attach_ae_queue(Some(data.clone()));
    project.save_as(&file).unwrap();
    project.save_as_folder(&folder).unwrap();
    drop(project);
    for path in [&file, &folder] {
        let local = Project::open(path).unwrap();
        assert_eq!(local.stage.ae_queue(), Some(&data));
        let key = local.manifest.extra["local_ae_queue"].as_str().unwrap();
        assert_eq!(key.len(), 64);
        assert!(key.bytes().all(|c| c.is_ascii_hexdigit()));
        assert!(
            !serde_json::to_string(&local.manifest)
                .unwrap()
                .contains("private-output")
        );
        keep_in(&locations("second"));
        let mut other = Project::open(path).unwrap();
        assert!(other.stage.ae_queue().is_none());
        other.save().unwrap();
        keep_in(&locations("first"));
        assert_eq!(Project::open(path).unwrap().stage.ae_queue(), Some(&data));
    }
    let local = Project::open(&file).unwrap();
    let key = local.manifest.extra["local_ae_queue"].as_str().unwrap();
    let stored = dir.path().join("first/ae-queues").join(key);
    assert_eq!(&std::fs::read(&stored).unwrap()[..], &data[..]);
    std::fs::write(&stored, b"unrelated").unwrap();
    assert!(Project::open(&file).unwrap().stage.ae_queue().is_none());
    let mut broken = Project::new();
    broken
        .manifest
        .extra
        .insert("local_ae_queue".into(), "../unrelated".into());
    let broken_path = dir.path().join("invalid.bae");
    broken.save_as(&broken_path).unwrap();
    assert!(
        Project::open(&broken_path)
            .unwrap()
            .stage
            .ae_queue()
            .is_none()
    );
}
