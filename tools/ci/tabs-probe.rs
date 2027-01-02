use bae_model::{AuthorId, CommandRegistry, PrimPath, Stage};
use bae_ui_motion::Session;
use serde_json::json;
use std::hint::black_box;
use std::time::Instant;

fn main() {
    let mut registry = CommandRegistry::with_builtins();
    bae_motion::register_commands(&mut registry);
    let mut stage = Stage::new();
    let mut create = |id: &str, params| {
        let output = registry
            .execute(&mut stage, &AuthorId::system(), id, params)
            .unwrap()
            .output;
        PrimPath::new(output["path"].as_str().unwrap()).unwrap()
    };
    let mut s = Session::default();
    let mut saved = json!([{}, {}]);
    for i in 0..8 {
        let comp = create(
            "comp.create",
            json!({"width":640,"height":360,"fps":30,"name":format!("Tab{i}")}),
        );
        s.open_comp(&comp);
        let mut tab = json!({"timeline":[0.125,12345,0.5],"viewer":[null,[1.5,-8.25],true],
            "graph":true,"expanded":[],"folded":{},"closed":{},"layers":[],"props":[],"keys":[],"curves":[]});
        for j in 0..12 {
            let path = create(
                "layer.create",
                json!({"comp":comp,"kind":"solid","name":format!("Layer{j}")}),
            );
            let row = format!("{path}#transform");
            let what = json!({"Attrs":["position","scale"]});
            saved[1][path.as_str()] = what.clone();
            tab["expanded"].as_array_mut().unwrap().push(json!(path));
            tab["closed"][row] = what.clone();
            tab["folded"][path.as_str()] = what;
            tab["layers"].as_array_mut().unwrap().push(json!(path));
            for name in ["curves", "props"] {
                tab[name]
                    .as_array_mut()
                    .unwrap()
                    .push(json!([path, "opacity"]));
            }
            tab["keys"]
                .as_array_mut()
                .unwrap()
                .push(json!({"path":path,"attr":"opacity","time":j}));
        }
        saved[0][comp.as_str()] = tab;
    }
    s.restore_tabs(&stage, &saved);
    assert_eq!(s.reveal.len(), 96);
    assert_eq!(s.selected_keys.len(), 12);
    assert_eq!(s.tab_state()[0].as_object().unwrap().len(), 8);
    let repeats = if cfg!(debug_assertions) { 2 } else { 320 };
    let t = Instant::now();
    for _ in 0..repeats {
        black_box(s.tab_state());
    }
    println!("save {}", t.elapsed().as_nanos() / repeats);
    let t = Instant::now();
    for _ in 0..repeats {
        s.restore_tabs(black_box(&stage), black_box(&saved));
    }
    println!("restore {}", t.elapsed().as_nanos() / repeats);
    assert_eq!(s.selected_keys.len(), 12);
}
