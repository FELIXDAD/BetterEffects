
#[test]
fn signed_bundles_rebuild_byte_for_byte() {
    let before=PathBuf::from(std::env::var_os("PAGE_OLD_APP").unwrap());
    let after=PathBuf::from(std::env::var_os("PAGE_NEW_APP").unwrap());
    let work=tempfile::tempdir().unwrap();
    let file=work.path().join("page-change.zip");
    let base=("old-page",before.as_path());
    let target=("new-page",after.as_path());
    let delta=bae_delta::make(base,target,&file).unwrap();
    assert!(delta.files.iter().any(|f| f.path=="Contents/MacOS/bae" && f.how==bae_delta::How::Patch));
    let out=work.path().join("BAE.app");
    prove(&file,base,target,&out).unwrap();
    println!("Actual BAE.app reconstructed successfully, {} files verified, {} bytes of delta",delta.files.len(),std::fs::metadata(file).unwrap().len());
}
