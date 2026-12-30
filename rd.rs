//! Not for dev: what a bae-model reads. `check <file>`: a line of JSON each, first a type (`v` a Value, `d` a TextDocument, `t` a PrimTree);
//! prints what was read, written again, or `error`. `make`: some to begin with. `time <file>`: how long the good ones take.
use bae_model::*;
use std::time::Instant;
fn again<T: serde::de::DeserializeOwned + serde::Serialize>(j: &str) -> [String; 2] {
    let a = serde_json::from_str::<T>(j).map_or("error".into(), |v| serde_json::to_string(&v).unwrap());
    let b = serde_json::from_str::<serde_json::Value>(j).ok().and_then(|v| serde_json::from_value::<T>(v).ok()).map_or("error".into(), |v| serde_json::to_string(&v).unwrap());
    [a, b]
}
fn both(l: &str) -> [String; 2] { match &l[..1] { "v" => again::<Value>(&l[2..]), "d" => again::<TextDocument>(&l[2..]), _ => again::<PrimTree>(&l[2..]) } }
fn main() {
    let a: Vec<String> = std::env::args().collect(); let text = a.get(2).map(|f| std::fs::read_to_string(f).unwrap()).unwrap_or_default();
    match a[1].as_str() {
        "make" => {
            let mut d = TextDocument::new("Hello 你好 \"x\"\n", "ArialMT", 72.0); println!("d {}", serde_json::to_string(&d).unwrap());
            d.style.stroke_color = Some([0.1, 0.2, 0.3, 1.0]); d.style.leading = Some(80.5); d.style.all_caps = true; d.style.line_join = TextJoin::Bevel; d.style.digit_set = DigitSet::Farsi; d.box_size = Some([300.0, 200.0]);
            let style = d.style.clone(); for i in 0..6 { d.runs.push(StyleRun { start: i * 2, style: TextStyle { font_size: 10.0 + i as f64, tracking: i as f64, ..style.clone() } }); }
            for i in 0..3 { d.paragraphs.push(StyleRun { start: i * 4, style: ParagraphStyle { left_indent: i as f64, every_line: i == 1, ..Default::default() } }); }
            let doc = serde_json::to_string(&d).unwrap(); println!("d {doc}"); println!("v {}", serde_json::to_string(&Value::TextDocument(Box::new(d.clone()))).unwrap());
            let path = BezierPath { vertices: vec![[0.5, 1.0]; 12], in_tangents: vec![[0.0, -1.5]; 12], out_tangents: vec![[1.0, 2.0]; 12], closed: true, feather: vec![FeatherPoint::default()] };
            let all = [Value::Float(1.5), Value::Int(3), Value::Bool(true), Value::String("a".into()), Value::Vec2([1.0, 2.0]), Value::Vec3([1.0, 2.0, 3.0]), Value::Color([0.0, 0.5, 1.0, 1.0]), Value::Bezier(path.into()), Value::Enum("normal".into()), Value::Bytes(vec![1, 2, 3].into()), Value::FloatList(vec![1.0, 2.5]), Value::Time(Time(705_600_000)), Value::FrameRate(FrameRate::FPS_30)];
            for v in &all { println!("v {}", serde_json::to_string(v).unwrap()); }
            for p in ["asset_ref", "prim_ref"] { println!("v {{\"type\":\"{p}\",\"value\":\"/a/b\"}}"); }
            let value = |v: &Value| serde_json::to_string(v).unwrap(); let text = value(&Value::TextDocument(Box::new(d)));
            println!("t {{\"name\":\"a\",\"specifier\":\"def\",\"prim_type\":\"layer\",\"attrs\":{{\"p\":{{\"value\":{v2},\"keyframes\":{{\"0\":{{\"value\":{v2}}},\"705600000\":{{\"value\":{v2},\"interp_in\":\"hold\"}}}},\"expression\":{{\"source\":\"wiggle(1,2)\"}}}},\"text\":{{\"value\":{text}}}}},\"children\":[{{\"name\":\"b\",\"attrs\":{{\"m\":{{\"value\":{b}}}}}}}]}}", v2 = value(&all[4]), b = value(&all[7]));
        }
        "check" => for l in text.lines() { let [a, b] = both(l); println!("{a}\t{b}"); },
        _ => for l in text.lines() {
            let j = &l[2..]; let v: serde_json::Value = serde_json::from_str(j).unwrap(); let n = (3_000_000 / j.len()).max(200);
            let mut best = [f64::MAX; 2];
            for _ in 0..1 {
                let t = Instant::now(); for _ in 0..n { match &l[..1] { "v" => drop(std::hint::black_box(serde_json::from_str::<Value>(j).unwrap())), "d" => drop(std::hint::black_box(serde_json::from_str::<TextDocument>(j).unwrap())), _ => drop(std::hint::black_box(serde_json::from_str::<PrimTree>(j).unwrap())) } } best[0] = best[0].min(t.elapsed().as_secs_f64() * 1e9 / n as f64);
                let vs: Vec<_> = (0..n).map(|_| v.clone()).collect(); let t = Instant::now(); for v in vs { match &l[..1] { "v" => drop(std::hint::black_box(serde_json::from_value::<Value>(v).unwrap())), "d" => drop(std::hint::black_box(serde_json::from_value::<TextDocument>(v).unwrap())), _ => drop(std::hint::black_box(serde_json::from_value::<PrimTree>(v).unwrap())) } } best[1] = best[1].min(t.elapsed().as_secs_f64() * 1e9 / n as f64);
            }
            println!("{:>8.0} ns {:>8.0} ns  {} bytes {}", best[0], best[1], j.len(), &l[..l.len().min(40)]);
        }
    }
}
