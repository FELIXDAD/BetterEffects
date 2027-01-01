//! Project operations available to installed web panels. Never route a page's
//! JSON to the menu dispatcher, an agent tool, or a script entry point.

use crate::ProjectAccess;
use bae_model::{CommandError, DynCommand, PrimPath, Stage, Time, Transaction};
use serde::Deserialize;
use serde_json::{Value as Json, json};
use std::sync::Arc;

#[cfg(test)]
mod tests;

// Keep each decision next to its name in the source, without pointer-sized
// padding per decision in the binary. Zero means allowed, the rest index errors.
macro_rules! panel_commands {
    ($($name:literal => $code:literal,)*) => {
        static COMMANDS: &[&str] = &[$($name),*];
        static DECISIONS: &[u8] = &[$($code),*];
    };
}

panel_commands! {
    "ae.import" => 2,
    "ai.import" => 2,
    "asset.relink" => 2,
    "asset.set_file" => 2,
    "asset.set_files" => 2,
    "attr.bake_expression" => 0,
    "attr.clear" => 0,
    "attr.constrain" => 0,
    "attr.set" => 0,
    "attr.set_animated" => 0,
    "attr.set_at" => 0,
    "attr.set_expression" => 0,
    "attr.set_expressions" => 0,
    "attr.set_many" => 0,
    "audio.create_amplitude_layer" => 2,
    "camera.create_orbit_null" => 0,
    "camera.create_stereo_rig" => 0,
    "camera.set_settings" => 0,
    "camera_tracker.attach" => 8,
    "camera_tracker.record" => 8,
    "comp.create" => 0,
    "comp.create_from_items" => 0,
    "comp.crop" => 0,
    "comp.insert_time" => 0,
    "comp.lift_work_area" => 0,
    "comp.set_poster_time" => 0,
    "comp.set_settings" => 0,
    "comp.set_switch" => 0,
    "comp.set_work_area" => 0,
    "comp.trim_to_work_area" => 0,
    "content.delete" => 0,
    "content.duplicate" => 0,
    "content.paste" => 4,
    "content.reorder" => 0,
    "data.create_keyframes" => 2,
    "effect.apply" => 0,
    "effect.apply_preset" => 2,
    "effect.duplicate" => 0,
    "effect.paste" => 4,
    "effect.remove" => 0,
    "effect.remove_all" => 0,
    "effect.renumber_params" => 7,
    "effect.reorder" => 0,
    "effect.reset" => 0,
    "effect.set_enabled" => 0,
    "effect.set_masks" => 0,
    "essential.add" => 7,
    "essential.add_comment" => 7,
    "essential.add_group" => 7,
    "essential.move" => 7,
    "essential.remove" => 7,
    "essential.rename" => 7,
    "essential.replace_media" => 2,
    "folder.create" => 0,
    "footage.interpret" => 2,
    "item.consolidate" => 9,
    "item.delete" => 0,
    "item.duplicate" => 0,
    "item.import" => 2,
    "item.import_photoshop" => 2,
    "item.import_replace_usage" => 2,
    "item.move" => 0,
    "item.new" => 2,
    "item.paste" => 4,
    "item.reduce" => 9,
    "item.reload_files" => 2,
    "item.reload_photoshop" => 2,
    "item.remove_unused" => 9,
    "item.replace_file" => 2,
    "item.replace_usage" => 9,
    "item.replace_with_precomp" => 9,
    "item.set_metadata" => 4,
    "item.set_proxy" => 2,
    "item.set_proxy_enabled" => 2,
    "key.delete" => 0,
    "key.ease" => 0,
    "key.edit" => 0,
    "key.exponential_scale" => 0,
    "key.move" => 0,
    "key.paste" => 0,
    "key.paste_many" => 0,
    "key.remove" => 0,
    "key.reverse" => 0,
    "key.set" => 0,
    "key.set_interpolation" => 0,
    "layer.add_artwork" => 2,
    "layer.apply_scene_edits" => 0,
    "layer.auto_orient" => 0,
    "layer.convert_to_editable_text" => 3,
    "layer.create" => 0,
    "layer.create_3d_instance" => 0,
    "layer.create_many" => 0,
    "layer.create_mesh" => 2,
    "layer.create_shapes_from_vector" => 2,
    "layer.delete" => 0,
    "layer.duplicate" => 0,
    "layer.freeze_frame" => 0,
    "layer.freeze_on_last_frame" => 0,
    "layer.null_controllers" => 0,
    "layer.paste" => 4,
    "layer.paste_artwork" => 2,
    "layer.precompose" => 0,
    "layer.reorder" => 0,
    "layer.replace_source" => 0,
    "layer.sequence" => 0,
    "layer.set_attr" => 0,
    "layer.set_model_clip" => 2,
    "layer.set_name" => 0,
    "layer.set_parent" => 0,
    "layer.set_track_matte" => 0,
    "layer.shift_time" => 0,
    "layer.slip" => 0,
    "layer.solo_only" => 0,
    "layer.split" => 0,
    "layer.styles" => 0,
    "layer.time_remap" => 0,
    "layer.time_reverse" => 0,
    "layer.time_stretch" => 0,
    "layer.trim" => 0,
    "layer.unprecompose" => 0,
    "light.control_with_camera" => 0,
    "light.create_environment_background" => 7,
    "light.set_settings" => 0,
    "marker.add" => 0,
    "marker.delete" => 0,
    "marker.edit" => 0,
    "marker.lock" => 0,
    "marker.move" => 0,
    "marker.update_from_source" => 0,
    "mask.auto_trace" => 8,
    "mask.create" => 0,
    "opinion.move" => 6,
    "opinion.move_up" => 6,
    "package.collect" => 2,
    "package.pack" => 2,
    "package.scan" => 2,
    "package.unpack" => 2,
    "paint.add_stroke" => 8,
    "paint.extend_stroke" => 8,
    "paint.set_span" => 8,
    "path.delete_vertex" => 0,
    "path.edit_whole" => 0,
    "path.insert_vertex" => 0,
    "path.set_vertices" => 0,
    "prim.create" => 4,
    "prim.delete" => 9,
    "prim.move" => 9,
    "prim.rename" => 9,
    "prim.set_references" => 4,
    "project.set_settings" => 4,
    "project.solids_folder" => 5,
    "proposal.accept" => 6,
    "proposal.reject" => 6,
    "proposal.use_proposed" => 6,
    "puppet.add_pin" => 8,
    "puppet.delete_pins" => 8,
    "puppet.set_mesh" => 8,
    "roto.freeze" => 2,
    "roto.span" => 8,
    "roto.stroke" => 8,
    "script.run" => 1,
    "shape.add" => 0,
    "shape.add_dash" => 0,
    "shape.add_item" => 0,
    "shape.convert_to_path" => 0,
    "shape.group" => 0,
    "shape.remove_dash" => 0,
    "shape.set_paint" => 0,
    "shape.ungroup" => 0,
    "solid.set_settings" => 0,
    "sublayer.create" => 6,
    "sublayer.merge" => 6,
    "sublayer.set_edit_target" => 6,
    "text.add_selector" => 0,
    "text.animate" => 0,
    "text.convert_kind" => 0,
    "text.convert_orientation" => 0,
    "text.create" => 0,
    "text.create_animator" => 0,
    "text.create_masks" => 0,
    "text.create_shapes" => 0,
    "text.paste_formatting" => 3,
    "text.per_character_3d" => 0,
    "text.remove_animators" => 0,
    "text.set_box" => 0,
    "text.set_path" => 0,
    "text.set_style" => 0,
    "text.set_text" => 0,
    "tracker.add_point" => 8,
    "tracker.apply" => 7,
    "tracker.configure" => 8,
    "tracker.create" => 8,
    "tracker.record" => 8,
    "tracker.record_stabilization" => 8,
    "tracker.reset" => 8,
    "transform.separate_dimensions" => 0,
    "version.revert" => 6,
    "vision.delete_unused_fills" => 2,
    "vision.fill_layer" => 2,
    "vision.reference_frame" => 2,
}

/// Every built-in command has an explicit decision. Unknown commands are
/// refused; the registry test reports the ones still needing a review.
pub fn classify(id: &str) -> Option<Result<(), &'static str>> {
    let index = COMMANDS.binary_search(&id).ok()?;
    Some(match DECISIONS[index] {
        0 => Ok(()),
        1 => Err("A script may request resources outside panel permissions"),
        2 => Err("Requires files, footage, a proxy or a render"),
        3 => Err("May supply fonts, text documents or other resources"),
        4 => Err("Can import arbitrary attributes or serialized state"),
        5 => Err("Changes the project-wide destination of new solids"),
        6 => Err("Changes edit authority, versions or the layer stack"),
        7 => Err("Requires unrestricted property, effect or expression access"),
        8 => Err("May carry external tracking, brush or mask data"),
        9 => Err("Project-wide cleanup or low-level model operations"),
        _ => return None,
    })
}

// Nested structs can also deserialize from a positional array. Check the
// exact object form at every level that carries a property, value or script.
// Use the very same schema as script reads. Unknown attributes, file
// references, raw text documents and model-level ids are never writable.
fn admitted(def: &bae_model::schema::AttrDef, value: Option<&Json>, expression: bool) -> bool {
    use bae_model::ValueType as T;
    let kind = match def.value_type {
        T::Float => "float",
        T::Int => "int",
        T::Vec2 => "vec2",
        T::Vec3 => "vec3",
        T::FloatList => "float_list",
        T::Color => "color",
        T::Bool => "bool",
        T::Bezier => "bezier",
        T::Enum => "enum",
        T::TextDocument => return expression && def.name == "text:source" && value.is_none(),
        T::Time if def.animatable => "time",
        _ => return false,
    };
    if let Some(value) = value {
        if def.value_type == T::Float && value["type"] == "int" {
            return true;
        }
        if def.value_type == T::Enum
            && !value["value"]
                .as_str()
                .is_some_and(|s| def.options.contains(&s))
        {
            return false;
        }
        return value["type"] == kind;
    }
    true
}

fn allowed(
    stage: &Stage,
    path: &Json,
    attr: &Json,
    value: Option<&Json>,
    expression: bool,
) -> bool {
    let Some(attr) = attr.as_str() else {
        return false;
    };
    if ["file:", "proxy", "font", "extension:", "ae:"]
        .iter()
        .any(|name| attr.contains(name))
        || matches!(
            attr,
            "locked" | "kind" | "operator" | "selector_type" | "markers_locked"
        )
    {
        return false;
    }
    let Some(path) = path.as_str().and_then(|s| PrimPath::new(s).ok()) else {
        return false;
    };
    let Some(view) = stage.prim(&path) else {
        return false;
    };
    let Some(kind) = view.prim_type() else {
        return false;
    };
    if kind != &bae_model::PrimType::LAYER && stage.layer_of(&path).is_none() {
        return false;
    }
    if let Some(def) = bae_model::schema::attr_def(kind, attr) {
        return admitted(def, value, expression);
    }
    // Effect parameters use their actual type (including animated-only
    // values). No LUT path, file handle or opaque effect blob passes here.
    if kind == &bae_model::PrimType::EFFECT && bae_model::effect::param_id(attr).is_some() {
        let Some(spec) = view.attr(attr) else {
            return false;
        };
        let Some(v) = spec
            .value
            .as_ref()
            .or_else(|| spec.keyframes.values().next().map(|k| &k.value))
        else {
            return false;
        };
        let expected = match v {
            bae_model::Value::Float(_) => "float",
            bae_model::Value::Int(_) => "int",
            bae_model::Value::Bool(_) => "bool",
            bae_model::Value::Vec2(_) => "vec2",
            bae_model::Value::Vec3(_) => "vec3",
            bae_model::Value::Color(_) => "color",
            _ => return false,
        };
        return value
            .is_none_or(|v| v["type"] == expected || (expected == "float" && v["type"] == "int"));
    }
    false
}

fn all(list: &Json, valid: impl Fn(&Json) -> bool) -> bool {
    list.as_array().is_some_and(|items| items.iter().all(valid))
}

// Font names go through the ordinary family / PostScript lookup. No path,
// file extension, URL, encoded data or positional style struct is a face.
fn face(fields: &Json) -> bool {
    let Some(fields) = fields.as_object() else {
        return false;
    };
    fields.iter().all(|(key, value)| match key.as_str() {
        "font" => {
            value.is_null()
                || value.as_str().is_some_and(|s| {
                    let name = s.trim();
                    !name.is_empty()
                        && name.len() <= 255
                        && !name.starts_with(['.', '~'])
                        && !name.contains(['/', '\\', ':'])
                        && !name.chars().any(char::is_control)
                        && !name.rsplit_once('.').is_some_and(|(_, ext)| {
                            matches!(
                                ext.to_ascii_lowercase().as_str(),
                                "ttf"
                                    | "otf"
                                    | "ttc"
                                    | "woff"
                                    | "woff2"
                                    | "dfont"
                                    | "otc"
                                    | "pfa"
                                    | "pfb"
                                    | "pfm"
                                    | "cube"
                                    | "3dl"
                                    | "icc"
                                    | "icm"
                            )
                        })
                })
        }
        "font_size" | "font_weight" => value.is_null() || value.is_number(),
        "font_axes" => true,
        _ => !key.starts_with("font") && !matches!(key.as_str(), "bytes" | "data" | "file"),
    })
}

fn check(stage: &Stage, id: &str, cmd: &dyn DynCommand, params: &Json) -> Result<(), String> {
    crate::host::check_command(id, cmd, params)?;
    classify(id).ok_or("command unavailable to panels")??;
    if cmd.info().owner.is_some() || cmd.info().id != id {
        return Err("only built-in model commands are available".into());
    }
    // serde also decodes a struct from a positional array. Check precisely
    // the object representation that we inspected, including nested edits.
    if !params.is_object()
        || [
            bae_model::BY_ITSELF,
            bae_model::PREVIEW,
            bae_model::UNDO_GROUP,
            bae_model::UNDO_LABEL,
        ]
        .iter()
        .any(|key| params.get(*key).is_some())
    {
        return Err("expected command parameters without host controls".into());
    }
    let expression = matches!(id, "attr.set_expression" | "attr.set_expressions");
    let property = |edit: &Json| allowed(stage, &edit["path"], &edit["attr"], None, expression);
    let editable = |edit: &Json, value: &Json| {
        allowed(stage, &edit["path"], &edit["attr"], Some(value), false)
    };
    let paste = |item: &Json| {
        item["expression"].is_null()
            && property(item)
            && all(&item["keys"], |key| {
                editable(item, &key["keyframe"]["value"])
            })
    };
    let valid = match id {
        "attr.set_expression" => property(params),
        "attr.set_expressions" => all(&params["items"], property),
        "attr.bake_expression" => all(&params["items"], |item| {
            property(item) && all(&item["keys"], |key| editable(item, &key["value"]))
        }),
        "layer.null_controllers" => all(&params["points"], property),
        "text.create" | "text.set_style" => {
            face(params) && (params["style"].is_null() || face(&params["style"]))
        }
        "attr.set" | "attr.set_at" => editable(params, &params["value"]),
        "key.set" => editable(params, &params["keyframe"]["value"]),
        "attr.constrain" => all(&params["paths"], |path| {
            allowed(stage, path, &params["attr"], None, false)
        }),
        "attr.clear" | "attr.set_animated" | "key.remove" => property(params),
        "key.delete"
        | "key.ease"
        | "key.move"
        | "key.reverse"
        | "key.exponential_scale"
        | "key.set_interpolation" => all(&params["keys"], property),
        "key.edit" => all(&params["edits"], |edit| {
            property(&edit["key"])
                && (edit["value"].is_null() || editable(&edit["key"], &edit["value"]))
        }),
        "key.paste" => paste(params),
        "key.paste_many" => all(&params["items"], paste),
        "layer.slip" => params.get("keys").is_none() || all(&params["keys"], property),
        "layer.styles" => matches!(
            params["operation"].as_str(),
            Some("add" | "remove" | "show_all" | "remove_all" | "convert")
        ),
        "content.duplicate" if params.get("edits").is_none() => true,
        "content.duplicate" | "attr.set_many" => {
            all(&params["edits"], |edit| editable(edit, &edit["value"]))
        }
        "layer.set_attr" => {
            matches!(
                params["attr"].as_str(),
                Some(
                    "enabled"
                        | "solo"
                        | "shy"
                        | "audio_enabled"
                        | "effects_enabled"
                        | "motion_blur"
                        | "guide"
                )
            ) && params["value"]["type"] == "bool"
                && params.get("sampling").is_none()
        }
        _ => true,
    };
    if !valid {
        return Err("property unavailable to panels".into());
    }
    Ok(())
}

/// A batch can only be constructed after every command has passed inspection.
#[derive(Clone)]
pub struct Batch(Vec<(Arc<dyn DynCommand>, Json)>);

impl Batch {
    /// Run in the document's single guarded transaction, propagating errors
    /// so that even earlier successful steps are rolled back.
    pub fn run(self, tx: &mut Transaction<'_>) -> Result<Json, CommandError> {
        self.0
            .into_iter()
            .map(|(command, params)| command.run_json(tx, params))
            .collect::<Result<Vec<_>, _>>()
            .map(Json::Array)
    }
}

/// Access to the open document, never to the shell's menu or file handlers.
pub trait Host {
    /// Resolve an id in the document registry.
    fn command(&self, id: &str) -> Option<Arc<dyn DynCommand>>;
    /// What is currently visible, including when viewing a saved version.
    fn stage(&self) -> &Stage;
    /// Read one prim from that stage.
    fn prim(&self, params: Json) -> Result<Json, String>;
    /// One undo step, subject to the document's current write restrictions.
    fn apply(&mut self, label: &str, batch: Batch) -> Result<Json, String>;
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Step {
    id: String,
    params: Json,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
enum Request {
    Run {
        steps: Vec<Step>,
    },
    Query {
        name: String,
        #[serde(default)]
        params: Json,
    },
}

/// Validate drag steps exactly as for a normal batch.
pub fn drag_batch(host: &impl Host, project: ProjectAccess, steps: Json) -> Result<Batch, String> {
    if project != ProjectAccess::Write {
        return Err("project write permission required".into());
    }
    commands(
        host,
        serde_json::from_value(steps).map_err(|e| e.to_string())?,
    )
}

fn commands(host: &impl Host, steps: Vec<Step>) -> Result<Batch, String> {
    if steps.is_empty() || steps.len() > 4096 {
        return Err("expected 1 to 4096 commands".into());
    }
    let mut batch = Vec::with_capacity(steps.len());
    for Step { id, params } in steps {
        let cmd = host.command(&id).ok_or("unknown command")?;
        check(host.stage(), &id, &*cmd, &params)?;
        batch.push((cmd, params));
    }
    Ok(Batch(batch))
}

/// The host supplies the installed grants and title independently of the
/// request, after checking that the calling view is still current.
pub fn dispatch(
    host: &mut impl Host,
    project: ProjectAccess,
    render: bool,
    label: &str,
    request: Json,
    selection: impl FnOnce() -> Json,
) -> Result<Json, String> {
    if project == ProjectAccess::None {
        return Err("project read permission required".into());
    }
    match serde_json::from_value(request).map_err(|e| e.to_string())? {
        Request::Run { steps } => {
            if project != ProjectAccess::Write {
                return Err("project write permission required".into());
            }
            let batch = commands(host, steps)?;
            host.apply(label, batch)
        }
        Request::Query { name, params } => {
            use bae_motion::query;
            match name.as_str() {
                "selection.get" => Ok(selection()),
                "comp.list" => Ok(json!(query::comps(host.stage()))),
                "comp.get" | "camera.get" => {
                    let path: PrimPath = serde_json::from_value(params["comp"].clone())
                        .map_err(|e| e.to_string())?;
                    let c = query::comp_info(host.stage(), &path).ok_or("unknown composition")?;
                    if name == "camera.get" {
                        return camera(host.stage(), &path, at(&params)?);
                    }
                    Ok(json!({
                        "path":path, "name":c.name, "width":c.width, "height":c.height,
                        "pixel_aspect":c.pixel_aspect, "frame_rate":c.frame_rate,
                        "duration":c.duration, "work_area":c.work_area, "bg_color":c.bg_color,
                        "display_start":c.display_start
                    }))
                }
                "property.get" => {
                    get_property(host.stage(), &mut bae_anim::Evaluator::new(), &params)
                }
                "properties.get" => {
                    let items = params["items"]
                        .as_array()
                        .filter(|v| (1..=512).contains(&v.len()))
                        .ok_or("properties.get limit is 1–512 items")?;
                    let mut eval = bae_anim::Evaluator::new();
                    items
                        .iter()
                        .map(|p| get_property(host.stage(), &mut eval, p))
                        .collect::<Result<Vec<_>, _>>()
                        .map(Json::Array)
                }
                "comp.layers" => {
                    let path = serde_json::from_value(params["comp"].clone())
                        .map_err(|e| e.to_string())?;
                    query::comp_info(host.stage(), &path).ok_or("unknown composition")?;
                    Ok(json!(query::comp_layers(host.stage(), &path)))
                }
                "prim.get" => {
                    let mut prim = host.prim(params)?;
                    filenames(&mut prim, false);
                    Ok(prim)
                }
                "render.frame" if !render => Err("render permission required".into()),
                _ => Err("unknown panel query".into()),
            }
        }
    }
}

fn get_property(
    stage: &Stage,
    eval: &mut bae_anim::Evaluator,
    params: &Json,
) -> Result<Json, String> {
    let path = params["path"]
        .as_str()
        .and_then(|p| PrimPath::new(p).ok())
        .ok_or("invalid path")?;
    let attr = params["attr"]
        .as_str()
        .filter(|a| !a.starts_with("extension:") && *a != "ae:xmpPacket")
        .ok_or("property unavailable to panels")?;
    let view = stage.prim(&path).ok_or("unknown prim")?;
    let time = at(params)?;
    let value = eval
        .evaluate_attribute(stage, &path, attr, time)
        .map_err(|e| e.to_string())?;
    let mut answer = json!({"value":value, "raw":view.attr(attr),
        "key_time":bae_motion::query::to_key_time(stage, &path, time)});
    filenames(&mut answer, file_attribute(attr));
    Ok(answer)
}

fn at(params: &Json) -> Result<Time, String> {
    params["time"]
        .as_i64()
        .filter(|t| t.unsigned_abs() < (1 << 53))
        .map(Time)
        .ok_or_else(|| "expected integer flicks".into())
}

fn camera(stage: &Stage, path: &PrimPath, time: Time) -> Result<Json, String> {
    let c = bae_anim::evaluate_comp(stage, path, time).map_err(|e| e.to_string())?;
    let layer = c.camera.and_then(|i| c.layers.get(i));
    let (world, z) = layer
        .and_then(|l| l.camera)
        .or(c.default_camera)
        .map(|s| (s.world_matrix, s.zoom))
        .unwrap_or_else(|| bae_anim::default_camera(c.width, c.height, c.pixel_aspect));
    let view = world.inverse();
    if !view.is_finite() {
        return Err("singular camera".into());
    }
    Ok(json!({
        "layer":layer.map(|l| &l.path),
        "position":world.w_axis.truncate().to_array(), "view":view.to_cols_array(),
        "projection":[z,0,0, 0,z,0, f64::from(c.width)/2.0,f64::from(c.height)/2.0,1]
    }))
}

fn file_attribute(name: &str) -> bool {
    name.starts_with("file:")
        || name.starts_with("proxy")
        || name.starts_with("font")
        || name.starts_with("param:")
}

// Only the copy returned to a panel. Proxies are assets too. Fonts can be
// nested in text runs and keyframes, and a string effect parameter can be a
// LUT. Never resolve a path, even when it came from another OS.
fn filenames(value: &mut Json, file: bool) {
    match value {
        Json::String(s) if file => {
            if let Some(i) = s.rfind(['/', '\\']) {
                s.drain(..=i);
            }
        }
        Json::Array(items) => {
            for item in items {
                filenames(item, file);
            }
        }
        Json::Object(fields) => {
            fields.retain(|name, _| !name.starts_with("extension:") && name != "ae:xmpPacket");
            let file = match fields.get("type").and_then(Json::as_str) {
                Some("prim_ref" | "asset_ref" | "bytes") => return,
                Some("text_document") => false,
                _ => file,
            };
            for (name, child) in fields {
                let path = file_attribute(name);
                filenames(
                    child,
                    path || (file
                        && !matches!(name.as_str(), "source" | "expression" | "overrides")),
                );
            }
        }
        _ => {}
    }
}
