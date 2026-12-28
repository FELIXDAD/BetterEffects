//! Where layers end whose source becomes shorter, and longer again: AE 26.2.1's
//! in and out points, for everything that has an end.

use std::path::PathBuf;

use bae_model::{AuthorId, CommandRegistry, FrameRate, PrimPath, Stage, Time, Value};
use bae_motion::query;
use serde_json::{Value as Json, json};

fn p(path: &Json) -> PrimPath {
    PrimPath::new(path.as_str().unwrap()).unwrap()
}

fn secs(seconds: f64) -> Time {
    Time::from_seconds(seconds)
}

struct Fx {
    stage: Stage,
    reg: CommandRegistry,
    author: AuthorId,
    comp: PrimPath,
    files: tempfile::TempDir,
}

impl Fx {
    fn new() -> Self {
        let mut reg = CommandRegistry::with_builtins();
        bae_motion::register_commands(&mut reg);
        let mut fx = Fx {
            stage: Stage::new(),
            reg,
            author: AuthorId::new("user:test").unwrap(),
            comp: PrimPath::root(),
            files: tempfile::tempdir().unwrap(),
        };
        fx.comp = fx.item("comp", 20.0);
        fx
    }

    fn run(&mut self, id: &str, params: Json) -> Json {
        self.reg
            .execute(&mut self.stage, &self.author, id, params)
            .unwrap_or_else(|e| panic!("{id}: {e}"))
            .output
    }

    /// A file and what probing it says: `kind` is movie, sound, picture, or
    /// something nobody can read.
    fn file(&self, kind: &str, seconds: f64) -> Json {
        let path: PathBuf = self.files.path().join(format!("{kind} {seconds}"));
        std::fs::write(&path, b"x").unwrap();
        let bool = |value| json!({"type": "bool", "value": value});
        let mut attrs = json!({"has_audio": bool(kind == "sound"), "has_video": bool(kind != "sound"),
            "duration": {"type": "time", "value": secs(seconds)}});
        match kind {
            "movie" => attrs["frame_rate"] = json!(Value::FrameRate(FrameRate::FPS_25)),
            "unread" => attrs = json!({}),
            _ => {}
        }
        json!({"path": path, "attrs": attrs})
    }

    fn item(&mut self, kind: &str, seconds: f64) -> PrimPath {
        let size = json!({"name": format!("{kind} {seconds}"), "width": 100, "height": 100});
        let with = |more: Json| {
            let mut all = size.clone();
            (all.as_object_mut().unwrap()).extend(more.as_object().unwrap().clone());
            all
        };
        match kind {
            "comp" => p(&self.run(
                "comp.create",
                with(json!({"fps": 25, "duration": secs(seconds)})),
            )["path"]),
            "placeholder" => p(&self.run(
                "item.new",
                with(json!({"kind": kind, "frame_rate": 25, "duration": secs(seconds)})),
            )["item"]),
            "solid" => p(&self.run("item.new", with(json!({"kind": kind})))["item"]),
            _ => {
                let file = self.file(kind, seconds);
                p(&self.run("item.import", json!({"files": [file]}))["items"][0])
            }
        }
    }

    fn set(&mut self, path: &PrimPath, attr: &str, value: Value) {
        self.run(
            "attr.set",
            json!({"path": path, "attr": attr, "value": value}),
        );
    }

    /// A layer of `item` with this start, stretch, in and out point.
    fn layer(&mut self, item: &PrimPath, times: [f64; 4]) -> PrimPath {
        let kind = bae_motion::replace_source::kind_for_item(&self.stage, item).unwrap();
        let made = self.run(
            "layer.create",
            json!({"comp": self.comp, "kind": kind.as_str(), "source": item}),
        );
        let layer = p(&made["path"]);
        self.set(&layer, "stretch", Value::Float(times[1]));
        for (attr, at) in [("start_time", 0), ("in_point", 2), ("out_point", 3)] {
            self.set(&layer, attr, Value::Time(secs(times[at])));
        }
        layer
    }

    /// The in and out points as shown and as kept, in thousandths.
    fn times(&self, layer: &PrimPath) -> [[i64; 2]; 2] {
        let all = [query::layer_timing, query::stored_timing];
        all.map(|of| {
            let t = of(&self.stage, layer);
            [t.in_point, t.out_point].map(|t| (t.as_seconds() * 1000.0).round() as i64)
        })
    }

    /// How often `item` is said to play.
    fn said(&self, item: &PrimPath) -> Option<Value> {
        self.stage.prim(item).unwrap().value("loop").cloned()
    }
}

/// Start, stretch, in and out as set on a layer of 3 seconds; in and out with
/// a source of 1 second.
const LAYERS: [([f64; 4], [i64; 2]); 7] = [
    ([1.0, 100.0, 1.0, 3.0], [1000, 2000]),
    ([1.0, 100.0, 1.0, 2.0], [1000, 2000]),
    ([1.0, 100.0, 1.0, 4.0], [1000, 2000]),
    ([0.0, 100.0, 2.0, 3.0], [1000, 1000]),
    ([0.0, 200.0, 0.0, 6.0], [0, 2000]),
    ([0.0, 25.0, 0.0, 0.75], [0, 250]),
    ([3.0, -100.0, 3.0, 0.0], [3000, 2000]),
];

fn kept(times: [f64; 4]) -> [i64; 2] {
    [times[2], times[3]].map(|t| (t * 1000.0) as i64)
}

#[test]
fn layers_end_with_a_shorter_source_and_go_on_with_a_longer_one() {
    for kind in ["comp", "placeholder", "movie", "sound"] {
        let mut fx = Fx::new();
        let [long, short, solid] =
            [(kind, 3.0), (kind, 1.0), ("solid", 0.0)].map(|(kind, length)| fx.item(kind, length));
        for (times, cut) in LAYERS {
            let layer = fx.layer(&long, times);
            let own = kept(times);
            let replace = |fx: &mut Fx, source: &PrimPath| {
                fx.run(
                    "layer.replace_source",
                    json!({"layers": [layer], "source": source}),
                );
                fx.times(&layer)
            };
            let what = format!("{kind} {times:?}");
            assert_eq!(replace(&mut fx, &short), [cut, own], "{what}");
            // A solid has no end.
            assert_eq!(replace(&mut fx, &solid), [own, own], "{what}");
            assert_eq!(replace(&mut fx, &short), [cut, own], "{what}");
            assert_eq!(replace(&mut fx, &long), [own, own], "{what}");
        }
        // With Time Remap nothing ends.
        let layer = fx.layer(&long, LAYERS[0].0);
        fx.set(&layer, "time_remap_enabled", Value::Bool(true));
        fx.run(
            "layer.replace_source",
            json!({"layers": [layer], "source": short}),
        );
        assert_eq!(fx.times(&layer), [[1000, 3000]; 2], "{kind}");
    }
}

/// BAE 0.2.6 and 0.2.7 end layers only at footage that says how often it plays.
#[test]
fn footage_shorter_than_its_layers_says_that_it_plays_once() {
    let mut fx = Fx::new();
    let [long, short, other] = [3.0, 1.0, 1.0].map(|length| fx.item("movie", length));
    let layer = fx.layer(&long, [1.0, 100.0, 1.0, 3.0]);
    let fits = fx.layer(&long, [1.0, 100.0, 1.0, 2.0]);
    for (layer, source) in [(&layer, &short), (&fits, &other)] {
        fx.run(
            "layer.replace_source",
            json!({"layers": [layer], "source": source}),
        );
    }
    assert_eq!(fx.said(&short), Some(Value::Int(1)));
    assert_eq!(fx.said(&other), None);
    assert_eq!(fx.said(&long), None);
    fx.stage.undo(&fx.author).unwrap();
    fx.stage.undo(&fx.author).unwrap();
    assert_eq!(fx.said(&short), None);
    assert_eq!(fx.times(&layer), [[1000, 3000]; 2]);
}

/// Other files in an item's place, and one nobody can read or whose length is
/// not known: no layer becomes shorter by that.
#[test]
fn layers_follow_the_file_of_their_item() {
    let mut fx = Fx::new();
    let item = fx.item("movie", 3.0);
    let layer = fx.layer(&item, [1.0, 100.0, 1.0, 4.0]);
    let own = [1000, 4000];
    assert_eq!(fx.times(&layer), [own, own]);
    for (kind, length, shown) in [
        ("movie", 1.0, [1000, 2000]),
        ("unread", 0.0, own),
        ("sound", 2.0, [1000, 3000]),
        ("picture", 1.0, own),
        ("movie", 0.0, own),
        ("movie", 8.0, own),
        ("movie", 1.0, [1000, 2000]),
    ] {
        let file = fx.file(kind, length);
        let path = file["path"].clone();
        fx.run("item.replace_file", json!({"item": item, "file": file}));
        assert_eq!(fx.times(&layer), [shown, own], "{kind} of {length} s");
        // Gone from the disk it is as long as it was.
        std::fs::remove_file(path.as_str().unwrap()).unwrap();
        assert_eq!(fx.times(&layer), [shown, own], "{kind} of {length} s");
    }
    assert_eq!(fx.said(&item), Some(Value::Int(1)));

    // How long its proxy is does not matter, shorter or longer.
    for length in [0.4, 8.0] {
        let file = fx.file("movie", length);
        fx.run("item.set_proxy", json!({"items": [item], "file": file}));
        assert_eq!(fx.times(&layer), [[1000, 2000], own], "proxy of {length} s");
    }

    // Three times, and once again.
    for (count, end) in [(3, 4000), (2, 3000), (1, 2000)] {
        fx.run(
            "footage.interpret",
            json!({"items": [item], "loop_count": count}),
        );
        assert_eq!(fx.times(&layer), [[1000, end], own], "{count} times");
    }

    // File > Replace Footage > Placeholder….
    let new = json!({"kind": "placeholder", "name": "P", "width": 9, "height": 9, "frame_rate": 25,
        "duration": secs(2.5), "replace": item});
    let new = p(&fx.run("item.new", new)["item"]);
    assert_eq!(fx.times(&layer), [[1000, 3500], own]);
    assert_eq!(fx.said(&new), Some(Value::Int(1)));
}

/// At the file's own frame rate again an item is shorter than at a slower one.
#[test]
fn layers_keep_their_times_at_another_frame_rate() {
    let mut fx = Fx::new();
    let item = fx.item("movie", 1.0);
    let half = json!({"items": [item], "frame_rate": 12.5});
    let own = json!({"items": [item], "use_file_frame_rate": true});
    fx.run("footage.interpret", half.clone());
    let layer = fx.layer(&item, [0.0, 100.0, 0.0, 2.0]);
    assert_eq!(fx.times(&layer), [[0, 2000]; 2]);
    fx.run("footage.interpret", own);
    assert_eq!(fx.times(&layer), [[0, 1000], [0, 2000]]);
    fx.run("footage.interpret", half);
    assert_eq!(fx.times(&layer), [[0, 2000]; 2]);
}

/// What one command makes of a layer of 3 seconds at 1 second, kept until 4,
/// that shows a second of a shorter source: returns the layer to look at.
type Edit = fn(&mut Fx, &PrimPath) -> PrimPath;
type Row = (&'static str, Edit, [[i64; 2]; 2]);

/// Commands that move, scale or cut layers take along what a layer keeps past
/// its source's end: in and out points shown and kept, in thousandths. Not to
/// is to make the layer shorter without anybody seeing it.
const EDITS: [Row; 17] = [
    (
        "moved",
        |fx, l| {
            fx.run(
                "layer.shift_time",
                json!({"layers": [l], "delta": secs(1.0)}),
            );
            l.clone()
        },
        [[2000, 3000], [2000, 5000]],
    ),
    (
        "duplicated",
        |fx, l| p(&fx.run("layer.duplicate", json!({"layers": [l]}))["paths"][0]),
        [[1000, 2000], [1000, 4000]],
    ),
    ("split, first", split::<false>, [[1000, 1500]; 2]),
    ("split, second", split::<true>, [[1500, 2000], [1500, 4000]]),
    (
        "pasted at 5 s",
        |fx, l| {
            let layers = bae_motion::copy_layers(&fx.stage, std::slice::from_ref(l), Time::ZERO);
            let to = json!({"comp": fx.comp, "layers": layers, "time": secs(5.0)});
            p(&fx.run("layer.paste", to)["paths"][0])
        },
        [[5000, 6000], [5000, 8000]],
    ),
    ("sequenced", sequence::<1>, [[3000, 4000], [3000, 6000]]),
    ("the one after it", sequence::<2>, [[4000, 5000]; 2]),
    (
        "half as fast",
        |fx, l| {
            fx.run(
                "layer.time_stretch",
                json!({"layers": [l], "stretch": 200.0}),
            );
            l.clone()
        },
        [[1000, 3000], [1000, 7000]],
    ),
    (
        "half a second long",
        |fx, l| {
            let to = json!({"layers": [l], "new_duration": secs(0.5), "hold": "out_point"});
            fx.run("layer.time_stretch", to);
            l.clone()
        },
        [[1500, 2000], [1500, 3000]],
    ),
    // What is shown is turned round where it is.
    (
        "backwards",
        |fx, l| {
            fx.run("layer.time_reverse", json!({"layers": [l]}));
            l.clone()
        },
        [[1000, 2000]; 2],
    ),
    // Nor does a slip edit move what is shown.
    (
        "slipped",
        |fx, l| {
            let trim = json!({"layers": [l], "in_point": secs(1.4)});
            fx.run("layer.trim", trim);
            fx.run("layer.slip", json!({"layers": [l], "delta": secs(0.4)}));
            l.clone()
        },
        [[1400, 2000]; 2],
    ),
    (
        "out point set",
        |fx, l| trim(fx, l, json!({"out_point": secs(1.6)})),
        [[1000, 1600]; 2],
    ),
    (
        "out point set past the end",
        |fx, l| trim(fx, l, json!({"out_point": secs(2.5)})),
        [[1000, 2000], [1000, 2500]],
    ),
    (
        "comp cut to its work area",
        |fx, l| {
            let area = json!({"comp": fx.comp, "start": secs(0.5), "end": secs(5.0)});
            fx.run("comp.set_work_area", area);
            fx.run("comp.trim_to_work_area", json!({"comp": fx.comp}));
            l.clone()
        },
        [[500, 1500], [500, 3500]],
    ),
    (
        "work area extracted",
        |fx, l| {
            let area = json!({"comp": fx.comp, "start": secs(1.25), "end": secs(1.5)});
            fx.run("comp.set_work_area", area);
            let out = json!({"comp": fx.comp, "layers": [l], "extract": true});
            p(&fx.run("comp.lift_work_area", out)["paths"][0])
        },
        [[1250, 1750], [1250, 3750]],
    ),
    (
        "in a comp of its own",
        |fx, l| {
            let into = json!({"layers": [l], "mode": "move", "adjust_duration": true});
            let comp = p(&fx.run("layer.precompose", into)["comp"]);
            assert_eq!(
                query::comp_info(&fx.stage, &comp).unwrap().duration,
                secs(1.0)
            );
            query::comp_layers(&fx.stage, &comp).remove(0)
        },
        [[0, 1000], [0, 3000]],
    ),
    (
        "remapped",
        |fx, l| {
            fx.run("layer.time_remap", json!({"layers": [l], "enabled": true}));
            l.clone()
        },
        [[1000, 4000]; 2],
    ),
];

fn trim(fx: &mut Fx, layer: &PrimPath, mut to: Json) -> PrimPath {
    to["layers"] = json!([layer]);
    fx.run("layer.trim", to);
    layer.clone()
}

fn split<const SECOND: bool>(fx: &mut Fx, layer: &PrimPath) -> PrimPath {
    let at = json!({"layers": [layer], "time": secs(1.5)});
    let new = p(&fx.run("layer.split", at)["paths"][0]);
    if SECOND { new } else { layer.clone() }
}

/// `layer` between two solids, of 3 seconds and of 1.
fn sequence<const WHICH: usize>(fx: &mut Fx, layer: &PrimPath) -> PrimPath {
    let solid = fx.item("solid", 0.0);
    let [first, last] = [3.0, 1.0].map(|end| fx.layer(&solid, [0.0, 100.0, 0.0, end]));
    let all = [first, layer.clone(), last];
    fx.run("layer.sequence", json!({"layers": all}));
    all[WHICH].clone()
}

#[test]
fn commands_take_along_what_a_layer_keeps() {
    for kind in ["comp", "movie"] {
        for (what, edit, want) in EDITS {
            let mut fx = Fx::new();
            let [long, short] = [3.0, 1.0].map(|length| fx.item(kind, length));
            let layer = fx.layer(&long, [1.0, 100.0, 1.0, 4.0]);
            let replace = |fx: &mut Fx, layer: &PrimPath, source: &PrimPath| {
                fx.run(
                    "layer.replace_source",
                    json!({"layers": [layer], "source": source}),
                );
            };
            replace(&mut fx, &layer, &short);
            assert_eq!(fx.times(&layer), [[1000, 2000], [1000, 4000]]);
            let edited = edit(&mut fx, &layer);
            assert_eq!(fx.times(&edited), want, "{kind}: {what}");
            // With a source that is long enough it is as long as it keeps.
            if what != "the one after it" {
                let whole = fx.item(kind, 30.0);
                replace(&mut fx, &edited, &whole);
                assert_eq!(
                    fx.times(&edited),
                    [want[1]; 2],
                    "{kind}: {what}, then longer"
                );
            }
        }
    }
}

/// Undo gives a layer that was cut and then moved everything it had.
#[test]
fn undo_gives_back_what_a_layer_kept() {
    let mut fx = Fx::new();
    let [long, short] = [3.0, 1.0].map(|length| fx.item("movie", length));
    let layer = fx.layer(&long, [1.0, 100.0, 1.0, 4.0]);
    let replace = json!({"layers": [layer], "source": short});
    fx.run("layer.replace_source", replace);
    fx.run("layer.time_reverse", json!({"layers": [layer]}));
    assert_eq!(fx.times(&layer), [[1000, 2000]; 2]);
    fx.stage.undo(&fx.author).unwrap();
    assert_eq!(fx.times(&layer), [[1000, 2000], [1000, 4000]]);
    fx.stage.undo(&fx.author).unwrap();
    assert_eq!(fx.times(&layer), [[1000, 4000]; 2]);
}
