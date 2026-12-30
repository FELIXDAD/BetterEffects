//! The app's scripts without its window: what a script answers.

use bae_model::{AuthorId, CommandRegistry, DynCommand, Stage};
use bae_script::{RUN_SCRIPT, ScriptReport};
use serde_json::{Value, json};

pub(crate) struct App {
    pub app: bae_app::App,
    reg: CommandRegistry,
    pub stage: Stage,
}

impl App {
    /// `setup` is run first.
    pub fn new(setup: &str) -> Self {
        let mut b = bae_app::AppBuilder::new();
        b.add_module(bae_motion::MotionModule)
            .add_module(bae_ui::UiModule)
            .add_module(crate::MotionUiModule);
        let mut app = b.build();
        let mut reg = CommandRegistry::with_builtins();
        for e in app.registry::<dyn DynCommand>().snapshot().iter() {
            let _ = reg.register_dyn(e.item().clone());
        }
        let mut this = Self {
            app,
            reg,
            stage: Stage::new(),
        };
        this.run(setup);
        this
    }

    pub fn script(&mut self, source: &str) -> ScriptReport {
        let source = format!(
            r#"function no(f) {{ try {{ f(); return "taken"; }} catch (e) {{ return e.message.replace("After Effects error: ", ""); }} }}
               {source}"#
        );
        let author = AuthorId::new("user:test").unwrap();
        let out = self
            .reg
            .execute(
                &mut self.stage,
                &author,
                RUN_SCRIPT,
                json!({"source": source}),
            )
            .unwrap();
        serde_json::from_value(out.output).unwrap()
    }

    pub fn run(&mut self, source: &str) -> Value {
        let r = self.script(source);
        assert_eq!(r.error, None, "{source}");
        r.result
    }
}

/// A Cut with keys selected must reach the Timeline, never layer.delete.
#[test]
fn a_panel_cut_with_selected_keys_leaves_the_layer_for_the_timeline() {
    let mut app = App::new("0");
    let source = r#"
        var c = app.project.items.addComp("Main", 64, 64, 1, 5, 25);
        var layer = c.layers.addSolid([1,0,0], "Card", 32, 32, 1);
        c.openInViewer();
        layer.opacity.setValueAtTime(1, 45);
        layer.opacity.setSelectedAtKey(1, true);
        app.executeCommand(18);
        c.numLayers;
    "#;
    let result = app
        .reg
        .execute(
            &mut app.stage,
            &AuthorId::new("user:test").unwrap(),
            RUN_SCRIPT,
            json!({"source":source, "session":"main", "waits":true}),
        )
        .unwrap();
    let comp = &bae_motion::query::comps(&app.stage)[0];
    assert_eq!(bae_motion::query::comp_layers(&app.stage, comp).len(), 1);
    assert_eq!(result.output["waits"]["menu"], 18, "{}", result.output);
}

/// Numbers alike, whether whole or not.
fn same(got: &Value, want: &Value) -> bool {
    match (got, want) {
        (Value::Number(a), Value::Number(b)) => {
            (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() < 1e-6
        }
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|w| same(v, w)))
        }
        _ => got == want,
    }
}

#[track_caller]
pub(crate) fn check(got: &Value, want: &Value) {
    assert!(same(got, want), "got {got}\nwant {want}");
}
