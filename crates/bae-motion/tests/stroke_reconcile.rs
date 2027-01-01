//! Real brush commands over independently edited replicas of one existing matte.
use bae_model::{
    AuthorId, CommandRegistry, Op, PrimPath, Project, Stage, Sublayer, SublayerId, UndoGroup,
    Value, effect::param_attr,
};
use bae_vision::{EDGE_STROKES, ROTO, SPAN, STROKE_MODES, STROKES};
use serde_json::{Value as Json, json};
use std::path::PathBuf;

const LAYER: &str = "/comps/Comp_1/layers/Solid_1";
fn effect() -> PrimPath {
    PrimPath::new(&format!("{LAYER}/effects/Matte")).unwrap()
}
fn run(stage: &mut Stage, name: &str, args: Json) -> Json {
    let mut commands = CommandRegistry::with_builtins();
    bae_motion::register_commands(&mut commands);
    bae_motion::effect::register_effect_commands(&mut commands, Default::default());
    commands
        .execute(stage, &AuthorId::system(), name, args)
        .unwrap()
        .output
}

fn set(stage: &mut Stage, path: &PrimPath, attr: &str, value: Value) {
    run(
        stage,
        "attr.set",
        json!({"path":path,"attr":attr,"value":value}),
    );
}

fn setup(stage: &mut Stage) -> PrimPath {
    let comp = run(
        stage,
        "comp.create",
        json!({"width":640,"height":360,"fps":25}),
    );
    let layer = run(
        stage,
        "layer.create",
        json!({"comp":comp["path"],"kind":"solid"}),
    );
    let layer = PrimPath::new(layer["path"].as_str().unwrap()).unwrap();
    let folder = layer.child("effects").unwrap();
    let effect = folder.child("Matte").unwrap();
    for (path, ty) in [(&folder, "Folder"), (&effect, "Effect")] {
        run(stage, "prim.create", json!({"path":path,"prim_type":ty}));
    }
    set(stage, &effect, "match_name", Value::String(ROTO.into()));
    set(
        stage,
        &effect,
        &param_attr(SPAN),
        Value::FloatList(vec![0., 0., 28_224_000.]),
    );
    effect
}

fn root(stage: &Stage) -> &Sublayer {
    stage.sublayer(&SublayerId::root()).unwrap()
}
fn read(stage: &Stage, attr: u32) -> Vec<f64> {
    let v = stage.prim(&effect()).unwrap();
    let Some(Value::FloatList(a)) = v.value(&param_attr(attr)) else {
        return Vec::new();
    };
    a.clone()
}

fn draw(stage: &mut Stage, n: i32, edge: bool) {
    run(
        stage,
        "roto.stroke",
        json!({
            "layer":LAYER,"points":[[n,25],[n+1,26]],"time":0,"radius":4+n,
            "background":n==2 && !edge, "manual":n==1 && !edge, "quick":n==2 && !edge,"refine":edge,
        }),
    );
}

fn editors<const K: usize>() -> [Stage; K] {
    let mut seed = Stage::new();
    assert_eq!(setup(&mut seed), effect());
    set(
        &mut seed,
        &effect(),
        &param_attr(STROKES),
        Value::FloatList(vec![0., 6., 50., 50., 50., 50.]),
    );
    set(
        &mut seed,
        &effect(),
        &param_attr(STROKE_MODES),
        Value::FloatList(vec![3.]),
    );
    set(
        &mut seed,
        &effect(),
        &param_attr(EDGE_STROKES),
        Value::FloatList(vec![0., 8., 52., 50., 52., 50.]),
    );
    std::array::from_fn(|i| {
        let mut stage = Stage::new();
        let delta = root(&seed).export_updates(&root(&stage).version()).unwrap();
        stage.import_updates(&SublayerId::root(), &delta).unwrap();
        root(&stage).doc().set_peer_id(100 + i as u64).unwrap();
        stage.set_names_apart(true);
        stage
    })
}

// Everyone sends before anyone receives. The two losing repairs can cross too.
fn settle(peers: &mut [Stage]) {
    for round in 0..=4 {
        let updates: Vec<Vec<_>> = peers
            .iter()
            .map(|to| {
                let vv = root(to).version();
                peers
                    .iter()
                    .filter(|from| !vv.includes_vv(&root(from).version()))
                    .map(|from| root(from).export_updates(&vv).unwrap())
                    .collect()
            })
            .collect();
        if updates.iter().all(Vec::is_empty) {
            for other in &peers[1..] {
                assert_eq!(root(&peers[0]).version(), root(other).version());
                for attr in [STROKES, STROKE_MODES, EDGE_STROKES] {
                    assert_eq!(read(&peers[0], attr), read(other, attr));
                }
            }
            eprintln!("peers={} rounds={round}", peers.len());
            return;
        }
        for (peer, blobs) in peers.iter_mut().zip(updates) {
            if !blobs.is_empty() {
                peer.import_updates_batch(&SublayerId::root(), &blobs)
                    .unwrap();
            }
        }
    }
    panic!("repairs keep being sent")
}

fn check(stage: &Stage, expected: &[i32], edge: bool) {
    let attr = if edge { EDGE_STROKES } else { STROKES };
    let values = read(stage, attr);
    let modes = read(stage, STROKE_MODES);
    assert_eq!(values.len(), 6 + 12 * expected.len());
    assert_eq!(modes.len(), if edge { 1 } else { values.len() / 6 });
    assert_eq!(modes[0], 3.);
    for &n in expected {
        let x = f64::from(n);
        let mode = match n {
            1 => bae_vision::SELECTION_BRUSH,
            2 => bae_vision::QUICK_SELECTION,
            _ => bae_vision::KEEPS_NEAR,
        };
        let r = (4. + x) * if n == 2 && !edge { -1. } else { 1. };
        let r = if edge {
            r
        } else {
            bae_vision::stroke_radius(mode, r)
        };
        let brush = [0., r, x, 25., x, 25., 0., r, x, 25., x + 1., 26.];
        let pos = values[6..]
            .as_chunks::<12>()
            .0
            .iter()
            .position(|v| *v == brush)
            .expect("missing stroke");
        if !edge {
            assert_eq!(modes[1 + 2 * pos..3 + 2 * pos], [mode; 2]);
        }
    }
}

#[test]
fn two_and_refine_edge() {
    for edge in [false, true] {
        let mut peers = editors::<2>();
        draw(&mut peers[0], 1, edge);
        draw(&mut peers[1], 2, edge);
        settle(&mut peers);
        check(&peers[0], &[1, 2], edge);
    }
}

#[test]
fn three_crossed_repairs() {
    let mut peers = editors::<3>();
    for (n, p) in (1..).zip(&mut peers) {
        draw(p, n, false);
    }
    settle(&mut peers);
    check(&peers[0], &[1, 2, 3], false);
}

#[test]
fn undo_removes_only_the_original_stroke() {
    let mut peers = editors::<2>();
    draw(&mut peers[0], 1, false);
    draw(&mut peers[1], 2, false);
    settle(&mut peers);
    peers[0].undo(&AuthorId::system()).unwrap();
    settle(&mut peers);
    check(&peers[1], &[2], false);
    assert!(peers[0].undo_label(&AuthorId::system()).is_none());
    peers[1].undo(&AuthorId::system()).unwrap();
    settle(&mut peers);
    check(&peers[0], &[], false);
}

#[test]
fn reconnect_uses_only_active_steps() {
    let mut peers = editors::<2>();
    for p in &mut peers {
        p.set_names_apart(false);
    }
    draw(&mut peers[0], 1, false);
    draw(&mut peers[0], 4, false);
    draw(&mut peers[1], 2, false);
    draw(&mut peers[1], 3, false);
    peers[1].undo(&AuthorId::system()).unwrap();
    for p in &mut peers {
        p.set_names_apart(true);
    }
    settle(&mut peers);
    check(&peers[0], &[1, 4, 2], false);
}

#[test]
fn a_group_is_never_replaced_by_a_single_stroke_undo() {
    let [mut stage] = editors();
    let group = UndoGroup::new();
    let author = AuthorId::system();
    let mut data = read(&stage, STROKES);
    data.extend([0., 5., 1., 1., 1., 1.]);
    for (label, attr, value) in [
        (
            "Object Matte Stroke Foreground",
            param_attr(STROKES),
            Value::FloatList(data),
        ),
        ("Adjust", "opacity".to_owned(), Value::Float(0.7)),
    ] {
        stage
            .transact(&author, label, |tx| {
                tx.join_undo_group(group);
                tx.apply(Op::SetValue {
                    path: effect(),
                    attr,
                    value: Some(value),
                })
            })
            .unwrap();
    }
    stage.undo(&author).unwrap();
    assert!(stage.prim(&effect()).unwrap().value("opacity").is_none());
    check(&stage, &[], false);
}

#[test]
#[ignore = "uses the official release round trips from the compatibility probe"]
fn legacy_winner_and_loser() {
    let dir = PathBuf::from(std::env::var_os("STROKE_PROBE").unwrap());
    for (version, peer) in [(13, 1), (14, u64::MAX - 2), (15, 1), (16, u64::MAX - 2)] {
        let old = Project::open(dir.join(format!("continued-{version}.bae")))
            .unwrap()
            .stage;
        let mut new = Project::open(dir.join("expanded.bae")).unwrap().stage;
        new.set_names_apart(true);
        root(&new).doc().set_peer_id(peer).unwrap();
        let before = read(&new, STROKES);
        let old_tail = read(&old, STROKES).split_off(before.len());
        draw(&mut new, 2, false);
        let new_tail = read(&new, STROKES).split_off(before.len());
        let mut pair = [new, old];
        settle(&mut pair);
        let merged = read(&pair[0], STROKES);
        let tail = &merged[before.len()..];
        let modes = read(&pair[0], STROKE_MODES);
        assert!(merged.starts_with(&before));
        let old_first = tail.starts_with(&old_tail);
        let (points, flags) = if old_first {
            ([old_tail, new_tail].concat(), vec![1., 1., 1., 2., 2.])
        } else {
            ([new_tail, old_tail].concat(), vec![2., 2., 1., 1., 1.])
        };
        assert_eq!(tail, points);
        assert_eq!(&modes[before.len() / 6..], flags);
        eprintln!(
            "release=0.2.{version} old_first={old_first} segments={}",
            merged.len() / 6
        );
    }
}

#[test]
#[ignore = "large offline rejoin. Measure the mend call on the importing thread in an optimized build"]
fn offline_pressure() {
    let mut peers = editors::<2>();
    for (side, p) in (0..).zip(&mut peers) {
        p.set_names_apart(false);
        for n in 0..150 {
            let points: Vec<_> = (0..256).map(|x| [x + 30, n + side * 150 + 20]).collect();
            run(
                p,
                "roto.stroke",
                json!({
                    "layer":LAYER,"points":points,"time":0,"radius":5,"background":false,
                    "quick":side==0,"manual":side==1,
                }),
            );
        }
        p.set_names_apart(true);
    }
    let clock = |s: &Stage| {
        let doc = root(s).doc();
        doc.oplog_vv()
            .get(&doc.peer_id())
            .copied()
            .unwrap_or_default()
    };
    let before = clock(&peers[0]) + clock(&peers[1]);
    settle(&mut peers);
    assert_eq!(
        clock(&peers[0]) + clock(&peers[1]) - before,
        2,
        "one paired repair"
    );
    let modes = read(&peers[0], STROKE_MODES);
    let data = read(&peers[0], STROKES);
    assert_eq!(data.len(), 6 * (1 + 300 * 256));
    assert_eq!(modes.len(), 1 + 300 * 256);
    let mut rows = std::collections::BTreeSet::new();
    for (i, stroke) in data[6..].as_chunks::<{ 256 * 6 }>().0.iter().enumerate() {
        let y = stroke[3] as i32;
        assert!(rows.insert(y));
        for (j, seg) in stroke.as_chunks::<6>().0.iter().enumerate() {
            assert_eq!(seg[3], f64::from(y));
            assert_eq!(seg[4], (j + 30) as f64);
            assert_eq!(modes[1 + i * 256 + j], if y < 170 { 2. } else { 1. });
        }
    }
    assert_eq!(rows.len(), 300);
}

#[test]
fn later_stroke_survives_two_concurrent_undos() {
    let mut peers = editors::<2>();
    draw(&mut peers[0], 1, false);
    draw(&mut peers[0], 2, false);
    settle(&mut peers);
    check(&peers[1], &[1, 2], false);
    let me = AuthorId::system();
    peers[0].undo(&me).unwrap();
    peers[0].undo(&me).unwrap();
    draw(&mut peers[1], 3, false);
    settle(&mut peers);
    check(&peers[0], &[3], false);
    peers[1].undo(&me).unwrap();
    settle(&mut peers);
    check(&peers[0], &[], false);
}
