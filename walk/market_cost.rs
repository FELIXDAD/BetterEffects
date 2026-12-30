use bae_market::{Catalog, Source, catalog::sign};
use std::fs;
use std::time::Instant;

#[test]
fn read_and_verify() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../market/catalog.signed");
    let keys = Source::bae().keys;
    let start = Instant::now();
    let data = fs::read_to_string(path).unwrap();
    let current = Catalog::read(&data, &keys).unwrap();
    let elapsed = start.elapsed();
    println!("catalog entries={} bytes={} read_verify_ms={:.3}",current.plugins.len(),data.len(),elapsed.as_secs_f64()*1000.);
    let mut value: serde_json::Value=serde_json::from_str(&data[data.find("\n{").unwrap()..]).unwrap();
    let mut entries: Vec<_>=value["plugins"].as_array().unwrap().iter().cycle().take(1000).cloned().collect();
    for (i,p) in entries.iter_mut().enumerate(){p["id"]=serde_json::json!(format!("com.example.tools{i}"));}
    value["plugins"]=entries.into();
    let seed=[9;32];
    let keys=[bae_update::signature::public_key(seed)];
    let folder=tempfile::tempdir().unwrap();
    let path=folder.path().join("cost");
    fs::write(&path,sign(&value.to_string(),current.number,seed)).unwrap();
    let start=Instant::now();
    let data=fs::read_to_string(path).unwrap();
    let large=Catalog::read(&data,&keys).unwrap();
    let elapsed=start.elapsed();
    println!("catalog entries={} bytes={} read_verify_ms={:.3}",large.plugins.len(),data.len(),elapsed.as_secs_f64()*1000.);
    assert_eq!(large.plugins.len(),1000);
}
