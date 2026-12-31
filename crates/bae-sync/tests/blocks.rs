use bae_model::{
    AuthorId, Command, CommandRegistry, Keyframe, PrimPath, Project, Stage, Time, Value,
    commands::{SetAttr, SetAttrParams},
    loro::{JsonMapOp, JsonOpContent, LoroValue, VersionVector},
};
use bae_sync::{DocKey, DocSet};
use serde_json::{Value as J, json};
use std::time::Instant;
fn root() -> DocKey {
    DocKey::sublayer(&bae_model::SublayerId::root())
}
fn count(s: &Stage) -> usize {
    s.document(&root()).unwrap().len_ops()
}
fn data(s: &Stage, since: &VersionVector) -> Vec<u8> {
    s.export_updates(&root(), since).unwrap()
}
fn report(p: &mut Project, label: &str) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("film.bae");
    let start = Instant::now();
    p.save_as(&path).unwrap();
    let save = start.elapsed();
    let size = path.metadata().unwrap().len();
    let start = Instant::now();
    let opened = Project::open(&path).unwrap();
    let open = start.elapsed();
    assert_eq!(p.stage.version(&root()), opened.stage.version(&root()));
    drop(opened);
    let mut lean = Project::from_stage(
        p.stage
            .without_history(&AuthorId::system(), &mut |_| {})
            .unwrap(),
    );
    let copy = dir.path().join("copy.bae");
    lean.save_as(&copy).unwrap();
    let lean_size = copy.metadata().unwrap().len();
    drop(lean);
    let start = Instant::now();
    let wire = data(&p.stage, &VersionVector::default());
    let bytes = wire.len();
    let mut blank = Stage::new();
    blank.import(&root(), &wire).unwrap();
    assert_eq!(blank.version(&root()), p.stage.version(&root()));
    eprintln!(
        "SIZE {label} ops={} bae={size} fresh={lean_size} diff={} wire={bytes} save={save:?} open={open:?} encode_import={:?}",
        count(&p.stage),
        size as i64 - lean_size as i64,
        start.elapsed()
    );
}
fn set(s: &mut Stage, who: &AuthorId, path: &str, attr: &str, value: Value) {
    s.transact(who, "edit", |tx| {
        SetAttr.run(
            tx,
            SetAttrParams {
                path: path.parse().unwrap(),
                attr: attr.into(),
                value,
            },
        )
    })
    .unwrap();
}
fn noise(mib: usize) -> Vec<u8> {
    let mut v = vec![0; mib << 20];
    let mut x = 197u64;
    for part in v.chunks_exact_mut(8) {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        part.copy_from_slice(&x.to_le_bytes());
    }
    v
}
struct Case {
    p: Project,
    who: AuthorId,
    cmd: CommandRegistry,
}
const T: i64 = 28224000;
const OP: &str = "transform:opacity";
impl Case {
    fn new() -> Self {
        let mut cmd = CommandRegistry::with_builtins();
        bae_motion::register_commands(&mut cmd);
        bae_motion::effect::register_effect_commands(&mut cmd, Default::default());
        Self {
            p: Project::new(),
            who: AuthorId::new("user:first").unwrap(),
            cmd,
        }
    }
    fn run(&mut self, id: &str, params: J) -> J {
        self.cmd
            .execute(&mut self.p.stage, &self.who, id, params)
            .unwrap_or_else(|e| panic!("{id}: {e:?}"))
            .output
    }
    fn comp(&mut self) -> J {
        self.run(
            "comp.create",
            json!({"width":1920,"height":1080,"fps":25,"duration":1500*T}),
        )["path"]
            .clone()
    }
    fn layer(&mut self, comp: &J) -> J {
        self.run("layer.create", json!({"comp":comp,"kind":"solid"}))["path"].clone()
    }
    fn solid(&mut self) -> J {
        let c = self.comp();
        self.layer(&c)
    }
    fn effect(&mut self, layer: &J, id: &str) -> PrimPath {
        let dir = format!(
            "{}/{}",
            layer.as_str().unwrap(),
            bae_motion::effect::EFFECTS_FOLDER
        );
        let fx = format!("{dir}/FX");
        self.run("prim.create", json!({"path":dir,"prim_type":"Folder"}));
        self.run("prim.create", json!({"path":fx,"prim_type":"Effect"}));
        set(
            &mut self.p.stage,
            &self.who,
            &fx,
            "match_name",
            Value::String(id.into()),
        );
        fx.parse().unwrap()
    }
    fn snap(&mut self, label: &str) {
        report(&mut self.p, label)
    }
    fn one(&mut self, label: &str, op: impl FnOnce(&mut Self)) {
        let s = &self.p.stage;
        let before = s.version(&root()).unwrap();
        let n = count(s);
        op(self);
        let s = &self.p.stage;
        let doc = s.document(&root()).unwrap();
        let (mut total, mut max, mut strings) = (0usize, 0usize, 0usize);
        for span in doc.oplog_vv().sub_iter(&before) {
            for c in doc.export_json_in_id_span(span) {
                for o in c.ops {
                    if o.counter < span.counter.start || o.counter >= span.counter.end {
                        continue;
                    }
                    if let JsonOpContent::Map(JsonMapOp::Insert {
                        value: LoroValue::String(v),
                        ..
                    }) = o.content
                    {
                        let len = v.as_str().len();
                        total += len;
                        max = max.max(len);
                        strings += 1;
                    }
                }
            }
        }
        eprintln!(
            "DELTA {label} ops={} update={} strings={strings} payload={total} max={max}",
            count(s) - n,
            data(s, &before).len()
        );
    }
    fn cycle(&mut self, label: &str, op: impl FnOnce(&mut Self)) {
        self.p.stage.clear_undo();
        self.snap(&format!("{label}/base"));
        self.one(&format!("{label}/edit"), op);
        self.snap(&format!("{label}/edit"));
        self.one(&format!("{label}/undo"), |b| {
            b.p.stage.undo(&b.who).unwrap();
        });
        self.snap(&format!("{label}/undo"));
        self.one(&format!("{label}/redo"), |b| {
            b.p.stage.redo(&b.who).unwrap();
        });
        self.snap(&format!("{label}/redo"));
    }
    fn batch(&mut self, label: &str, mut op: impl FnMut(&mut Self)) {
        self.cycle(label, &mut op);
        for i in 2..=20 {
            self.p.stage.undo(&self.who).unwrap();
            self.p.stage.clear_undo();
            op(self);
            self.p.stage.undo(&self.who).unwrap();
            self.p.stage.redo(&self.who).unwrap();
            if i == 10 || i == 20 {
                self.snap(&format!("{label}/x{i}"))
            }
        }
    }
}
fn attr(label: &str, t: &str, attr: &str, a: Value, b: Value) {
    let mut c = Case::new();
    c.run("prim.create", json!({"path":"/Block","prim_type":t}));
    set(&mut c.p.stage, &c.who, "/Block", attr, a);
    c.cycle(label, |c| set(&mut c.p.stage, &c.who, "/Block", attr, b));
}
fn xy(i: usize) -> [f64; 2] {
    let f = i as f64;
    [
        960. + 490. * (f * 0.0061).sin(),
        540. + 400. * (f * 0.0058).cos(),
    ]
}
fn shape(n: usize) -> bae_model::BezierPath {
    bae_model::BezierPath {
        vertices: (0..n).map(xy).collect(),
        in_tangents: vec![[0.; 2]; n],
        out_tangents: vec![[0.; 2]; n],
        closed: true,
        ..Default::default()
    }
}
#[test]
fn curves() {
    for (label, t) in [
        ("mask", "Mask"),
        ("shape", "Shape"),
        ("paint", "PaintStroke"),
        ("pasted-vector", "Shape"),
    ] {
        let mut p = shape(2048);
        let a = Value::Bezier(p.clone().into());
        p.vertices[512][0] += 1.;
        attr(label, t, "path", a, Value::Bezier(p.into()));
    }
    let mut v: Vec<_> = (0..640).map(|i| i as f64 / 640.).collect();
    let a = Value::FloatList(v.clone());
    v[42] = 0.5;
    attr("gradient", "Shape", "colors", a, Value::FloatList(v));
}
#[test]
fn words() {
    let text = |c| {
        Value::TextDocument(Box::new(bae_model::TextDocument::new(
            format!("{}{c}", "a line of text. ".repeat(1024)),
            "Arial",
            32.,
        )))
    };
    attr("text", "Layer", "text:source", text('x'), text('y'));
    let mut c = Case::new();
    let l = c.solid();
    let expr = |c: &mut Case, n| {
        c.run("attr.set_expression",json!({"path":l,"attr":OP,"source":format!("/*{}*/value+{n}","a little math...".repeat(1024))}))
    };
    expr(&mut c, 1);
    c.cycle("expression", |b| {
        expr(b, 2);
    });
}
#[test]
fn mesh() {
    let mut alpha: Vec<f32> = (0..512 * 512)
        .map(|i| {
            if (i * 37 + i / 512) % 200 < 99 {
                1.
            } else {
                0.
            }
        })
        .collect();
    let val = |a: &[f32]| {
        bae_anim::puppet::Mask::from_alpha(Default::default(), 1., 512, 512, a).to_value()
    };
    let a = val(&alpha);
    alpha[0] = 0.;
    attr("puppet", "Effect", "param:0006", a, val(&alpha));
    let mut m = bae_model::effect::mesh::Mesh::still([32, 32]);
    let a = m.grid();
    let b = m.data();
    m.move_vertex(244, [0.01, 0.01]);
    for (label, id, old, new) in [
        ("warp-grid", "param:0004", a, m.grid()),
        ("warp-mesh", "ae:mesh", b, m.data()),
    ] {
        attr(
            label,
            "Effect",
            id,
            Value::Bytes(old.into()),
            Value::Bytes(new.into()),
        );
    }
}
#[test]
fn blobs() {
    for (label, key, size) in [
        ("state", "state", 1048576),
        ("ae-mesh", "param:0007", 65536),
        ("profile", "ae:profile", 32768),
        ("queue", "ae:renderQueue", 65536),
    ] {
        let mut a = noise(1);
        a.truncate(size);
        let b = Value::Bytes(a.clone().into());
        a[100] ^= 1;
        attr(label, "Effect", key, b, Value::Bytes(a.into()));
    }
    let mut s = String::from("color.cube\0LUT_3D_SIZE 33\n");
    for b in 0..33 {
        for g in 0..33 {
            for r in 0..33 {
                s.push_str(&format!(
                    "{:.6} {:.6} {:.6}\n",
                    r as f32 / 32.,
                    g as f32 / 32.,
                    b as f32 / 32.
                ));
            }
        }
    }
    let a = s.into_bytes();
    let mut b = a.clone();
    let n = b.len();
    b[n - 2] = b'1';
    attr(
        "lut",
        "Effect",
        "param:0125",
        Value::Bytes(a.into()),
        Value::Bytes(b.into()),
    );
}
#[test]
fn image() {
    let mut c = Case::new();
    let d = tempfile::tempdir().unwrap();
    let file = |name: &str, seed: u8| {
        let path = d.path().join(name);
        let mut data = noise(4);
        data[0] = seed;
        let mut enc = png::Encoder::new(std::fs::File::create(&path).unwrap(), 1024, 1024);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&data).unwrap();
        json!({"path":path})
    };
    let a = file("a.png", 1);
    let b = file("b.png", 2);
    let mut item = J::Null;
    c.one("image/import", |c| {
        item = c.run("item.import", json!({"files":[a]}))["items"][0].clone()
    });
    c.cycle("image", |c| {
        c.run("item.replace_file", json!({"item":item,"file":b}));
    });
}
#[test]
fn roto() {
    let mut c = Case::new();
    let l = c.solid();
    c.effect(&l, bae_vision::ROTO);
    let stroke = |c: &mut Case, i: usize, n, refine| {
        let points = (0..n).map(|p| xy(i * 256 + p)).collect::<Vec<_>>();
        c.run("roto.stroke",json!({"layer":l,"time":0,"points":points,"radius":10,"background":false,"refine":refine}));
    };
    for i in 0..16 {
        stroke(&mut c, i, 256, false)
    }
    c.cycle("roto", |b| stroke(b, 16, 1, false));
    stroke(&mut c, 17, 4096, true);
    c.cycle("roto-edge", |b| stroke(b, 34, 1, true));
    for i in 17..=150 {
        stroke(&mut c, i, 256, false);
        if [50, 100, 150].contains(&i) {
            c.snap(&format!("roto/x{i}"))
        }
    }
}
#[test]
fn camera() {
    use bae_anim::camera_points::{Link, Removed};
    use bae_motion::camera_track::*;
    let mut c = Case::new();
    let l = c.solid();
    let fx = c.effect(&l, MATCH_NAME);
    let mut seed = 0x9aca5d9au32;
    let mut rand = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32
    };
    let mut sol = Solution {
        settings: Settings::read(&c.p.stage, &fx),
        size: [1920, 1080],
        error: 0.1,
        kept: None,
        method: Default::default(),
        frames: (0..600)
            .map(|i| Frame {
                time: Time(i * T),
                layer_from_comp: [1., 0., 0., 1., 0., 0.],
                camera: Pose::new(900.),
                samples: (0..1200u32)
                    .map(|id| Sample {
                        id,
                        pixel: [
                            50. + (id % 40) as f32 * 40. + i as f32 * 0.1 + rand(),
                            50. + (id / 40) as f32 * 30. + rand(),
                        ],
                    })
                    .collect(),
            })
            .collect(),
        points: (0..1200u32)
            .map(|id| {
                (
                    id,
                    Landmark {
                        world: [id as f64, 1., 2.],
                        error: 0.1,
                    },
                )
            })
            .collect(),
    };
    let rec = |c: &mut Case, sol: &Solution| {
        let p = Recording::prepare(&c.p.stage, &fx, sol).unwrap();
        let id = Link::read(Some(&p.points)).unwrap().measured.unwrap();
        c.p.stage
            .transact(&c.who, "record", |tx| Record.run(tx, p))
            .unwrap();
        id
    };
    let id = rec(&mut c, &sol);
    sol.kept = Some(Kept {
        measured: id,
        removed: vec![Removed {
            ids: vec![5],
            frame: Some(3),
        }],
    });
    sol.points.get_mut(&5).unwrap().error = 0.25;
    c.cycle("camera-solve", |b| {
        rec(b, &sol);
    });
    sol.kept = None;
    sol.frames[3].samples[5].pixel[0] += 0.125;
    c.cycle("camera-analyze", |b| {
        rec(b, &sol);
    });
    for i in 2..=32 {
        sol.frames[i].samples[i].pixel[0] += 0.125;
        rec(&mut c, &sol);
        c.p.stage.clear_undo();
        if [16, 32].contains(&i) {
            c.snap(&format!("camera/x{i}"))
        }
    }
}
fn key(c: &mut Case, l: &J) {
    c.run(
        "key.set",
        json!({"path":l,"attr":OP,"time":750*T,"keyframe":Keyframe::linear(Value::Float(22.))}),
    );
}
#[test]
fn bake() {
    let mut c = Case::new();
    let l = c.solid();
    c.run(
        "attr.set_expression",
        json!({"path":l,"attr":OP,"source":"time"}),
    );
    let keys: Vec<_> = (0..1500)
        .map(|i| json!({"time":i*T,"value":Value::Float(i as f64/25.)}))
        .collect();
    c.batch("bake", |b| {
        b.run(
            "attr.bake_expression",
            json!({"items":[{"path":l,"attr":OP,"keys":keys}]}),
        );
    });
    c.cycle("bake-key", |b| key(b, &l));
}
#[test]
fn preset() {
    let mut c = Case::new();
    let l = c.solid();
    let keys: Vec<_> = (0..1500)
        .map(|i| (Time(i * T), Keyframe::linear(Value::Float(i as f64 / 25.))))
        .collect();
    c.cycle("preset", |b| {
        b.run(
            "effect.apply_preset",
            json!({"layers":[l],"properties":[{"attr":OP,"keys":keys}]}),
        );
    });
    c.cycle("preset-key", |b| key(b, &l));
}
#[test]
fn tracker() {
    let mut c = Case::new();
    let l = c.solid();
    let t = c.run(
        "tracker.create",
        json!({"layer":l,"center":[32,32],"stabilize":true}),
    );
    let sample = |i: i64, x: f64| json!({"time":i*T,"points":[{"center":[x,32],"attach":[x,32],"confidence":95}]});
    let frames: Vec<_> = (0..1500).map(|i| sample(i, 32. + i as f64)).collect();
    c.run("tracker.record", json!({"tracker":t,"frames":frames}));
    c.cycle("track-point", |b| {
        b.run(
            "tracker.record",
            json!({"tracker":t,"frames":[sample(750,800.)]}),
        );
    });
    c.batch("apply", |b| {
        b.run("tracker.apply", json!({"tracker":t,"axes":"x"}));
    });
}
fn clip(c: &mut Case) -> J {
    let l = c.solid();
    let lp: PrimPath = l.as_str().unwrap().parse().unwrap();
    let proto = bae_motion::copy_layers(&c.p.stage, &[lp], Time::ZERO).remove(0);
    let layers: Vec<_> = (0..1000)
        .map(|i| {
            let mut v = proto.clone();
            let name = format!("Tile_{i}");
            v.path = v.path.parent().unwrap().child(&name).unwrap();
            v.tree.name = name.clone();
            v.tree.spec.attrs.insert(
                "name".into(),
                bae_model::AttrSpec::with_value(Value::String(name)),
            );
            v
        })
        .collect();
    let comp = c.comp();
    json!({"comp":comp,"layers":layers})
}
#[test]
fn paste() {
    let mut c = Case::new();
    let a = clip(&mut c);
    c.batch("paste", |b| {
        b.run("layer.paste", a.clone());
    });
}
#[test]
fn aep() {
    let mut src = Case::new();
    let a = clip(&mut src);
    src.run("layer.paste", a);
    let doc = bae_interop_ae::export::export(&src.p.stage, &Default::default());
    let bytes = bae_interop_ae::aep::encode(&doc, &|_: &str| None).unwrap();
    eprintln!("INPUT aep bytes={}", bytes.len());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("many.aep");
    std::fs::write(&path, bytes).unwrap();
    let mut c = Case::new();
    c.batch("aep", |b| {
        b.run("ae.import", json!({"file":path}));
    });
}
