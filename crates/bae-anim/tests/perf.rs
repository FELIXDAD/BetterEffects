//! Performance budget (acceptance: 1000 keyframed layers, one frame < 2 ms without
//! expressions).
//!
//! `cargo test --release -p bae-anim --test perf -- --nocapture`. The budget is only
//! asserted in release builds; debug builds just print the timing.

use std::time::Instant;

use bae_anim::Evaluator;
use bae_model::{
    AttrSpec, AuthorId, Ease, Interpolation, Keyframe, Op, PrimPath, PrimType, Stage, Time, Value,
};

fn p(s: &str) -> PrimPath {
    PrimPath::new(s).unwrap()
}

fn bezier(v: impl Into<Value>, dims: usize) -> Keyframe {
    Keyframe {
        interp_in: Interpolation::Bezier,
        interp_out: Interpolation::Bezier,
        ease_in: vec![Ease::default(); dims],
        ease_out: vec![Ease::default(); dims],
        ..Keyframe::linear(v)
    }
}

fn spatial(v: [f64; 3], tangent: [f64; 3]) -> Keyframe {
    Keyframe {
        spatial_in: Some([-tangent[0], -tangent[1], -tangent[2]]),
        spatial_out: Some(tangent),
        ..bezier(v, 1)
    }
}

fn build(n: usize) -> Stage {
    let mut stage = Stage::new();
    stage
        .transact(&AuthorId::new("user:test").unwrap(), "build", |tx| {
            let mut create = |path: &str, t: PrimType| {
                tx.apply(Op::CreatePrim {
                    path: p(path),
                    specifier: Default::default(),
                    prim_type: Some(t),
                    index: None,
                })
            };
            create("/comps", PrimType::FOLDER)?;
            create("/comps/main", PrimType::COMP)?;
            create("/comps/main/layers", PrimType::FOLDER)?;
            for i in 0..n {
                create(&format!("/comps/main/layers/l{i}"), PrimType::LAYER)?;
            }
            for i in 0..n {
                let lp = p(&format!("/comps/main/layers/l{i}"));
                let mut set = |attr: &str, spec: AttrSpec| {
                    tx.apply(Op::SetAttr {
                        path: lp.clone(),
                        attr: attr.into(),
                        spec: Some(spec),
                    })
                };
                set("kind", AttrSpec::with_value(Value::Enum("solid".into())))?;
                let o = i as f64;
                let mut pos = AttrSpec::default();
                pos.keyframes
                    .insert(Time::ZERO, spatial([o, 0.0, 0.0], [50.0, 80.0, 0.0]));
                pos.keyframes.insert(
                    Time::from_seconds(2.0),
                    spatial([o + 900.0, 600.0, 0.0], [60.0, -40.0, 0.0]),
                );
                pos.keyframes.insert(
                    Time::from_seconds(4.0),
                    spatial([o + 100.0, 900.0, 0.0], [0.0; 3]),
                );
                set("transform:position", pos)?;
                let mut scale = AttrSpec::default();
                scale
                    .keyframes
                    .insert(Time::ZERO, bezier([100.0, 100.0, 100.0], 3));
                scale
                    .keyframes
                    .insert(Time::from_seconds(3.0), bezier([50.0, 150.0, 100.0], 3));
                set("transform:scale", scale)?;
                let mut rot = AttrSpec::default();
                rot.keyframes.insert(Time::ZERO, bezier(0.0, 1));
                rot.keyframes
                    .insert(Time::from_seconds(4.0), bezier(360.0 + o, 1));
                set("transform:rotation", rot)?;
                let mut op = AttrSpec::default();
                op.keyframes.insert(Time::ZERO, Keyframe::linear(0.0));
                op.keyframes
                    .insert(Time::from_seconds(1.0), Keyframe::linear(100.0));
                set("transform:opacity", op)?;
                if i > 0 && i % 10 != 0 {
                    let parent = format!("/comps/main/layers/l{}", i - i % 10);
                    set("parent", AttrSpec::with_value(Value::PrimRef(p(&parent))))?;
                }
            }
            Ok::<_, bae_model::ModelError>(())
        })
        .unwrap();
    stage
}

#[test]
fn thousand_keyframed_layers_per_frame() {
    let stage = build(1000);
    let comp = p("/comps/main");
    let mut ev = Evaluator::new();
    let t0 = Instant::now();
    ev.evaluate_comp(&stage, &comp, Time::ZERO).unwrap();
    let compile = t0.elapsed();

    let frames = 120;
    let rate = bae_model::FrameRate::FPS_30;
    let t1 = Instant::now();
    for f in 0..frames {
        let ec = ev
            .evaluate_comp(&stage, &comp, rate.frame_to_time(f))
            .unwrap();
        assert_eq!(ec.layers.len(), 1000);
    }
    let per_frame = t1.elapsed() / frames as u32;
    println!("compile (first frame): {compile:?}; per frame: {per_frame:?}");
    if !cfg!(debug_assertions) {
        assert!(
            per_frame.as_secs_f64() < 2e-3,
            "per-frame evaluation {per_frame:?} exceeds 2 ms"
        );
    }
}

/// Expressions are outside the 2 ms budget; this prints their cost for reference
/// (100 layers, each with `wiggle` on Position and a read of the layer above on Rotation).
#[test]
fn expressions_per_frame() {
    let mut stage = build(100);
    stage
        .transact(&AuthorId::new("user:test").unwrap(), "exprs", |tx| {
            for i in 0..100 {
                let lp = p(&format!("/comps/main/layers/l{i}"));
                for (attr, src) in [
                    ("transform:position", "wiggle(2, 30)".to_owned()),
                    (
                        "transform:rotation",
                        if i == 0 {
                            "time * 10".to_owned()
                        } else {
                            "thisComp.layer(index - 1).rotation + 1".to_owned()
                        },
                    ),
                ] {
                    tx.apply(Op::SetExpression {
                        path: lp.clone(),
                        attr: attr.into(),
                        expression: Some(bae_model::Expression::new(src)),
                    })?;
                }
            }
            Ok::<_, bae_model::ModelError>(())
        })
        .unwrap();
    let comp = p("/comps/main");
    let mut ev = Evaluator::new();
    ev.evaluate_comp(&stage, &comp, Time::ZERO).unwrap();
    let frames = 30;
    let t = Instant::now();
    for f in 0..frames {
        let ec = ev
            .evaluate_comp(&stage, &comp, bae_model::FrameRate::FPS_30.frame_to_time(f))
            .unwrap();
        assert!(ec.errors.is_empty(), "{:?}", ec.errors);
    }
    println!(
        "100 layers × 2 expressions: {:?} per frame",
        t.elapsed() / frames as u32
    );
}

/// The 4K shapes benchmark's evaluation (#386): 1000 layers, each spinning with
/// the expression `time*1000` on Rotation. Target: ≤ 3 ms per frame on a 5090
/// host. `cargo test --release -p bae-anim --test perf thousand_expression -- --nocapture`.
#[test]
fn thousand_expression_layers_per_frame() {
    let mut stage = build(1000);
    stage
        .transact(&AuthorId::new("user:test").unwrap(), "exprs", |tx| {
            for i in 0..1000 {
                tx.apply(Op::SetExpression {
                    path: p(&format!("/comps/main/layers/l{i}")),
                    attr: "transform:rotation".into(),
                    expression: Some(bae_model::Expression::new("time*1000")),
                })?;
            }
            Ok::<_, bae_model::ModelError>(())
        })
        .unwrap();
    let comp = p("/comps/main");
    let mut ev = Evaluator::new();
    ev.evaluate_comp(&stage, &comp, Time::ZERO).unwrap();
    let frames = 60;
    let t = Instant::now();
    for f in 0..frames {
        let ec = ev
            .evaluate_comp(&stage, &comp, bae_model::FrameRate::FPS_30.frame_to_time(f))
            .unwrap();
        assert!(ec.errors.is_empty(), "{:?}", ec.errors);
    }
    println!(
        "1000 layers × time*1000: {:?} per frame",
        t.elapsed() / frames as u32
    );
}

/// The evaluation half of the 4K shapes benchmark (`bae-vector/benches/shapes.rs`):
/// 1000 shape layers, each a group with a rectangle or star and a fill, spinning
/// with `time*1000`.
/// `cargo test --release -p bae-anim --test perf thousand_shape_layers -- --nocapture`.
#[test]
fn thousand_shape_layers_per_frame() {
    let n = 1000;
    let mut stage = Stage::new();
    stage
        .transact(&AuthorId::new("user:test").unwrap(), "build", |tx| {
            let mut create = |path: &str, t: PrimType| {
                tx.apply(Op::CreatePrim {
                    path: p(path),
                    specifier: Default::default(),
                    prim_type: Some(t),
                    index: None,
                })
            };
            create("/comps", PrimType::FOLDER)?;
            create("/comps/main", PrimType::COMP)?;
            create("/comps/main/layers", PrimType::FOLDER)?;
            for i in 0..n {
                let l = format!("/comps/main/layers/l{i}");
                create(&l, PrimType::LAYER)?;
                create(&format!("{l}/contents"), PrimType::FOLDER)?;
                create(&format!("{l}/contents/group"), PrimType::SHAPE_GROUP)?;
                if i % 2 == 0 {
                    create(&format!("{l}/contents/group/rect"), PrimType::RECT)?;
                } else {
                    create(&format!("{l}/contents/group/star"), PrimType::STAR)?;
                }
                create(&format!("{l}/contents/group/fill"), PrimType::FILL)?;
            }
            for i in 0..n {
                let l = format!("/comps/main/layers/l{i}");
                let mut set = |path: &str, attr: &str, spec: AttrSpec| {
                    tx.apply(Op::SetAttr {
                        path: p(path),
                        attr: attr.into(),
                        spec: Some(spec),
                    })
                };
                set(
                    &l,
                    "kind",
                    AttrSpec::with_value(Value::Enum("shape".into())),
                )?;
                let o = i as f64;
                set(
                    &l,
                    "transform:position",
                    AttrSpec::with_value(Value::Vec3([
                        o % 40.0 * 96.0,
                        (o / 40.0).floor() * 86.0,
                        0.0,
                    ])),
                )?;
                set(
                    &l,
                    "transform:rotation",
                    AttrSpec {
                        value: Some(Value::Float(0.0)),
                        expression: Some(bae_model::Expression::new("time*1000")),
                        ..Default::default()
                    },
                )?;
                if i % 2 == 0 {
                    set(
                        &format!("{l}/contents/group/rect"),
                        "size",
                        AttrSpec::with_value(Value::Vec2([80.0, 50.0])),
                    )?;
                }
                let c = o / n as f64;
                set(
                    &format!("{l}/contents/group/fill"),
                    "color",
                    AttrSpec::with_value(Value::Color([c, 1.0 - c, 0.5, 1.0])),
                )?;
            }
            Ok::<_, bae_model::ModelError>(())
        })
        .unwrap();
    let comp = p("/comps/main");
    let mut ev = Evaluator::new();
    ev.evaluate_comp(&stage, &comp, Time::ZERO).unwrap();
    let frames: i64 = std::env::var("FRAMES")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(120);
    let t = Instant::now();
    for f in 0..frames {
        let ec = ev
            .evaluate_comp(&stage, &comp, bae_model::FrameRate::FPS_30.frame_to_time(f))
            .unwrap();
        assert!(ec.errors.is_empty(), "{:?}", ec.errors);
    }
    println!(
        "1000 shape layers × time*1000: {:?} per frame",
        t.elapsed() / frames as u32
    );
}

/// Audio Amplitude (3 minutes @ 60 fps = 10,800 keyframes × 3 channels)
/// referenced by expressions on other layers (#2542).
#[test]
fn audio_amplitude_keyframes_and_expression_reads() {
    let rate = bae_model::FrameRate::FPS_60;
    let keys = 10_800i64;
    let mut stage = Stage::new();
    let create = |tx: &mut bae_model::Transaction<'_>, path: &str, t: PrimType| {
        tx.apply(Op::CreatePrim {
            path: p(path),
            specifier: Default::default(),
            prim_type: Some(t),
            index: None,
        })
    };
    stage
        .transact(&AuthorId::new("user:test").unwrap(), "audio_amp", |tx| {
            create(tx, "/comps", PrimType::FOLDER)?;
            create(tx, "/comps/main", PrimType::COMP)?;
            tx.apply(Op::SetAttr {
                path: p("/comps/main"),
                attr: "frame_rate".into(),
                spec: Some(AttrSpec::with_value(Value::FrameRate(rate))),
            })?;
            tx.apply(Op::SetAttr {
                path: p("/comps/main"),
                attr: "duration".into(),
                spec: Some(AttrSpec::with_value(Value::Time(Time::from_seconds(180.0)))),
            })?;
            create(tx, "/comps/main/layers", PrimType::FOLDER)?;
            // Audio Amplitude null layer with 3 Slider Control effects, 10,800 keys each.
            create(tx, "/comps/main/layers/audio", PrimType::LAYER)?;
            tx.apply(Op::SetAttr {
                path: p("/comps/main/layers/audio"),
                attr: "kind".into(),
                spec: Some(AttrSpec::with_value(Value::Enum("null".into()))),
            })?;
            tx.apply(Op::SetAttr {
                path: p("/comps/main/layers/audio"),
                attr: "name".into(),
                spec: Some(AttrSpec::with_value(Value::String(
                    "Audio Amplitude".into(),
                ))),
            })?;
            create(tx, "/comps/main/layers/audio/effects", PrimType::FOLDER)?;
            for (slug, name) in [
                ("left", "Left Channel"),
                ("right", "Right Channel"),
                ("both", "Both Channels"),
            ] {
                let fx = format!("/comps/main/layers/audio/effects/{slug}");
                create(tx, &fx, PrimType::EFFECT)?;
                tx.apply(Op::SetAttr {
                    path: p(&fx),
                    attr: "name".into(),
                    spec: Some(AttrSpec::with_value(Value::String(name.into()))),
                })?;
                tx.apply(Op::SetAttr {
                    path: p(&fx),
                    attr: "match_name".into(),
                    spec: Some(AttrSpec::with_value(Value::String(
                        "ADBE Slider Control".into(),
                    ))),
                })?;
                let mut spec = AttrSpec::default();
                for i in 0..keys {
                    spec.keyframes.insert(
                        rate.frame_to_time(i),
                        Keyframe::linear(Value::Float((i % 50) as f64)),
                    );
                }
                tx.apply(Op::SetAttr {
                    path: p(&fx),
                    attr: "param:0001".into(),
                    spec: Some(spec),
                })?;
            }
            let exprs = [
                (
                    "transform:scale",
                    "temp = thisComp.layer(\"Audio Amplitude\").effect(\"Both Channels\")(1);\n[temp, temp]",
                ),
                (
                    "transform:opacity",
                    "thisComp.layer(\"Audio Amplitude\").effect(\"Both Channels\")(\"Slider\")",
                ),
                (
                    "transform:rotation",
                    "linear(thisComp.layer(\"Audio Amplitude\").effect(\"Both Channels\")(\"Slider\"), 0, 50, 0, 90)",
                ),
                (
                    "transform:rotation",
                    "thisComp.layer(\"Audio Amplitude\").effect(\"Both Channels\")(\"Slider\").smooth(0.2, 5)",
                ),
                (
                    "transform:rotation",
                    "thisComp.layer(\"Audio Amplitude\").effect(\"Both Channels\")(\"Slider\").nearestKey(time).value",
                ),
                (
                    "transform:rotation",
                    "thisComp.layer(\"Audio Amplitude\").effect(\"Both Channels\")(\"Slider\").loopOut()",
                ),
            ];
            for (i, (attr, src)) in exprs.iter().enumerate() {
                let lp = format!("/comps/main/layers/v{i}");
                create(tx, &lp, PrimType::LAYER)?;
                tx.apply(Op::SetAttr {
                    path: p(&lp),
                    attr: "kind".into(),
                    spec: Some(AttrSpec::with_value(Value::Enum("solid".into()))),
                })?;
                tx.apply(Op::SetExpression {
                    path: p(&lp),
                    attr: (*attr).into(),
                    expression: Some(bae_model::Expression::new(*src)),
                })?;
            }
            Ok::<_, bae_model::ModelError>(())
        })
        .unwrap();

    let comp = p("/comps/main");
    let both = p("/comps/main/layers/audio/effects/both");
    let v0 = p("/comps/main/layers/v0");
    let v5 = p("/comps/main/layers/v5");
    let mut ev = Evaluator::new();

    bae_anim::count_expressions(true);
    let t0 = Instant::now();
    let first = ev.evaluate_comp(&stage, &comp, Time::ZERO).unwrap();
    let compile = t0.elapsed();
    assert!(first.errors.is_empty(), "{:?}", first.errors);

    let frames = 30i64;
    let t1 = Instant::now();
    for f in 0..frames {
        let t = rate.frame_to_time(f * 100);
        let ec = ev.evaluate_comp(&stage, &comp, t).unwrap();
        assert!(ec.errors.is_empty(), "{:?}", ec.errors);
    }
    let eval_comp_per_frame = t1.elapsed() / frames as u32;

    let t2 = Instant::now();
    for f in 0..frames {
        let (ec, _) = ev
            .evaluate_comp_traced(&stage, &comp, rate.frame_to_time(f * 100))
            .unwrap();
        assert!(ec.errors.is_empty(), "{:?}", ec.errors);
    }
    let eval_traced_per_frame = t2.elapsed() / frames as u32;

    let t3 = Instant::now();
    for f in 0..frames {
        let frame = f * 100;
        let t = rate.frame_to_time(frame);
        let v = ev
            .evaluate_attribute(&stage, &both, "param:0001", t)
            .unwrap();
        assert_eq!(v, Value::Float((frame % 50) as f64));
    }
    let eval_attr_slider = t3.elapsed() / frames as u32;

    let t4 = Instant::now();
    for f in 0..frames {
        let frame = f * 100;
        let t = rate.frame_to_time(frame);
        let expected = (frame % 50) as f64;
        let v = ev
            .evaluate_attribute(&stage, &v0, "transform:scale", t)
            .unwrap();
        assert_eq!(v, Value::Vec3([expected, expected, 100.0]));
    }
    let eval_attr_expr = t4.elapsed() / frames as u32;

    // loopOut() past the last keyframe cycles from the start without materializing all 10,800 keys.
    let past_end = rate.frame_to_time(keys + 12);
    let looped = ev
        .evaluate_attribute(&stage, &v5, "transform:rotation", past_end)
        .unwrap();
    let wrapped_frame = ((keys + 12) as f64) % ((keys - 1) as f64);
    let expected_loop = wrapped_frame % 50.0;
    let got_loop = looped.as_f64().expect("numeric loopOut result");
    assert!(
        (got_loop - expected_loop).abs() < 0.05,
        "loopOut past end: got {got_loop}, expected ~{expected_loop}"
    );
    assert_eq!(
        ev.expression_error(&stage, &v0, "transform:scale", Time::ZERO),
        None
    );

    let counts = bae_anim::expression_counts();
    bae_anim::count_expressions(false);
    println!("compile: {compile:?}");
    println!("evaluate_comp/frame: {eval_comp_per_frame:?}");
    println!("evaluate_comp_traced/frame: {eval_traced_per_frame:?}");
    println!("evaluate_attribute (10,800-key slider)/call: {eval_attr_slider:?}");
    println!("evaluate_attribute (expr -> slider)/call: {eval_attr_expr:?}");
    for (src, compiled_n, js_n, err_n) in counts {
        println!(
            "  expr {:?}: compiled={compiled_n}, js={js_n}, err={err_n}",
            src.replace('\n', " ")
        );
    }
    if !cfg!(debug_assertions) {
        assert!(
            eval_attr_slider.as_secs_f64() < 5e-4,
            "evaluate_attribute on 10,800-key slider too slow: {eval_attr_slider:?}"
        );
        assert!(
            eval_comp_per_frame.as_secs_f64() < 2e-3,
            "evaluate_comp with audio-amplitude expressions too slow: {eval_comp_per_frame:?}"
        );
    }
}
