//! Opt-in window capture aid. Only the preview-tour build reads input for its own window.
//! Events enter egui normally and never touch the desktop pointer or another application.
use super::{Document, Invocation, Workspace};
use egui::{Context, Event, Key, RawInput};
use serde_json::json;
use std::time::Duration;

pub(super) fn active() -> bool {
    bae_platform::is_suite() && std::env::var_os("BETTER_TOUR").is_some()
}

pub(super) fn scene(doc: &mut Document, workspace: &mut Workspace) {
    let mut run = |id: &str, params| {
        let (out, v) = doc.run_with_output(&Invocation::with_params(id, params));
        eprintln!("{id} {out:?} {v}");
        v
    };
    let drawing = run(
        "drawing.create",
        json!({"name":"Orbit","artboards":[{"size":[1280.,720.]}]}),
    );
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
    );
    let photo = run(
        "photo.create",
        json!({"name":"Backdrop","size":[1280,720],"background":{"color":[0.03,0.055,0.13]}}),
    );
    for i in 0..14 {
        let t = f64::from(i) / 14.;
        let left = i * 96;
        let y = 360 + (130. * (t * 6.28).sin()) as i32;
        run(
            "photo.fill",
            json!({"to":photo["layer"],"selection":[{"rectangle":[left,y, (left+92).min(1280),720]}],"color":[0.075+0.07*t,0.17+0.15*t,0.28+0.3*t]}),
        );
    }
    let comp = run(
        "comp.create",
        json!({"name":"Orbit","width":1280,"height":720,"fps":25}),
    );
    let c = &comp["path"];
    for (name, src) in [("Backdrop", &photo), ("Orbit", &drawing)] {
        run(
            "layer.create",
            json!({"kind":"footage","name":name,"comp":c,"source":src["path"]}),
        );
    }
    run(
        "layer.create",
        json!({"kind":"text","name":"Title","comp":c,"text":"ORBIT","font_size":94,"position":[476.,409.],"color":[1.,1.,1.,1.]}),
    );
    let seq = run(
        "sequence.create",
        json!({"name":"Orbit","width":1280,"height":720,"frame_rate":{"num":25,"den":1}}),
    );
    let clip = run(
        "clip.place",
        json!({"source":c,"at":0,"video":seq["video_tracks"][0],"source_in":0,"source_out":bae_model::Time::from_seconds(5.)}),
    );
    run(
        "effect.apply",
        json!({"layers":[clip["clips"][0]],"match_name":"ADBE Lumetri"}),
    );
    if let Some(target) = std::env::var_os("BETTER_SAMPLE") {
        let path = std::path::Path::new(&target);
        if !path.exists()
            && let Err(error) = doc.save_a_copy(path)
        {
            eprintln!("Sample project: {error:#}");
        }
    }
    for (key, path) in [
        ("motion", c),
        ("draw", &drawing["path"]),
        ("photo", &photo["path"]),
        ("edit", &seq["sequence"]),
        ("edit", &clip["clips"][0]),
    ] {
        if let Some(craft) = workspace.crafts().get(key)
            && let Ok(p) = serde_json::from_value::<bae_model::PrimPath>(path.clone())
        {
            craft.show(doc.stage(), &p, None);
        }
    }
}

pub(super) fn drive(ctx: &Context, input: &mut RawInput) {
    let Some(file) = std::env::var_os("BETTER_TOUR") else {
        return;
    };
    ctx.request_repaint_after(Duration::from_millis(32));
    let Ok(line) = std::fs::read_to_string(file) else {
        return;
    };
    let id = egui::Id::new("preview.tour");
    if ctx.data_mut(|d| {
        let last = d.get_temp_mut_or_default::<String>(id);
        if *last == line {
            return true;
        }
        *last = line.clone();
        false
    }) {
        return;
    }
    input.focused = true;
    input
        .events
        .push(Event::ModifiersChanged(Default::default()));
    let mut it = line.split_whitespace().skip(1);
    let Some(word) = it.next() else { return };
    eprintln!("input {line} viewport {:?}", ctx.content_rect());
    if matches!(word, "click" | "move" | "down" | "up") {
        let mut next = || {
            it.next()
                .and_then(|s| s.parse::<f32>().ok())
                .unwrap_or_default()
        };
        let pos = egui::pos2(next(), next());
        input.events.push(Event::PointerMoved(pos));
        if word != "move" {
            for pressed in [true, false] {
                if (word == "up" && pressed) || (word == "down" && !pressed) {
                    continue;
                }
                input.events.push(Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                });
            }
        }
        return;
    }
    let mut modifiers = egui::Modifiers::NONE;
    let key = if let Some(key) = Key::from_name(word) {
        key
    } else if let Ok(chord) = bae_ui::keymap::Chord::parse(word) {
        modifiers.alt = chord.alt;
        modifiers.command = chord.command;
        modifiers.ctrl = chord.command && !cfg!(target_os = "macos");
        modifiers.mac_cmd = chord.command && cfg!(target_os = "macos");
        modifiers.shift = chord.shift;
        chord.key
    } else {
        return;
    };
    if word.len() == 1 && word.as_bytes()[0].is_ascii_digit() {
        modifiers = egui::Modifiers::COMMAND | egui::Modifiers::ALT;
        modifiers.mac_cmd = cfg!(target_os = "macos");
    }
    input.events.push(Event::ModifiersChanged(modifiers));
    for pressed in [true, false] {
        input.events.push(Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat: false,
            modifiers,
        });
    }
}
