//! The layer styles that are not drawn on a computer without a graphics card
//! ([`bae_gpu::software_card`]): asked about before Render, as nobody looks for what is missing
//! in a finished movie.

use bae_model::effect::param_attr;
use bae_model::layer_styles::{effective_styles, without_a_card};
use bae_model::{PrimPath, Stage, Value};
use bae_motion::query;

/// The layers of `comp`, and of the comps in it, that are switched on and will lack styles in
/// the picture. None where a graphics card draws.
pub(crate) fn layers(stage: &Stage, comp: &PrimPath) -> Vec<PrimPath> {
    match bae_gpu::software_card::is_old() {
        true => lacking(stage, comp),
        false => Vec::new(),
    }
}

fn lacking(stage: &Stage, comp: &PrimPath) -> Vec<PrimPath> {
    let lacks = |layer: &PrimPath| {
        let Some(view) = stage.prim(layer) else {
            return false;
        };
        let switch = |attr: &str| view.value(attr) == Some(&Value::Bool(true));
        let on = view.value("enabled") != Some(&Value::Bool(false));
        let matte = view.value("track_matte_layer").is_some()
            && matches!(view.value("track_matte"), Some(Value::Enum(t) | Value::String(t)) if t != "none");
        on && effective_styles(stage, layer)
            .and_then(|styles| stage.prim(&styles))
            .is_some_and(|styles| {
                let param = |id| styles.value(&param_attr(id));
                without_a_card(param, matte || switch("preserve_transparency")).lacks
            })
    };
    let comps = query::with_nested_comps(stage, comp);
    let layers = comps
        .iter()
        .flat_map(|comp| query::comp_layers(stage, comp));
    layers.filter(lacks).collect()
}

#[cfg(test)]
mod tests {
    use bae_model::{AuthorId, CommandRegistry};
    use serde_json::json;

    use super::*;

    #[test]
    fn old_warp_drops_outer_glow_and_asks_before_rendering() {
        use crate::{dialogs, render_queue};
        use bae_model::{FrameRate, Time};
        use bae_render::{AnimEvaluator, CompEvaluator as _, fixture::SceneBuilder};
        use bae_ui::{PanelContext, PanelId, PanelRequests};

        // pretend_old changes the whole process. Keep other tests on their own adapter.
        const CHILD: &str = "BAE_TEST_WARP_OUTER_GLOW";
        if std::env::var_os(CHILD).is_none() {
            let out = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "styles_lacking::tests::old_warp_drops_outer_glow_and_asks_before_rendering",
                    "--exact",
                    "--nocapture",
                ])
                .env(CHILD, "1")
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&out.stdout);
            assert!(
                out.status.success() && stdout.contains("1 passed"),
                "{stdout}\n{}",
                String::from_utf8_lossy(&out.stderr)
            );
            return;
        }

        let mut b = SceneBuilder::new();
        let comp = b
            .comp("main", 64, 32, FrameRate::FPS_30, Time::ONE_SECOND)
            .unwrap();
        let layer = b
            .solid_layer(&comp, "solid", [1.; 4], [16, 16], [8., 8.])
            .unwrap();
        let styles = b.prim(&format!("{layer}/layer_styles"), "Effect").unwrap();
        b.set(
            &styles,
            "match_name",
            Value::String(bae_model::layer_styles::RENDER_ID.into()),
        )
        .unwrap();
        b.set(&styles, &param_attr(300), Value::Bool(true)).unwrap();
        let stage = b.into_stage();
        let evaluate = || {
            AnimEvaluator::new(None)
                .evaluate(&stage, &comp, Time::ZERO)
                .unwrap()
        };
        assert!(evaluate().layers[0].layer_styles.is_some());
        assert!(layers(&stage, &comp).is_empty());
        bae_gpu::software_card::pretend_old();
        let scene = evaluate();
        assert!(scene.layers[0].layer_styles.is_none());
        assert!(scene.layers[0].styles_lack);
        assert_eq!(layers(&stage, &comp), [layer]);

        let resources = bae_app::Resources::new();
        let queue = render_queue::shared(&resources);
        let dir = tempfile::tempdir().unwrap();
        queue
            .lock()
            .add(&query::comp_info(&stage, &comp).unwrap(), dir.path());
        let id = PanelId::new("render_queue");
        let author = AuthorId::new("user:a").unwrap();
        let mut requests = PanelRequests::default();
        let cx = PanelContext::new(&id, "", &stage, &author, &resources, &mut requests);
        render_queue::render(&cx);
        assert!(matches!(
            dialogs::shared(&resources).lock().open.as_ref(),
            Some(dialogs::Dialog::StylesLacking(_))
        ));
        assert!(!queue.lock().is_running());
    }

    #[test]
    fn layers_with_styles_the_old_software_card_draws_wrong() {
        let mut stage = Stage::new();
        let mut reg = CommandRegistry::with_builtins();
        bae_motion::register_commands(&mut reg);
        let who = AuthorId::new("user:a").unwrap();
        let mut run = |id: &str, params: serde_json::Value| {
            let out = reg.execute(&mut stage, &who, id, params);
            out.unwrap_or_else(|e| panic!("{id}: {e}")).output["path"].clone()
        };
        let inner = run("comp.create", json!({"name": "inner"}));
        let outer = run("comp.create", json!({"name": "outer"}));
        let mut styled = |comp: &serde_json::Value, name: &str, style: &str| {
            let layer = run(
                "layer.create",
                json!({"comp": comp, "kind": "solid", "name": name}),
            );
            run(
                "layer.styles",
                json!({"layers": [layer], "operation": "add", "style": style}),
            );
            layer
        };
        styled(&outer, "shadow", "dropShadow");
        let glow = styled(&outer, "glow", "outerGlow");
        let nested = styled(&inner, "nested", "bevelEmboss");
        let off = styled(&outer, "off", "innerGlow");
        run(
            "layer.create",
            json!({"comp": outer, "kind": "pre_comp", "source": inner}),
        );
        run(
            "layer.set_attr",
            json!({"layers": [off], "attr": "enabled", "value": {"type": "bool", "value": false}}),
        );
        let comp: PrimPath = serde_json::from_value(outer).unwrap();
        let mut found: Vec<_> = lacking(&stage, &comp).iter().map(|l| json!(l)).collect();
        found.sort_by_key(|l| l.to_string());
        let mut wanted = vec![glow, nested];
        wanted.sort_by_key(|l| l.to_string());
        assert_eq!(found, wanted);
    }
}
