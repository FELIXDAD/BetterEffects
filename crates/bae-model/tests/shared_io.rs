//! Shared cold readers retain the existing bytes, errors and streaming behavior.
use bae_model::project::{open_zip, zip_entry};
use bae_model::{parse_json_value, pretty_json_value, read_json, read_json_value};
use serde_json::Value;
use std::io::{Read, Write};

#[test]
fn json_value_preserves_numbers_order_errors_and_whitespace() {
    for input in [
        r#"{"x":0.000000000000001,"y":[null,"文",true],"x":-0.0}"#,
        r#"[1.7976931348623157e308,5e-324,9007199254740993]"#,
        "true\nfalse",
        "{\n  \"x\":",
        r#""\uD800""#,
        "1e900",
    ] {
        let expected = serde_json::from_str::<Value>(input);
        for actual in [parse_json_value(input), read_json_value(input.as_bytes())] {
            match (&expected, actual) {
                (Ok(value), Ok(result)) => {
                    assert_eq!(
                        pretty_json_value(&result).unwrap(),
                        serde_json::to_string_pretty(value).unwrap()
                    );
                }
                (Err(old), Err(new)) => assert_eq!(old.to_string(), new.to_string()),
                _ => panic!("unexpected parse result for {input}"),
            }
        }
    }
    let bytes = b"{\"x\":\"\xff\"}";
    assert_eq!(
        read_json_value(bytes).unwrap_err().to_string(),
        read_json::<Value>(bytes).unwrap_err().to_string()
    );
}

#[test]
fn indexed_zip_reader_keeps_the_entry_and_original_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("files.zip");
    let mut writer = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    for name in ["a.txt", "folder/b.txt"] {
        writer
            .start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(name.as_bytes()).unwrap();
    }
    drop(writer.finish().unwrap());
    let mut archive = open_zip(std::fs::File::open(path).unwrap()).unwrap();
    let mut entry = zip_entry(&mut archive, 1).unwrap();
    assert_eq!(entry.name().unwrap(), "folder/b.txt");
    let mut first = [0; 3];
    entry.read_exact(&mut first).unwrap();
    assert_eq!(&first, b"fol");
    drop(entry);
    let expected = archive.by_index(2).err().unwrap().to_string();
    assert_eq!(
        zip_entry(&mut archive, 2).err().unwrap().to_string(),
        expected
    );
}
