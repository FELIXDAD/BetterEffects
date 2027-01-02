//! Editable starter project for a normal launch of the preview only.
//! Generate it in the new, untitled document. No source path, cache asset
//! or on-disk project is needed for either the artwork or the animation.
use super::{Document, Invocation, Outcome};
use bae_model::{PrimPath, Time};
use serde_json::json;

impl Document {
    pub(crate) fn orbit(&mut self) -> anyhow::Result<Vec<(&'static str, PrimPath)>> {
        let mut run = |id: &str, params| {
            let (out, v) = self.run_with_output(&Invocation::with_params(id, params));
            match out {
                Outcome::Changed | Outcome::Unchanged => Ok(v),
                _ => anyhow::bail!("Orbit: {id} failed: {out:?}"),
            }
        };
        let drawing = run(
            "drawing.create",
            json!({"name":"Orbit","artboards":[{"size":[1280.,720.]}]}),
        )?;
        let shape = |name: &str, shape: &str, at: [f64; 2], size: [f64; 2], color: [f64; 3]| {
            json!({"kind":"shape","shape":shape,"name":name,"at":at,"size":size,
            "set":{"fill:kind":{"type":"enum","value":"color"},"fill:color":{"type":"color","value":[color[0],color[1],color[2],1.0]}}})
        };
        let mut objects = Vec::new();
        for i in 0..15 {
            let t = f64::from(i) / 14.;
            let a = t * 3.9 - 2.85;
            let s = 35. + t * 196.;
            objects.push(shape(
                "Arc",
                "ellipse",
                [640. + 412. * a.cos(), 368. + 223. * a.sin()],
                [s, s],
                [0.18 + t * 0.8, 0.78 - t * 0.48, 1. - t * 0.61],
            ));
        }
        run(
            "art.create",
            json!({"within":drawing["layer"],"objects":objects}),
        )?;
        let photo = run(
            "photo.create",
            json!({"name":"Backdrop","size":[1280,720],"background":{"color":[0.03,0.055,0.13]}}),
        )?;
        for i in 0..14 {
            let t = f64::from(i) / 14.;
            let left = i * 96;
            let y = 360 + (130. * (t * 6.28).sin()) as i32;
            run(
                "photo.fill",
                json!({"to":photo["layer"],"selection":[{"rectangle":[left,y, (left+92).min(1280),720]}],"color":[0.075+0.07*t,0.17+0.15*t,0.28+0.3*t]}),
            )?;
        }
        let comp = run(
            "comp.create",
            json!({"name":"Orbit","width":1280,"height":720,"fps":25,"duration":Time::from_seconds(5.)}),
        )?;
        let c = &comp["path"];
        for (name, src) in [("Backdrop", &photo), ("Orbit", &drawing)] {
            run(
                "layer.create",
                json!({"kind":"footage","name":name,"comp":c,"source":src["path"]}),
            )?;
        }
        run(
            "layer.create",
            json!({"kind":"text","name":"Title","comp":c,"text":"ORBIT","font_size":94,"position":[476.,409.],"color":[1.,1.,1.,1.]}),
        )?;
        // Keep the 3D subject inside the same composition as the two editable
        // documents, so all six workspaces share a single clock and selection.
        let cube = run(
            "layer.create_mesh",
            json!({
                "comp":c, "shape":"cube", "name":crate::i18n::tr("Cube")
            }),
        )?;
        let layer = &cube["path"];
        for (attr, value) in [
            (
                "mesh:base_color",
                json!({"type":"color","value":[0.18,0.69,0.98,1.]}),
            ),
            ("transform:rotation_x", json!({"type":"float","value":-24.})),
            ("mesh:width", json!({"type":"float","value":132.})),
            ("mesh:height", json!({"type":"float","value":132.})),
            ("mesh:depth", json!({"type":"float","value":132.})),
        ] {
            run("attr.set", json!({"path":layer,"attr":attr,"value":value}))?;
        }
        for (seconds, x, y, angle) in [
            (0., 610., 534., 32.),
            (1.25, 460., 495., 122.),
            (2.5, 610., 534., 212.),
            (3.75, 760., 495., 302.),
            (5., 610., 534., 392.),
        ] {
            for (attr, value) in [
                (
                    "transform:rotation_y",
                    json!({"type":"float","value":angle}),
                ),
                (
                    "transform:position",
                    json!({"type":"vec3","value":[x,y,0.]}),
                ),
            ] {
                run(
                    "key.set",
                    json!({"path":layer,"attr":attr,"time":Time::from_seconds(seconds),
                "keyframe":{"value":value}}),
                )?;
            }
        }
        let seq = run(
            "sequence.create",
            json!({"name":"Orbit","width":1280,"height":720,"frame_rate":{"num":25,"den":1}}),
        )?;
        let clip = run(
            "clip.place",
            json!({"source":c,"at":0,"video":seq["video_tracks"][0],"source_in":0,"source_out":Time::from_seconds(5.)}),
        )?;
        run(
            "effect.apply",
            json!({"layers":[clip["clips"][0]],"match_name":"ADBE Lumetri"}),
        )?;

        let mut views = Vec::new();
        for (key, path) in [
            ("motion", layer),
            ("draw", &drawing["path"]),
            ("photo", &photo["path"]),
            ("edit", &seq["sequence"]),
            ("edit", &clip["clips"][0]),
        ] {
            views.push((key, serde_json::from_value(path.clone())?));
        }
        // Only the user's changes should appear in Undo and the close prompt.
        self.clear_undo();
        self.mark_saved();
        self.mark_versions_saved();
        Ok(views)
    }
}
