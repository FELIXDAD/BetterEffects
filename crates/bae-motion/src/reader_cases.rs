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
    reader::case!(crate::markers::DeleteMarkers { markers: [] });
    reader::case!(crate::markers::LockMarkers {
        owners: [],
        locked: true
    });
    reader::case!(crate::markers::MoveMarkers {
        markers: [],
        delta: 1
    });
    reader::case!(crate::markers::UpdateMarkersFromSource { layers: [] });
    reader::case!(crate::orient::AutoOrient {
        layers: [],
        mode: "example"
    });
    reader::case!(crate::paint::AddStroke {
        layer: "/a",
        tool: "example",
        points: [],
        times: [],
        time: 1,
        duration: "constant",
        frames: 1,
        draw_time: 1,
        color: [1, 1, 1, 1],
        diameter: null,
        angle: 1,
        hardness: 1,
        roundness: 1,
        spacing: null,
        opacity: 1,
        flow: 1,
        channels: null,
        mode: null,
        erase: null,
        clone_source: null,
        clone_offset: [1, 1],
        clone_time_shift: 1,
        clone_lock_time: true,
        clone_time: 1,
    });
    reader::case!(crate::paint::ExtendStroke {
        stroke: "/a",
        points: []
    });
    reader::case!(crate::paint::SetSpan {
        stroke: "/a",
        in_point: null,
        out_point: null
    });
    reader::case!(crate::path::DeleteVertex {
        path: "/a",
        index: 1
    });
    reader::case!(crate::path::InsertVertex {
        path: "/a",
        segment: 1,
        t: null
    });
    reader::case!(crate::photoshop::ImportPhotoshop {
        file: "example",
        document: {"size": [1, 1], "merged": false, "layers": []},
        kind: "footage",
        selection: null,
        parent: null,
        comp: null,
        folder: null,
        replace: null,
        keep_name: true,
        keep_interpretation: true,
        editable: true,
        ignore_styles: true,
        fps: 1,
        duration: null,
        comp_duration: null,
        label: null,
        folder_label: null,
    });
    reader::case!(crate::photoshop::ReloadPhotoshop {
        file: "example",
        document: {"size": [1, 1], "merged": false, "layers": []},
        items: [],
    });
    reader::case!(crate::point_nulls::NullControllers { points: [] });
    reader::case!(crate::precompose::Precompose {
        layers: [],
        name: null,
        mode: "move",
        adjust_duration: true,
        time: null,
    });
    reader::case!(crate::precompose::ReplaceWithPrecomp { item: "/a" });
    reader::case!(crate::project_settings::SetMetadata {
        items: [],
        field: "example",
        text: "example",
    });
    reader::case!(crate::proxy::SetProxy {
        items: [],
        file: null
    });
    reader::case!(crate::proxy::SetProxyEnabled {
        items: [],
        enabled: null
    });
    reader::case!(crate::puppet::AddPin {
        layer: "/a",
        pin_type: "example",
        at: [1, 1],
        rest: null,
        time: 1,
        expansion: null,
        density: null,
        in_front: null,
        amount: null,
        extent: null,
    });
    reader::case!(crate::puppet::DeletePins { pins: [] });
    reader::case!(crate::puppet::SetMesh {
        effect: "/a",
        outlines: {"type": "float", "value": 42.0},
    });
    reader::case!(crate::replace_source::ImportReplaceUsage {
        file: {"path": "sample.png"},
        item: "/a",
        parent: null,
    });
    reader::case!(crate::replace_source::ReplaceSource {
        layers: [],
        source: "/a",
        expressions: true,
    });
    reader::case!(crate::replace_source::ReplaceUsage {
        item: "/a",
        source: "/a"
    });
    reader::case!(crate::replace_source::SetLayerName {
        layer: "/a",
        name: "example",
        expressions: true,
    });
    reader::case!(crate::roto::EditSpan {
        effect: "/a",
        base: 1,
        range: null
    });
    reader::case!(crate::roto::Freeze {
        effect: "/a",
        file: null,
        start: 1,
        duration: 1
    });
    reader::case!(crate::roto::Stroke {
        layer: "/a",
        time: 1,
        points: [],
        radius: 1,
        background: true,
        refine: true,
        manual: true,
        quick: true,
        new_base: true,
    });
    reader::case!(crate::scene_edit::ApplySceneEdits {
        layer: "/a",
        times: [],
        markers: true,
        split: true,
        precomps: true,
        folder_name: null,
    });
    reader::case!(crate::shape::AddShapeItem {
        targets: [],
        item: "example",
        color: null,
        width: null,
    });
    reader::case!(crate::shape::ConvertToPath {
        items: [],
        time: null
    });
    reader::case!(crate::shape_dash::AddDash { strokes: [] });
    reader::case!(crate::shape_dash::RemoveDash { strokes: [] });
    reader::case!(crate::shape_paint::SetShapePaint {
        items: [],
        paint: null,
        color: null,
        gradient: null,
        opacity: null,
        blend_mode: null,
        time: 1,
    });
    reader::case!(crate::solid::SetSolidSettings {
        target: "/a",
        name: null,
        width: null,
        height: null,
        pixel_aspect: null,
        color: null,
        affect_all: true,
    });
    reader::case!(crate::stereo_rig::CreateStereoRig { camera: "/a" });
    reader::case!(crate::text::ConvertTextKind {
        layer: "/a",
        text_box: null,
        edits: [],
        anchor_point: null,
        time: null,
    });
    reader::case!(crate::text::ConvertTextOrientation {
        layers: [],
        orientation: "horizontal"
    });
    reader::case!(crate::text::SetText {
        layer: "/a",
        text: "example",
        edits: [],
        time: null
    });
    reader::case!(crate::text::SetTextBox {
        layer: "/a",
        position: [1, 1],
        size: [1, 1]
    });
    reader::case!(crate::text::SetTextStyle {
        layers: [],
        time: null,
        style: {},
        range: null
    });
    reader::case!(crate::text_animators::AddTextSelector {
        animator: null,
        layers: [],
        selector: "example",
    });
    reader::case!(crate::text_animators::AnimateText {
        layers: [],
        animator: null,
        axes: [],
        property: "example",
    });
    reader::case!(crate::text_animators::RemoveTextAnimators { layers: [] });
    reader::case!(crate::text_convert::ConvertToEditableText { layers: [] });
    reader::case!(crate::text_outlines::CreateMasksFromText {
        layers: [],
        time: null,
        chars: null,
        label: null,
    });
    reader::case!(crate::text_outlines::CreateShapesFromText {
        layers: [],
        time: null,
        chars: null,
        label: null,
    });
    reader::case!(crate::text_outlines::PerCharacter3d {
        layers: [],
        enabled: null
    });
    reader::case!(crate::text_paste::PasteTextFormatting {
        layers: [],
        time: null,
        range: null,
        style: {"font": "Example", "font_size": 24.0},
        paragraph: null,
    });
    reader::case!(crate::text_path::SetTextPath {
        layer: "/a",
        mask: null
    });
    reader::case!(crate::time::FreezeFrame {
        layers: [],
        time: 1
    });
    reader::case!(crate::time::FreezeOnLastFrame { layers: [] });
    reader::case!(crate::time::SetModelClip {
        layers: [],
        clip: "example"
    });
    reader::case!(crate::time::SetTimeRemap {
        layers: [],
        enabled: true
    });
    reader::case!(crate::time::TimeReverse { layers: [] });
    reader::case!(crate::time::TimeStretch {
        layers: [],
        stretch: null,
        new_duration: null,
        hold: "in_point",
        time: null,
    });
    reader::case!(crate::tracker::AddPoint { tracker: "/a" });
    reader::case!(crate::tracker::ConfigureTracker {
        tracker: "/a",
        values: {}
    });
    reader::case!(crate::tracker::CreateTracker {
        layer: "/a",
        center: [1, 1],
        stabilize: true,
        property_target: null,
    });
    reader::case!(crate::tracker::RecordTrack {
        tracker: "/a",
        frames: []
    });
    reader::case!(crate::tracker::ResetTracker { tracker: "/a" });
    reader::case!(crate::tracker::ApplyTrack {
        tracker: "/a",
        axes: "xy"
    });
    reader::case!(crate::tracker::RecordStabilization {
        effect: "/a",
        quality: 1,
        frames: []
    });
    reader::case!(crate::unprecompose::Unprecompose {
        layers: [],
        allow_changes: true,
        cleanup: [],
    });
    reader::case!(crate::vector_outlines::CreateShapesFromVectorLayer {
        layers: [],
        label: null
    });
    reader::case!(crate::work_area::LiftWorkArea {
        comp: "/a",
        layers: [],
        extract: true,
        above: true,
    });
}
