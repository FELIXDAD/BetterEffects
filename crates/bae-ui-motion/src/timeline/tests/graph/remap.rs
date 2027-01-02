//! Edit the two keys created by Enable Time Remapping through the graph.

use super::*;
use crate::graph::GraphType;

const REMAP: &str = "time_remap";

fn remapped() -> H {
    let mut h = H::new();
    let source = h.run(
        "comp.create",
        json!({"width":64,"height":36,"fps":30,"duration":4*SEC}),
    );
    h.layer = path(
        &h.run(
            "layer.create",
            json!({"comp":h.comp,"kind":"pre_comp","source":source["path"]}),
        )["path"],
    );
    h.run(
        "layer.time_remap",
        json!({"layers":[h.layer],"enabled":true}),
    );
    h
}

#[test]
fn remap_pen_adds_source_time_in_both_graphs() {
    for mode in [GraphType::Value, GraphType::Speed] {
        let mut h = remapped();
        let tools = crate::tools::SharedTools::default();
        tools.lock().set(crate::tools::Tool::Pen);
        h.resources.insert(tools);
        let mut tl = h.graph();
        tl.graph_editor().settings.graph_type = mode;
        h.frame(&mut tl, vec![], Modifiers::NONE);
        let a = key_pos(&mut tl, &h.key(REMAP, 0.), 0);
        let b = key_pos(&mut tl, &h.key(REMAP, 4.), 0);
        let r = h.click(&mut tl, a.lerp(b, 0.75), Modifiers::NONE);
        assert_eq!(r.invocations.len(), 1);
        h.apply(&r);
        assert_eq!(
            h.spec(REMAP).keyframes[&Time(3 * SEC)].value,
            Value::Time(Time(3 * SEC))
        );
        assert_eq!(h.session().lock().selected_keys, [h.key(REMAP, 3.)]);
        h.undo();
        assert_eq!(h.spec(REMAP).keyframes.len(), 2);
    }
}

#[test]
fn remap_speed_has_seconds_per_second_and_alt_converts_a_key() {
    let mut h = remapped();
    h.painted_text = Some(Vec::new());
    let mut tl = h.graph();
    tl.graph_editor().settings.graph_type = GraphType::Speed;
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let secs = bae_ui::tr("sec");
    assert!(
        h.painted_text
            .as_ref()
            .unwrap()
            .iter()
            .any(|(s, _)| s.ends_with(&format!("{secs}/{secs}")))
    );
    let end = h.key(REMAP, 4.);
    let at = key_pos(&mut tl, &end, 0);
    let r = h.click(&mut tl, at, alt());
    assert_eq!(r.invocations.len(), 1);
    h.apply(&r);
    assert_eq!(
        h.spec(REMAP).keyframes[&end.time].interp_in,
        Interpolation::Bezier
    );
    h.undo();
    assert_eq!(
        h.spec(REMAP).keyframes[&end.time].interp_in,
        Interpolation::Linear
    );
}

#[test]
fn remap_transform_box_changes_source_values_and_playback_rates() {
    let mut h = remapped();
    let keys = [h.key(REMAP, 0.), h.key(REMAP, 4.)];
    h.session().lock().selected_keys = keys.to_vec();
    let mut tl = h.graph();
    for mode in [GraphType::Value, GraphType::Speed] {
        if mode == GraphType::Speed {
            h.run("key.ease", json!({"keys":[keys[1]],"mode":"ease_in"}));
        }
        let before = h.spec(REMAP);
        tl.graph_editor().settings.graph_type = mode;
        h.frame(&mut tl, vec![], Modifiers::NONE);
        let b = tl.graph_editor().last.selection_box.unwrap();
        let top = b.center_top() - vec2(0., 4.);
        let r = h.drag(
            &mut tl,
            top,
            top + vec2(0., b.height() * 0.25),
            Modifiers::NONE,
        );
        assert_eq!(r.invocations.len(), 1);
        h.apply(&r);
        let after = h.spec(REMAP);
        if mode == GraphType::Value {
            let time = after.keyframes[&keys[1].time].value.as_time().unwrap();
            assert!((time.as_seconds() - 3.).abs() < 0.01);
        } else {
            assert!((after.keyframes[&Time::ZERO].ease_out[0].speed - 0.75).abs() < 0.01);
            assert_eq!(
                after.keyframes[&keys[1].time].value,
                Value::Time(keys[1].time)
            );
        }
        h.undo();
        assert_eq!(h.spec(REMAP), before);
    }
}

#[test]
fn remap_edit_value_uses_the_clicked_key_even_away_from_the_playhead() {
    for (mode, original, input) in [
        ("timecode", "0:00:04:00", "0:00:02:08"),
        ("frames", "00120", "68"),
    ] {
        let mut h = remapped();
        h.run(
            "project.set_settings",
            json!({"time_display": mode, "frame_count": "start_0"}),
        );
        let before = h.spec(REMAP);
        let mut tl = h.graph();
        let end = h.key(REMAP, 4.);
        let at = key_pos(&mut tl, &end, 0);
        h.click(&mut tl, at, Modifiers::NONE);
        h.click(&mut tl, at, Modifiers::NONE);
        {
            let session = h.session();
            let mut s = session.lock();
            let Some(crate::timeline::KeyDialog::TimeRemap { key, text }) = &mut s.key_dialog
            else {
                panic!("Time Remap dialog missing");
            };
            assert_eq!(*key, end);
            assert_eq!(text.as_str(), original);
            *text = input.into();
        }
        h.frame(&mut tl, vec![], Modifiers::NONE);
        let r = h.frame(&mut tl, vec![press(egui::Key::Enter)], Modifiers::NONE);
        assert_eq!(r.invocations.len(), 1);
        h.apply(&r);
        assert_eq!(
            h.spec(REMAP).keyframes[&end.time].value,
            Value::Time(Time(68 * SEC / 30))
        );
        h.undo();
        assert_eq!(h.spec(REMAP), before);
    }
}

#[test]
fn remap_graph_ease_buttons_and_new_key_handles_use_time_values() {
    let mut h = remapped();
    let mut tl = h.graph();
    let key = h.key(REMAP, 2.);
    let mid = pos2(x_of(&tl, 2.), vaxis(&mut tl, REMAP).y(2.));
    let r = h.click(&mut tl, mid, cmd());
    h.apply(&r);
    let linear = h.spec(REMAP);
    for (name, incoming, outgoing) in [
        ("Easy Ease In", true, false),
        ("Easy Ease Out", false, true),
        ("Easy Ease", true, true),
    ] {
        h.frame(&mut tl, vec![], Modifiers::NONE);
        let button = button_rect(&mut tl, name);
        let r = h.click(&mut tl, button.center(), Modifiers::NONE);
        h.apply(&r);
        let eased = h.spec(REMAP);
        let k = &eased.keyframes[&key.time];
        assert_eq!(k.interp_in == Interpolation::Bezier, incoming);
        assert_eq!(k.interp_out == Interpolation::Bezier, outgoing);
        for mode in [GraphType::Value, GraphType::Speed] {
            tl.graph_editor().settings.graph_type = mode;
            h.frame(&mut tl, vec![], Modifiers::NONE);
            let arm = handle_pos(&mut tl, &key, outgoing);
            let to = arm + vec2(if outgoing { 16. } else { -16. }, -36.);
            let r = h.drag(&mut tl, arm, to, Modifiers::NONE);
            assert_eq!(r.invocations.len(), 1);
            h.apply(&r);
            let spec = h.spec(REMAP);
            let k = &spec.keyframes[&key.time];
            let e = if outgoing {
                k.ease_out[0]
            } else {
                k.ease_in[0]
            };
            assert!(e.influence > 34. && e.speed.abs() > 0.01);
            assert_eq!(k.value, Value::Time(Time(2 * SEC)));
            h.undo();
            assert_eq!(h.spec(REMAP), eased);
        }
        h.undo();
        assert_eq!(h.spec(REMAP), linear);
    }
}

#[test]
fn remap_drag_retimes_footage_and_nested_picture_and_sound_together() {
    use bae_anim::LayerSource;
    for nested in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let mut h = H::new();
        let file = dir.path().join("tone.wav");
        let mut wav = bae_media::wav::WavWriter::create(&file, 48_000).unwrap();
        let samples: Vec<_> = (0..4 * 48_000)
            .map(|i| [0.2 * (std::f32::consts::TAU * 440. * i as f32 / 48_000.).sin(); 2])
            .collect();
        wav.write(&samples).unwrap();
        wav.finish().unwrap();
        let import = h.run("item.import",json!({"files":[{"path":file,"attrs":{
            "duration": Value::Time(Time(4*SEC)), "has_audio": Value::Bool(true),
            "has_video": Value::Bool(true), "frame_rate": Value::FrameRate(bae_model::FrameRate::FPS_30)
        }}]}));
        let comp = if nested {
            path(
                &h.run(
                    "comp.create",
                    json!({"width":64,"height":36,"fps":30,"duration":4*SEC}),
                )["path"],
            )
        } else {
            h.comp.clone()
        };
        h.layer = path(
            &h.run(
                "layer.create",
                json!({"comp":comp,"kind":"footage","source":import["items"][0]}),
            )["path"],
        );
        if nested {
            h.layer = path(
                &h.run(
                    "layer.create",
                    json!({"comp":h.comp,"kind":"pre_comp","source":comp}),
                )["path"],
            );
        }
        h.run(
            "layer.time_remap",
            json!({"layers":[h.layer],"enabled":true}),
        );
        let source = |h: &H| {
            let comp = bae_anim::evaluate_comp(&h.stage, &h.comp, Time(SEC / 4)).unwrap();
            match &comp.layer(&h.layer).unwrap().source {
                LayerSource::Asset { time, .. } | LayerSource::Comp { time, .. } => *time,
                other => panic!("{other:?}"),
            }
        };
        let audio = |h: &H| {
            let mut mix = bae_media::mix::AudioMix::from_stage(&h.stage, &h.comp);
            let mut out = vec![[0f32; 2]; 4800];
            mix.render(12_000, 48_000, &mut out).unwrap();
            out
        };
        let before = h.spec(REMAP);
        let heard = audio(&h);
        let cycles = |samples: &[[f32; 2]]| {
            samples
                .windows(2)
                .filter(|s| s[0][0] <= 0. && s[1][0] > 0.)
                .count()
        };
        assert!((43..=45).contains(&cycles(&heard)));
        assert_eq!(source(&h), Time(SEC / 4));
        let end = before.keyframes.last_key_value().unwrap().0.as_seconds();
        let mut tl = h.graph();
        let from = key_pos(&mut tl, &h.key(REMAP, end), 0);
        let to = pos2(x_of(&tl, end * 0.75), vaxis(&mut tl, REMAP).y(0.375 * end));
        let r = h.drag(&mut tl, from, to, Modifiers::NONE);
        assert_eq!(r.invocations.len(), 1);
        h.apply(&r);
        let spec = h.spec(REMAP);
        let (t, k) = spec.keyframes.last_key_value().unwrap();
        assert!((t.as_seconds() - end * 0.75).abs() <= 1. / 30.);
        assert!((k.value.as_time().unwrap().as_seconds() - 0.375 * end).abs() < 0.001);
        assert!((source(&h).as_seconds() - 0.125).abs() < 0.01);
        let slowed = audio(&h);
        assert!(
            (21..=23).contains(&cycles(&slowed)),
            "cycles: {}",
            cycles(&slowed)
        );
        h.undo();
        assert_eq!(h.spec(REMAP), before);
        assert_eq!(source(&h), Time(SEC / 4));
        assert_eq!(audio(&h), heard);
    }
}

#[test]
fn remap_first_speed_point_and_velocity_dialog_edit_the_outgoing_side() {
    let mut h = remapped();
    let mut tl = h.graph();
    tl.graph_editor().settings.graph_type = GraphType::Speed;
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let first = h.key(REMAP, 0.);
    let at = key_pos(&mut tl, &first, 0);
    let to = pos2(at.x, vaxis(&mut tl, REMAP).y(0.95));
    let before = h.spec(REMAP);
    let r = h.drag(&mut tl, at, to, Modifiers::NONE);
    h.apply(&r);
    let spec = h.spec(REMAP);
    let k = &spec.keyframes[&Time::ZERO];
    assert!((k.ease_out[0].speed - 0.95).abs() < 0.001);
    assert_eq!(k.value, Value::Time(Time::ZERO));
    h.undo();
    assert_eq!(h.spec(REMAP), before);
    h.session().lock().selected_keys = vec![first];
    h.action(&mut tl, Invocation::new(crate::actions::ids::KEY_VELOCITY));
    {
        let session = h.session();
        let mut s = session.lock();
        let Some(crate::timeline::KeyDialog::Velocity(d)) = &mut s.key_dialog else {
            panic!("Keyframe Velocity missing");
        };
        assert_eq!(d.ease_out[0].speed, 1.);
        d.ease_out[0] = bae_model::Ease {
            speed: 1.75,
            influence: 65.,
        };
        d.continuous = false;
    }
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let r = h.frame(&mut tl, vec![press(egui::Key::Enter)], Modifiers::NONE);
    h.apply(&r);
    let spec = h.spec(REMAP);
    assert_eq!(spec.keyframes[&Time::ZERO].ease_out[0].speed, 1.75);
    assert_eq!(spec.keyframes[&Time::ZERO].ease_out[0].influence, 65.);
    h.undo();
    assert_eq!(h.spec(REMAP), before);
}

/// Dense playback-rate graph including sampling, picking, the live preview and tessellation.
#[test]
#[ignore = "benchmark"]
fn graph_remap_frame_cost_600() {
    let mut h = remapped();
    h.tessellate = true;
    for i in 1..599 {
        let t = Time::from_seconds(f64::from(i) / 150.);
        h.run(
            "attr.set_at",
            json!({
                "path": h.layer, "attr": REMAP, "time": t, "value": Value::Time(t), "exact": true
            }),
        );
    }
    let mut tl = h.graph();
    tl.graph_editor().settings.graph_type = crate::graph::GraphType::Speed;
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert_eq!(h.spec(REMAP).keyframes.len(), 600);
    let from = key_pos(&mut tl, &h.key(REMAP, 2.), 0);
    h.frame(&mut tl, vec![Event::PointerMoved(from)], Modifiers::NONE);
    for drag in [false, true] {
        if drag {
            h.frame(
                &mut tl,
                vec![button(from, true, Modifiers::NONE)],
                Modifiers::NONE,
            );
        }
        let mut frames = Vec::new();
        for i in 0..210 {
            let at = from + vec2(0., -10. - (i % 30) as f32);
            let start = std::time::Instant::now();
            h.frame(&mut tl, vec![Event::PointerMoved(at)], Modifiers::NONE);
            if i >= 30 {
                frames.push(start.elapsed());
            }
        }
        if drag {
            assert!(h.session().lock().key_preview.is_some());
            let r = h.frame(
                &mut tl,
                vec![button(from - vec2(0., 39.), false, Modifiers::NONE)],
                Modifiers::NONE,
            );
            assert_eq!(r.invocations.len(), 1);
        }
        frames.sort_unstable();
        let ms = |i: usize| frames[i].as_secs_f64() * 1000.;
        eprintln!(
            "PERF 600 drag={drag} p50={:.3} p95={:.3} ms/frame",
            ms(90),
            ms(171)
        );
    }
}

/// Compare the actual row text with the precomp source time while dragging,
/// on mouse-up, and once the edit has been applied to the stage.
#[test]
fn remap_row_tracks_the_picture_during_and_after_graph_edits() {
    fn read(h: &H) -> (String, String) {
        let mut eval = bae_anim::Evaluator::new();
        eval.set_overrides(h.session().lock().live_overrides(&h.stage));
        let comp = eval.evaluate_comp(&h.stage, &h.comp, Time(SEC)).unwrap();
        let bae_anim::LayerSource::Comp { time, .. } = &comp.layer(&h.layer).unwrap().source else {
            panic!("missing precomp");
        };
        let rate = query::comp_info(&h.stage, &h.comp).unwrap().frame_rate;
        let expected = bae_ui::widgets::timecode(rate.time_to_frame(*time), rate.as_f64());
        let texts = h.painted_text.as_ref().unwrap();
        let y = texts
            .iter()
            .find(|(t, _)| t == bae_ui::tr("Time Remap"))
            .unwrap()
            .1
            .center()
            .y;
        let row = texts
            .iter()
            .find(|(t, r)| t.contains(':') && (r.center().y - y).abs() < 4.)
            .unwrap();
        (row.0.clone(), expected)
    }

    let mut readings = Vec::new();
    for mode in [GraphType::Value, GraphType::Speed] {
        let mut h = H::new();
        h.comp = path(
            &h.run(
                "comp.create",
                json!({"width":400, "height":300, "fps":25, "duration":6*SEC}),
            )["path"],
        );
        let src = h.run(
            "comp.create",
            json!({"width":400, "height":300, "fps":25, "duration":4*SEC}),
        );
        h.layer = path(
            &h.run(
                "layer.create",
                json!({"comp":h.comp, "kind":"pre_comp", "source":src["path"]}),
            )["path"],
        );
        h.run(
            "layer.time_remap",
            json!({"layers":[h.layer],"enabled":true}),
        );
        let info = query::comp_info(&h.stage, &h.comp).unwrap();
        {
            let session = h.session();
            let mut s = session.lock();
            s.open_comp(&h.comp);
            s.reveal
                .insert(h.layer.clone(), crate::session::Reveal::Animated);
            s.set_time(&info, Time(SEC));
        }
        h.painted_text = Some(Vec::new());
        let mut tl = h.graph();
        tl.graph_editor().settings.graph_type = mode;
        let mods = Modifiers::NONE;
        h.frame(&mut tl, vec![], mods);
        assert_eq!(read(&h), ("0:00:01:00".into(), "0:00:01:00".into()));
        let from = key_pos(&mut tl, &h.key("time_remap", 4.), 0);
        let va = vaxis(&mut tl, "time_remap");
        let to = if mode == GraphType::Value {
            pos2(x_of(&tl, 3.32), va.y(2.56))
        } else {
            pos2(from.x, va.y(1.09))
        };
        h.frame(&mut tl, vec![Event::PointerMoved(from)], mods);
        h.frame(&mut tl, vec![button(from, true, mods)], mods);
        for i in 1..=4 {
            h.frame(
                &mut tl,
                vec![Event::PointerMoved(from.lerp(to, i as f32 / 4.))],
                mods,
            );
        }
        h.frame(&mut tl, vec![], mods);
        let drag = read(&h);
        let requests = h.frame(&mut tl, vec![button(to, false, mods)], mods);
        let release = read(&h);
        h.apply(&requests);
        h.frame(&mut tl, vec![], mods);
        let after = read(&h);
        let source = query::sample_attr(&h.stage, &h.layer, "time_remap", Time(SEC))
            .unwrap()
            .as_time()
            .unwrap();
        println!(
            "{mode:?} (row, picture) drag={drag:?} release={release:?} after={after:?} sampled={source:?}"
        );
        let sampled = bae_ui::widgets::timecode(
            info.frame_rate.time_to_frame(source),
            info.frame_rate.as_f64(),
        );
        if mode == GraphType::Value {
            assert_eq!(sampled, "0:00:00:19");
        }
        assert_ne!(sampled, "0:00:01:00");
        assert_eq!(after.1, sampled);
        readings.extend([drag, release, after]);
    }
    for (row, picture) in readings {
        assert_eq!(
            row, picture,
            "the time remap row must follow the displayed picture"
        );
    }
}
