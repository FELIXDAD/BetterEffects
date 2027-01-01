//! Exercise both serde input forms, including every field independently.
use bae_model::Command;

#[path = "../../bae-model/tests/support/reader.rs"]
mod reader;

#[test]
fn command_readers_match_serde() {
    reader::case!(crate::proposal::AcceptProposal {
        sublayer: "root",
        into: null,
        path: null,
        attr: null,
    });
    reader::case!(crate::proposal::RejectProposal {
        sublayer: "root",
        path: null,
        attr: null
    });
    reader::case!(crate::proposal::UseProposed {
        sublayer: "root",
        path: "/a",
        attr: "example"
    });
}
