//! The test effect writes the same column observed in the native clipboard.
//! Round trips only touch local strings, never the system clipboard.
mod install;

use bae_aex_host::input::Worker;
use bae_model::Bytes;
use serde_json::json;
use std::path::Path;

#[test]
fn the_effect_controls_its_text_and_bad_rows_never_produce_a_partial_paste() {
    let dir = tempfile::tempdir().unwrap();
    // The effect exports EffectMain only. AE and the runner both find it
    // through the installed PiPL resource.
    install::install_as(
        dir.path(),
        "arbitrary_answers",
        "Keys",
        "BAE Arbitrary Answers",
    );
    let plugin = dir.path().join(if cfg!(windows) {
        "Keys.aex"
    } else {
        "Keys.plugin"
    });
    std::fs::write(
        dir.path().join("examiner-folder.txt"),
        dir.path().to_str().unwrap(),
    )
    .unwrap();
    let mut runner = Worker::start_for(Path::new(install::RUNNER), &plugin).unwrap();
    let labels = ["BAE Arbitrary Answers #1".into(), "A #2".into()];
    let seven = Bytes::from(vec![7u8]);
    let data = json!([25, 320, 180, 1, [[6. / 25., seven], [23. / 25., seven]]]);
    let copied = runner.key_column(0, 81, &labels, data).unwrap();
    let text = copied.as_str().unwrap();
    assert_eq!(
        text,
        "Adobe After Effects 9.0 Keyframe Data\r\n\r\n\tUnits Per Second\t25\r\n\tSource Width\t320\r\n\tSource Height\t180\r\n\tSource Pixel Aspect Ratio\t1\r\n\tComp Pixel Aspect Ratio\t1\r\n\r\nLayer\r\nEffects\tBAE Arbitrary Answers #1\tA #2\r\n\tFrame\t\t\r\n\t6\t#007\r\n\t23\t#007\r\n\r\nEnd of Keyframe Data\r\n"
    );
    let log = std::fs::read_to_string(dir.path().join("answers.tsv")).unwrap();
    let first = log
        .find("size=5 flags=0 bytes=[35, 48, 48, 55, 0]")
        .unwrap();
    assert!(log.find("size=5\n").unwrap() < first, "{log}");
    for invalid in [
        text.replace("23\t#007", "23\tbad"),
        text.replace("25\r\n", "0\r\n"),
        text.replace(" #2", " #3"),
        text.replace("End of Keyframe Data", ""),
    ] {
        assert!(runner.key_column(0, 81, &labels, json!(invalid)).is_err());
    }
    let edited = text.replace("23\t#007", "23\t#034");
    let rows = runner.key_column(0, 81, &labels, json!(edited)).unwrap();
    assert_eq!(
        serde_json::from_value::<Vec<(f64, Bytes)>>(rows).unwrap(),
        [(0., seven), (17. / 25., Bytes::from(vec![34]))]
    );
}
