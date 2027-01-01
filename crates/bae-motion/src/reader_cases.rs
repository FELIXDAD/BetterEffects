//! Exercise both serde input forms, including every field independently.
use bae_model::Command;

#[path = "../../bae-model/tests/support/reader.rs"]
mod reader;

#[test]
fn command_readers_match_serde() {
    reader::case!(crate::artwork::AddArtwork {
        parts: [],
        show: []
    });
    reader::case!(crate::artwork::PasteArtwork {
        comp: "/a",
        layers: [],
        above: null,
        pictures: [],
        shown: [],
    });
    reader::case!(crate::auto_trace::AutoTrace {
        layer: "/a",
        frames: [],
        new_layer: true,
        label: null,
    });
    reader::case!(crate::camera_rig::ControlLightWithCamera {
        lights: [],
        time: 1
    });
    reader::case!(crate::camera_rig::CreateOrbitNull {
        cameras: [],
        time: 1
    });
    reader::case!(crate::camera_track::Record {
        effect: "/a",
        settings: {"shot": 1, "angle": 0, "method": 1, "detailed": false},
        method: "example",
        error: 1,
        data: {"type": "float", "value": 42.0},
        points: {"type": "float", "value": 42.0},
        measured: null,
        timing: {"type": "float", "value": 42.0},
    });
    reader::case!(crate::camera_track::attach::Attach {
        effect: "/a",
        points: [],
        time: 1,
        action: "camera",
    });
    reader::case!(crate::cleanup::ReduceProject { items: [] });
    reader::case!(crate::comp::CreateComp {
        name: null,
        parent: null,
        folder: null,
        width: 1,
        height: 1,
        fps: 1,
        duration: null,
        bg_color: null,
        pixel_aspect: null,
        drop_frame: null,
        resolution: null,
        start_timecode: null,
        shutter_angle: null,
        shutter_phase: null,
        samples_per_frame: null,
        adaptive_sample_limit: null,
        preserve_frame_rate: null,
        preserve_resolution: null,
        renderer: null,
        label: null,
    });
    reader::case!(crate::comp::CreateFolder {
        items: [],
        name: null,
        parent: null,
        label: null
    });
    reader::case!(crate::comp::CropComp {
        comp: "/a",
        rect: [1, 1, 1, 1]
    });
    reader::case!(crate::comp::MoveItems {
        items: [],
        folder: null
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
    reader::case!(crate::comp::SetCompSwitch {
        comp: "/a",
        switch: "motion_blur",
        on: true,
        nested: true,
    });
    reader::case!(crate::comp::SetPosterTime {
        comp: "/a",
        time: 1
    });
    reader::case!(crate::comp::SetWorkArea {
        comp: "/a",
        start: null,
        end: null
    });
    reader::case!(crate::comp::TrimCompToWorkArea { comp: "/a" });
    reader::case!(crate::comp_from_items::CompFromItems {
        items: [],
        multiple: true,
        dimensions_from: null,
        still_duration: null,
        fps: null,
        sequence: true,
        overlap: null,
        transition: "off",
        label: null,
        like: null,
    });
    reader::case!(crate::content::DeleteContent { prims: [] });
    reader::case!(crate::content::DuplicateContent {
        prims: [],
        edits: []
    });
    reader::case!(crate::content::GroupShapes {
        items: [],
        time: null
    });
    reader::case!(crate::content::PasteContent {
        parent: "/a",
        items: [],
        at: null
    });
    reader::case!(crate::content::ReorderContent {
        prims: [],
        index: 1
    });
    reader::case!(crate::content::UngroupShapes { groups: [] });
    reader::case!(crate::data::CreateKeyframesFromData {
        layers: [],
        properties: []
    });
    reader::case!(crate::dimensions::SeparateDimensions {
        layers: [],
        separated: null
    });
    reader::case!(crate::effect::ApplyEffect {
        layers: [],
        match_name: "example",
        index: null,
        new_layer: null,
    });
    reader::case!(crate::effect::AudioAmplitude {
        comp: "/a",
        first: 1,
        amplitudes: [],
        layer_name: "example",
        channel_names: ["example", "example", "example"],
    });
    reader::case!(crate::effect::DuplicateEffects { effects: [] });
    reader::case!(crate::effect::PasteEffects {
        layers: [],
        effects: [],
        selected: []
    });
    reader::case!(crate::effect::RemoveAllEffects { layers: [] });
    reader::case!(crate::effect::RemoveEffects { effects: [] });
    reader::case!(crate::effect::ReorderEffects {
        effects: [],
        index: 1
    });
    reader::case!(crate::effect::ResetEffects {
        effects: [],
        time: 1
    });
    reader::case!(crate::effect::SetEffectsEnabled {
        effects: [],
        enabled: true
    });
    reader::case!(crate::essential::AddComment {
        comp: "/a",
        text: null,
        parent: null,
        index: null,
    });
    reader::case!(crate::essential::AddGroup {
        comp: "/a",
        name: null,
        index: null
    });
    reader::case!(crate::essential::AddProperty {
        path: "/a",
        attr: "example",
        comp: null,
        name: null,
        parent: null,
        index: null,
    });
    reader::case!(crate::essential::Move {
        path: "/a",
        parent: null,
        index: 1
    });
    reader::case!(crate::essential::Remove { paths: [] });
    reader::case!(crate::essential::Rename {
        path: "/a",
        name: "example"
    });
    reader::case!(crate::essential_media::ReplaceMedia {
        layer: "/a",
        attr: "example",
        item: "/a",
    });
    reader::case!(crate::expressions::BakeExpression { items: [] });
    reader::case!(crate::expressions::SetExpressions { items: [] });
    reader::case!(crate::fill::AddFillLayer {
        layer: "/a",
        file: {"path": "sample.png"},
        start: 1,
        duration: 1,
        origin: [1, 1],
    });
    reader::case!(crate::fill::AddReferenceFrame {
        layer: "/a",
        file: {"path": "sample.png"},
        start: 1,
        duration: 1,
        origin: [1, 1],
    });
    reader::case!(crate::import::ImportItems {
        files: [],
        folder_label: null,
        parent: null,
        comp: null,
        precompose: true,
        create_comp: true,
        footage_markers: null,
    });
    reader::case!(crate::import::NewItem {
        kind: "solid",
        name: "example",
        width: 1,
        height: 1,
        pixel_aspect: null,
        color: null,
        frame_rate: null,
        duration: null,
        parent: null,
        replace: null,
    });
    reader::case!(crate::import::ReloadFiles { items: [] });
    reader::case!(crate::import::ReplaceFile {
        item: "/a",
        file: {"path": "sample.png"},
        keep_name: true,
        keep_interpretation: true,
    });
    reader::case!(crate::insert_time::InsertTime {
        comp: "/a",
        time: 1,
        duration: 1,
        above: true,
    });
    reader::case!(crate::items::DuplicateItems { items: [] });
    reader::case!(crate::items::PasteItems {
        items: [],
        folder: null
    });
    reader::case!(crate::keys::Constrain {
        paths: [],
        attr: "example",
        on: true,
        match_dimensions: true,
        time: 1,
    });
    reader::case!(crate::keys::DeleteKeys { keys: [] });
    reader::case!(crate::keys::EaseKeys {
        keys: [],
        mode: "easy_ease",
        influence: null
    });
    reader::case!(crate::keys::EditKeys { edits: [] });
    reader::case!(crate::keys::ExponentialScale { keys: [] });
    reader::case!(crate::keys::MoveKeys { keys: [], delta: 1 });
    reader::case!(crate::keys::PasteKeys {
        path: "/a",
        attr: "example",
        time: 1,
        keys: [],
        reversed: true,
    });
    reader::case!(crate::keys::PasteKeysMany {
        items: [],
        reversed: true,
        values: true
    });
    reader::case!(crate::keys::ReverseKeys { keys: [] });
    reader::case!(crate::keys::SetAnimated {
        path: "/a",
        attr: "example",
        animated: true,
        time: 1,
    });
    reader::case!(crate::keys::SetAt {
        auto_key: true,
        path: "/a",
        attr: "example",
        time: 1,
        value: {"type": "float", "value": 42.0},
        exact: true,
    });
    reader::case!(crate::keys::SetInterpolation {
        keys: [],
        interp_in: null,
        interp_out: null,
        keep_curve: true,
    });
    reader::case!(crate::keys::SetMany {
        auto_key: true,
        exact: true,
        edits: []
    });
    reader::case!(crate::layer::CreateLayers { layers: [] });
    reader::case!(crate::layer::DeleteItems { paths: [] });
    reader::case!(crate::layer::DeleteLayers {
        layers: [],
        time: 1
    });
    reader::case!(crate::layer::DuplicateLayers { layers: [] });
    reader::case!(crate::layer::PasteLayers {
        comp: "/a",
        layers: [],
        above: null,
        time: null
    });
    reader::case!(crate::layer::ReorderLayers {
        layers: [],
        index: 1
    });
    reader::case!(crate::layer::SequenceLayers {
        layers: [],
        overlap: 1,
        transition: "off"
    });
    reader::case!(crate::layer::SetLayerAttr {
        layers: [],
        attr: "example",
        value: {"type": "float", "value": 42.0},
        sampling: null,
        enable_comp_switch: true,
        nested: true,
    });
    reader::case!(crate::layer::SetParent {
        layers: [],
        parent: null,
        keep_transform: true,
        time: 1,
        move_to_parent: true,
    });
    reader::case!(crate::layer::ShiftLayers {
        layers: [],
        delta: 1
    });
    reader::case!(crate::layer::SlipLayers {
        layers: [],
        delta: 1,
        keys: []
    });
    reader::case!(crate::layer::SoloOnly { layer: "/a" });
    reader::case!(crate::layer::SplitLayers {
        layers: [],
        time: 1,
        above: true
    });
    reader::case!(crate::layer::TrimLayers {
        layers: [],
        in_point: null,
        out_point: null
    });
    reader::case!(crate::layer_instance::Create3dInstance { layers: [] });
    reader::case!(crate::light_background::CreateEnvironmentBackground { light: "/a" });
}
