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

pub fn seed(ctx: &Context, cx: &mut PanelContext<'_>) {
    let session = common::session(cx.resources);
    let comp = {
        let mut s = session.lock();
        s.sync(cx.stage);
        s.active_comp.clone()
    };
    if ctx.data(|d| d.get_temp::<bool>(Id::new(SEEDED)).unwrap_or(false)) {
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

fn pick_cube(ctx: &Context, cx: &mut PanelContext<'_>, comp: &Option<PrimPath>) {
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
