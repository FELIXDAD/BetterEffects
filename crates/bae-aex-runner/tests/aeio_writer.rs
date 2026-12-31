//! Only registration data, never the writer's code or options, is cached.
mod install;

use bae_aex_host::ipc::Runner;
use bae_aex_host::stay::FileFormat;
use install::{RUNNER, install_entry};
use std::path::Path;

#[test]
fn b3ow_reports_its_output_limits_and_dialog_in_both_processes() {
    let dir = tempfile::tempdir().unwrap();
    let plugin = install_entry(dir.path(), "aeio_reader", Some("WriterMain"));
    let discovered = {
        let mut runner = Runner::start(Path::new(RUNNER)).unwrap();
        runner.stay(&plugin, 0).unwrap().formats.unwrap()
    };
    let [writer] = &discovered[..] else {
        panic!("{discovered:?}");
    };
    assert_eq!(writer.signature, i32::from_be_bytes(*b"B3ow"));
    assert_eq!(writer.creates.as_deref(), Some("b3o"));
    assert!(writer.extensions.is_empty());
    let mut cached = serde_json::to_value(writer).unwrap();
    assert_eq!(
        cached["movie"],
        serde_json::json!({"max_size":[256,256], "dialog":true,"audio":true, "depths":true}),
        "writer limits not recorded"
    );
    let mut runner = Runner::start_for(Path::new(RUNNER), &plugin).unwrap();
    assert_eq!(runner.file_formats(&plugin).unwrap(), discovered);

    cached.as_object_mut().unwrap().remove("movie");
    let old: FileFormat = serde_json::from_value(cached).unwrap();
    assert_eq!(old.creates, writer.creates);
    assert_eq!(old.movie, None);
}
