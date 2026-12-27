//! Scripts see the same whether there is a window ([`crate::SharedSession`]) or not
//! ([`bae_host::view::View`]).

use bae_model::{FrameRate, PrimPath, Time};
use bae_motion::query::CompInfo;
use bae_script::{ScriptClipboard, ScriptSelection, ScriptView};

fn path(text: &str) -> PrimPath {
    PrimPath::new(text).unwrap()
}

/// What a script does with the view.
type Step<'a> = &'a dyn Fn(&dyn ScriptView);

#[test]
fn scripts_see_the_same_without_a_window() {
    let mut stage = bae_model::Stage::new();
    let author = bae_model::AuthorId::new("user:test").unwrap();
    let mut reg = bae_model::CommandRegistry::with_builtins();
    bae_motion::register_commands(&mut reg);
    let comps: Vec<CompInfo> = ["A", "B"]
        .into_iter()
        .map(|name| {
            let params = serde_json::json!({"name": name, "width": 64, "height": 64,
                "fps": 25, "duration": Time::from_seconds(4.0)});
            let made = reg.execute(&mut stage, &author, "comp.create", params);
            let made = path(made.unwrap().output["path"].as_str().unwrap());
            bae_motion::query::comp_info(&stage, &made).unwrap()
        })
        .collect();
    assert_eq!(comps[0].frame_rate, FrameRate::FPS_25);
    let [a, b] = [&comps[0], &comps[1]];
    let layer = path(&format!("{}/layers/One", a.path));
    let effect = path(&format!("{layer}/effects/Blur"));
    let animator = path(&format!("{layer}/animators/Animator_1"));
    let selected = |comp: &CompInfo| ScriptSelection {
        comp: Some(comp.path.clone()),
        layers: vec![layer.clone()],
        groups: vec![effect.clone(), animator.clone()],
        props: vec![(layer.clone(), "opacity".into())],
        items: vec![b.path.clone()],
        ..ScriptSelection::default()
    };
    let (window, none) = (
        crate::SharedSession::default(),
        bae_host::view::View::default(),
    );
    let steps: [(&str, Step<'_>); 9] = [
        ("start", &|_| {}),
        ("no comp is open", &|v| v.set_selection(selected(a))),
        ("open", &|v| v.open_comp(&a.path)),
        ("select", &|v| v.set_selection(selected(a))),
        ("time between frames", &|v| {
            v.set_time(a, Time::from_seconds(1.23))
        }),
        ("time after the end", &|v| {
            v.set_time(b, Time::from_seconds(9.0))
        }),
        ("open it again", &|v| v.open_comp(&a.path)),
        ("another comp's selection", &|v| {
            v.set_selection(selected(b))
        }),
        ("another comp", &|v| v.open_comp(&b.path)),
    ];
    for (what, step) in steps {
        for view in [&window as &dyn ScriptView, &none] {
            step(view);
        }
        assert_eq!(window.selection(), none.selection(), "{what}");
        for comp in &comps {
            assert_eq!(window.time(&comp.path), none.time(&comp.path), "{what}");
        }
    }
    assert_eq!(none.selection().time, Time::from_seconds(3.96));
    for view in [&window as &dyn ScriptView, &none] {
        view.set_clipboard(ScriptClipboard::Layers(Vec::new()));
        assert!(matches!(view.clipboard(), ScriptClipboard::Empty));
    }
}
