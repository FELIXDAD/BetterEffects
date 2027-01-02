//! Failure paths across the application/packager boundary.
use bae_model::{AssetFile, AuthorId, CommandRegistry, PrimPath, Project};
use bae_package::pack::{FrameCheck, install_frame_check};
use bae_package::{AssetLocation, AssetLocator, PackSource, PackageError, WriteOptions, pack};
use serde_json::json;
use std::fs;
use std::sync::Arc;

struct RejectMiddleFrame;
impl FrameCheck for RejectMiddleFrame {
    fn check(
        &self,
        source: &PackSource<'_>,
        packed: &PackSource<'_>,
        comps: &[PrimPath],
    ) -> Result<(), PackageError> {
        assert_eq!(comps, [PrimPath::new("/main").unwrap()]);
        let mut locator = AssetLocator::for_location(packed.location, Vec::new())?;
        locator.restrict_to_package();
        let file = |s: &PackSource<'_>| {
            AssetFile::from_prim(&s.stage.prim(&PrimPath::new("/sound").unwrap()).unwrap()).unwrap()
        };
        assert_eq!(locator.locate(&file(source)), AssetLocation::Missing);
        assert!(matches!(
            locator.locate(&file(packed)),
            AssetLocation::Packaged { .. }
        ));
        Err(PackageError::Unsupported("/main [12] RGBA (4,8)".into()))
    }
}

#[test]
fn failed_pixel_or_size_check_keeps_previous_delivery_and_removes_candidate() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("previous.baez");
    let audio = dir.path().join("声.wav");
    fs::write(&target, b"previous").unwrap();
    fs::write(&audio, b"input").unwrap();
    let mut project = Project::new();
    let registry = CommandRegistry::with_builtins();
    let mut run = |id: &str, params| {
        registry
            .execute(&mut project.stage, &AuthorId::system(), id, params)
            .unwrap();
    };
    run("prim.create", json!({"path":"/main","prim_type":"Comp"}));
    run("prim.create", json!({"path":"/sound","prim_type":"Asset"}));
    run(
        "asset.set_file",
        json!({"path":"/sound","file":AssetFile::from_path(&audio,None,true).unwrap()}),
    );
    let attempt = |source: &PackSource<'_>| {
        let error = pack(
            source,
            &target,
            &Default::default(),
            WriteOptions { overwrite: true },
        )
        .unwrap_err();
        assert_eq!(fs::read(&target).unwrap(), b"previous");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
        error.to_string()
    };
    install_frame_check(Arc::new(RejectMiddleFrame));
    let source = PackSource::project(&project);
    let error = attempt(&source);
    assert!(error.contains("/main [12]"), "{error}");
    let stop = std::sync::atomic::AtomicBool::new(false);
    let change =
        |_: usize, _: usize, _: &str| fs::write(&audio, b"changed after preflight").unwrap();
    let error = attempt(&source.with_progress(&change, &stop));
    assert!(error.contains("声.wav"), "{error}");
}
