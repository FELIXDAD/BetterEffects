//! The factory default: one scene, a camera, a cube and a light. Seeded once
//! per session so deleting an object does not bring it back.

use crate::{common, session::Pending};
use bae_model::PrimPath;
use bae_motion::query;
use bae_ui::{PanelContext, tr};
use egui::{Context, Id};
use serde_json::json;

const SEEDED: &str = "blend.seeded";
const MAKING: &str = "blend.making";
const PICK: &str = "blend.pick";
const PLACED: &str = "blend.placed";
const CAST: &str = "blend.factory_cast";
const RETURNED: &str = "blend.return_comp";
const FACTORY_MAKING: &str = "blend.factory_making";

/// Factory startup camera and point light, in Blender metres.
const FACTORY_CAMERA_M: [f64; 3] = [7.358891487121582, -6.925790786743164, 4.958309173583984];
const FACTORY_LIGHT_M: [f64; 3] = [4.076245307922363, 1.0054539442062378, 5.903861999511719];

pub fn seed(ctx: &Context, cx: &mut PanelContext<'_>) {
    show_factory(ctx, cx);
    let session = common::session(cx.resources);
    let comp = {
        let mut s = session.lock();
        s.sync(cx.stage);
        s.active_comp.clone()
    };
    if comp.as_ref().is_some_and(|c| is_orbit(cx, c)) {
        return;
    }
    if ctx.data(|d| d.get_temp::<bool>(Id::new(SEEDED)).unwrap_or(false)) {
        ensure_cast(ctx, cx, &comp);
        place_factory(ctx, cx, &comp);
        pick_cube(ctx, cx, &comp);
        return;
    }
    let Some(comp) = comp else {
        if ctx.data(|d| d.get_temp::<bool>(Id::new(MAKING)).unwrap_or(false)) {
            return;
        }
        ctx.data_mut(|d| d.insert_temp(Id::new(MAKING), true));
        let session = common::session(cx.resources);
        session.lock().expect(Pending::NewComps {
            before: query::comps(cx.stage),
            queue: false,
        });
        cx.invoke_with(
            "comp.create",
            json!({"name": super::text("Scene"), "width": 1920, "height": 1080}),
        );
        return;
    };
    let layers = query::comp_layers(cx.stage, &comp);
    if !layers.is_empty() {
        ctx.data_mut(|d| d.insert_temp(Id::new(SEEDED), true));
        ensure_cast(ctx, cx, &Some(comp.clone()));
        place_factory(ctx, cx, &Some(comp));
        return;
    }
    cx.invoke_with(
        "layer.create",
        json!({"comp": comp, "kind": "camera", "name": "Camera", "index": 0}),
    );
    cx.invoke_with(
        "layer.create_mesh",
        json!({"comp": comp, "shape": "cube", "name": "Cube", "index": 1}),
    );
    cx.invoke_with(
        "layer.create",
        json!({"comp": comp, "kind": "light", "name": "Light", "index": 2}),
    );
    common::session(cx.resources)
        .lock()
        .expect(Pending::NewLayers {
            before: layers,
            comp,
        });
    ctx.data_mut(|d| {
        d.insert_temp(Id::new(SEEDED), true);
        d.insert_temp(Id::new(PICK), true);
    });
}

/// Move a camera or light that is still on AE's default spot to the factory
/// scene (metres about the comp centre). A spot the user already moved stays.
fn place_factory(ctx: &Context, cx: &mut PanelContext<'_>, comp: &Option<PrimPath>) {
    if ctx.data(|d| d.get_temp::<bool>(Id::new(PLACED)).unwrap_or(false)) {
        return;
    }
    let Some(comp) = comp else { return };
    let Some(info) = query::comp_info(cx.stage, comp) else {
        return;
    };
    let layers = query::comp_layers(cx.stage, comp);
    if layers.is_empty() {
        return;
    }
    let session = common::session(cx.resources);
    let time = session.lock().active_time();
    let zoom = bae_anim::default_camera_zoom(info.width, info.pixel_aspect);
    let w = f64::from(info.width);
    let h = f64::from(info.height);
    let centre = [w / 2.0, h / 2.0, 0.0];
    let camera_ae = [centre[0], centre[1], -zoom];
    let light_ae = [centre[0] + 80.0, centre[1] - 80.0, -2000.0 / 3.0];
    let mut pending = Vec::new();
    let mut saw_camera = false;
    let mut saw_light = false;
    for layer in &layers {
        let kind = query::layer_kind(cx.stage, layer).unwrap_or_default();
        let Some(bae_model::Value::Vec3(pos)) = common::current_value(
            common::EvalCache::default().get(cx.stage),
            cx.stage,
            layer,
            "transform:position",
            time,
        ) else {
            continue;
        };
        let next = match kind.as_str() {
            "camera" => {
                saw_camera = true;
                near(pos, camera_ae).then(|| factory_point(w, h, FACTORY_CAMERA_M))
            }
            "light" => {
                saw_light = true;
                near(pos, light_ae).then(|| factory_point(w, h, FACTORY_LIGHT_M))
            }
            _ => None,
        };
        if let Some(pos) = next {
            let target = if kind == "camera"
                && ctx.data(|d| d.get_temp::<bool>(Id::new(PICK)).unwrap_or_default())
            {
                // The startup camera aims slightly above the cube's origin.
                let forward = [-0.6515582, 0.6141704, -0.4452714];
                factory_point(
                    w,
                    h,
                    std::array::from_fn(|i| FACTORY_CAMERA_M[i] + forward[i] * 11.269),
                )
            } else {
                centre
            };
            pending.push((layer.clone(), pos, target));
        }
    }
    // Direct sets, not apply_edit: a new camera and light are both selected,
    // and an edit would copy one position onto every selected layer.
    for (layer, pos, target) in pending {
        let value = |v: [f64; 3]| json!({"type": "vec3", "value": v});
        cx.invoke_with(
            "attr.set",
            json!({"path": layer, "attr": "transform:position", "value": value(pos)}),
        );
        cx.invoke_with(
            "attr.set",
            json!({"path": layer, "attr": "transform:point_of_interest", "value": value(target)}),
        );
    }
    if saw_camera && saw_light {
        ctx.data_mut(|d| d.insert_temp(Id::new(PLACED), true));
    }
}

fn ensure_cast(ctx: &Context, cx: &mut PanelContext<'_>, comp: &Option<PrimPath>) {
    if ctx.data(|d| d.get_temp::<bool>(Id::new(CAST)).unwrap_or(false)) {
        return;
    }
    let Some(comp) = comp else { return };
    let layers = query::comp_layers(cx.stage, comp);
    if layers.is_empty() {
        return;
    }
    let kind_of = |layer: &PrimPath| query::layer_kind(cx.stage, layer).unwrap_or_default();
    let has_camera = layers.iter().any(|layer| kind_of(layer) == "camera");
    let has_light = layers.iter().any(|layer| kind_of(layer) == "light");
    ctx.data_mut(|d| d.insert_temp(Id::new(CAST), true));
    if has_camera && has_light {
        return;
    }
    if !has_camera {
        cx.invoke_with(
            "layer.create",
            json!({"comp": comp, "kind": "camera", "name": "Camera", "index": 0}),
        );
    }
    if !has_light {
        cx.invoke_with(
            "layer.create",
            json!({"comp": comp, "kind": "light", "name": "Light", "index": 0}),
        );
    }
    common::session(cx.resources)
        .lock()
        .expect(crate::session::Pending::NewLayers {
            before: layers,
            comp: comp.clone(),
        });
}

fn near(a: [f64; 3], b: [f64; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 2.0)
}

/// Blender metres (X, Y, Z up) to comp pixels (Y down, Z depth).
fn factory_point(width: f64, height: f64, metres: [f64; 3]) -> [f64; 3] {
    let ppm = super::units::DEFAULT_PPM;
    [
        width / 2.0 + metres[0] * ppm,
        height / 2.0 - metres[2] * ppm,
        metres[1] * ppm,
    ]
}

fn show_factory(ctx: &Context, cx: &mut PanelContext<'_>) {
    let session = common::session(cx.resources);
    let active = {
        let mut s = session.lock();
        s.sync(cx.stage);
        s.active_comp.clone()
    };
    if let Some(factory) = find_factory(cx) {
        if active.as_ref() != Some(&factory) {
            remember(ctx, active);
            common::session(cx.resources).lock().open_comp(&factory);
        }
        return;
    }
    let Some(active) = active else { return };
    if !is_orbit(cx, &active) {
        return;
    }
    if ctx.data(|d| d.get_temp::<bool>(Id::new(FACTORY_MAKING)).unwrap_or(false)) {
        return;
    }
    remember(ctx, Some(active));
    ctx.data_mut(|d| d.insert_temp(Id::new(FACTORY_MAKING), true));
    let before = query::comps(cx.stage);
    common::session(cx.resources)
        .lock()
        .expect(crate::session::Pending::NewComps {
            before,
            queue: false,
        });
    cx.invoke_with(
        "comp.create",
        json!({"name": "Scene", "width": 1920, "height": 1080}),
    );
}

fn find_factory(cx: &PanelContext<'_>) -> Option<PrimPath> {
    query::comps(cx.stage).into_iter().find(|comp| {
        let name = query::display_name_of(cx.stage, comp);
        name == "Scene" || name == "场景"
    })
}

fn is_orbit(cx: &PanelContext<'_>, comp: &PrimPath) -> bool {
    if query::display_name_of(cx.stage, comp) == "Orbit" {
        return true;
    }
    query::comp_layers(cx.stage, comp).iter().any(|layer| {
        matches!(
            query::display_name_of(cx.stage, layer).as_str(),
            "Title" | "Backdrop" | "Orbit"
        )
    })
}

fn remember(ctx: &Context, comp: Option<PrimPath>) {
    let Some(comp) = comp else { return };
    if ctx.data(|d| d.get_temp::<String>(Id::new(RETURNED)).is_some()) {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(Id::new(RETURNED), comp.as_str().to_owned()));
}

/// Put back the comp the Blender face replaced. Once.
pub fn restore(ctx: &Context, cx: &mut PanelContext<'_>) {
    let Some(path) = ctx.data_mut(|d| d.remove_temp::<String>(Id::new(RETURNED))) else {
        return;
    };
    let Ok(comp) = PrimPath::new(&path) else {
        return;
    };
    if query::comp_info(cx.stage, &comp).is_some() {
        common::session(cx.resources).lock().open_comp(&comp);
    }
}

fn pick_cube(ctx: &Context, cx: &PanelContext<'_>, comp: &Option<PrimPath>) {
    if !ctx.data(|d| d.get_temp::<bool>(Id::new(PICK)).unwrap_or(false)) {
        return;
    }
    let Some(comp) = comp else { return };
    let layers = query::comp_layers(cx.stage, comp);
    let cube = layers.iter().find(|layer| {
        query::layer_kind(cx.stage, layer).as_deref() == Some("mesh")
            || query::display_name_of(cx.stage, layer) == "Cube"
    });
    if let Some(cube) = cube {
        common::session(cx.resources).lock().selected_layers = vec![cube.clone()];
        ctx.data_mut(|d| d.insert_temp(Id::new(PICK), false));
    }
}

/// English data names of the default objects, shown with Blender's glossary.
pub fn object_label(name: &str) -> String {
    match name {
        "Cube" => tr("Cube").to_owned(),
        "Camera" => tr("Camera").to_owned(),
        "Light" => super::text("Light object"),
        other => other.to_owned(),
    }
}

pub fn enabled(stage: &bae_model::Stage, layer: &PrimPath) -> bool {
    stage
        .prim(layer)
        .and_then(|p| p.value("enabled"))
        .and_then(|v| match v {
            bae_model::Value::Bool(on) => Some(*on),
            _ => None,
        })
        .unwrap_or(true)
}

pub fn render_hidden(ctx: &Context) -> Vec<String> {
    ctx.data(|d| d.get_temp(Id::new("blend.render_hide")).unwrap_or_default())
}

pub fn toggle_render(ctx: &Context, path: &str) {
    let mut hidden = render_hidden(ctx);
    if let Some(i) = hidden.iter().position(|p| p == path) {
        hidden.remove(i);
    } else {
        hidden.push(path.to_owned());
    }
    ctx.data_mut(|d| d.insert_temp(Id::new("blend.render_hide"), hidden));
}

/// Shelf tool the user last clicked (the AE tool enum overlaps select and move).
pub fn shelf(ctx: &Context) -> u8 {
    ctx.data(|d| d.get_temp(Id::new("blend.tool")).unwrap_or(0))
}

pub fn set_shelf(ctx: &Context, tool: u8) {
    ctx.data_mut(|d| d.insert_temp(Id::new("blend.tool"), tool));
}
