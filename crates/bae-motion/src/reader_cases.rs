//! Exercise both serde input forms, including every field independently.
use bae_model::Command;

#[path = "../../bae-model/tests/support/reader.rs"]
mod reader;

#[test]
fn command_readers_match_serde() {
    reader::case!(crate::comp::CreateFolder {
        items: [],
        name: null,
        parent: null,
        label: null
    });
    reader::case!(crate::comp::SetCompSettings {
        comp: "/a",
        name: null,
        width: null,
        height: null,
        anchor: null,
        pixel_aspect: null,
        fps: null,
        drop_frame: null,
        resolution: null,
        start_timecode: null,
        duration: null,
        bg_color: null,
        shutter_angle: null,
        shutter_phase: null,
        samples_per_frame: null,
        adaptive_sample_limit: null,
        preserve_frame_rate: null,
        preserve_resolution: null,
        renderer: null,
    });
    reader::case!(crate::comp::SetWorkArea {
        comp: "/a",
        start: null,
        end: null
    });
}
