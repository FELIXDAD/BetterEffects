//! Exercise both serde input forms, including every field independently.
use crate::Command;

#[path = "../tests/support/reader.rs"]
mod reader;

#[test]
fn command_readers_match_serde() {
    reader::case!(crate::commands::ClearAttr {
        path: "/a",
        attr: "example"
    });
    reader::case!(crate::commands::CreatePrim {
        path: "/a",
        prim_type: "Comp",
        index: null
    });
    reader::case!(crate::commands::CreateSublayer {
        id: "root",
        index: 1
    });
    reader::case!(crate::commands::CreateTextAnimator {
        layer: "/a",
        name: "example"
    });
    reader::case!(crate::commands::DeletePrim { path: "/a" });
    reader::case!(crate::commands::FlattenSublayer {
        from: "root",
        into: "root",
        keep: true
    });
    reader::case!(crate::commands::MoveOpinions {
        path: "/a",
        attr: null,
        from: "root",
        to: "root",
        keep: true,
    });
    reader::case!(crate::commands::MoveOpinionsUp { moves: [] });
    reader::case!(crate::commands::MovePrim {
        from: "/a",
        to: "/a",
        index: null
    });
    reader::case!(crate::commands::RemoveKey {
        path: "/a",
        attr: "example",
        time: 1
    });
    reader::case!(crate::commands::RenamePrim {
        path: "/a",
        name: "example"
    });
    reader::case!(crate::commands::SetAssetFile {
        path: "/a",
        file: {"original": "sample.png", "size": 12},
    });
    reader::case!(crate::commands::SetAttr {
        path: "/a",
        attr: "example",
        value: {"type": "float", "value": 42.0},
    });
    reader::case!(crate::commands::SetEditTarget { id: "root" });
    reader::case!(crate::commands::SetExpression {
        path: "/a",
        attr: "example",
        source: null,
        enabled: true,
    });
    reader::case!(crate::commands::SetKey {
        path: "/a",
        attr: "example",
        time: 1,
        keyframe: {"value": {"type": "float", "value": 42.0}},
    });
    reader::case!(crate::commands::SetReferences {
        path: "/a",
        references: []
    });
}
