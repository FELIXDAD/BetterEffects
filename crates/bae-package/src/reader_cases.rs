//! Exercise both serde input forms, including every field independently.
use bae_model::Command;

#[path = "../../bae-model/tests/support/reader.rs"]
mod reader;

#[test]
fn command_readers_match_serde() {
    reader::case!(crate::commands::RelinkAsset {
        path: "/a",
        file: "sample.png",
        project: null,
        find_others: true,
        path_mappings: [],
    });
    reader::case!(crate::commands::SetAssetFiles {
        assets: [],
        revision: null
    });
    reader::case!(crate::commands::Unpack {
        package: "sample.png",
        output: "sample.png"
    });
}
