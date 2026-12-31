use bae_model::loro::LoroDoc;
use bae_sync::Message;

#[test]
fn legacy_reader() {
    let path = std::env::var("BAE_PACKET_DIR").unwrap();
    let mut files = std::fs::read_dir(path)
        .unwrap()
        .map(|r| r.unwrap().path())
        .collect::<Vec<_>>();
    files.sort();
    assert!(files.len() > 1);
    let doc = LoroDoc::new();
    for file in files {
        let bytes = std::fs::read(file).unwrap();
        let Message::Updates { version, data, .. } = Message::decode(&bytes).unwrap() else {
            panic!()
        };
        doc.import(&data).unwrap();
        assert_eq!(doc.oplog_vv(), version);
    }
    assert_eq!(doc.get_map("m").len(), 18);
}
