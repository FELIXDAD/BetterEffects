//! Edit ▸ Paste of layers that were copied in After Effects, and Edit ▸ Copy to After Effects.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use bae_model::PrimPath;

use super::*;
use crate::actions::ids;
use crate::after_effects::{Ae, Link, Said, Unlike, What, Why, Writer};
use crate::artwork::Source;

/// Ten layers as After Effects 26 gives them (`bae-motion`'s test of the command has them, too).
const LAYERS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../bae-motion/tests/from_ae/layers.bae-interchange.json"
);

/// The clipboard: its number, and what After Effects has there for Premiere.
#[derive(Default)]
struct Clipboard(AtomicU64, Mutex<Option<String>>);

impl Clipboard {
    fn copy(&self, clips: Option<&[&str]>) {
        let clip = |name: &&str| format!("<SubClip ObjectID=\"7\"><Name>{name}</Name></SubClip>");
        let xml = clips.map(|clips| clips.iter().map(clip).collect());
        *self.1.lock().unwrap() = xml;
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

impl Source for Clipboard {
    fn sequence(&self) -> Option<u64> {
        Some(self.0.load(Ordering::Relaxed))
    }
    fn glance(&self) -> (Option<u64>, bool) {
        (self.sequence(), false)
    }
    fn native(&self) -> Option<Vec<u8>> {
        None
    }
    fn pdf(&self) -> Option<Vec<u8>> {
        None
    }
    fn text(&self) -> Option<String> {
        None
    }
    fn has_ae_layers(&self) -> bool {
        self.1.lock().unwrap().is_some()
    }
    fn ae_exchange(&self) -> Option<String> {
        self.1.lock().unwrap().clone()
    }
}

/// An After Effects in whose comp those ten layers are selected.
struct Fake(Result<(), &'static str>);

impl Ae for Fake {
    fn version(&self) -> Option<u32> {
        Some(26)
    }
    fn ask(&self, what: What, file: &Path) -> Result<Said, Why> {
        self.0.map_err(str::to_owned)?;
        let layers = match what {
            What::Copy => {
                std::fs::copy(LAYERS, file).unwrap();
                10
            }
            What::Paste => std::fs::read_to_string(file).unwrap().lines().count(),
        };
        let comp = "Scene".to_owned();
        Ok(Said {
            layers,
            comp,
            project: None,
        })
    }
}

/// What the ten show: AE's clips for Premiere of them.
const CLIPS: [&str; 8] = [
    "Solid",
    "Animated",
    "still.png",
    "film.mov",
    "Inner",
    "Deep",
    "Leaf",
    "Adjustment",
];

fn window(h: &mut Harness, ae: impl Ae + 'static) -> (Arc<Clipboard>, mpsc::Receiver<Invocation>) {
    bae_motion::effect::register_effect_commands(&mut h.reg, Arc::default());
    // It knows no effects. (Another test may have given this process some.)
    h.resources.insert(crate::effects::EffectRegistries {
        defs: Arc::default(),
        infos: Arc::default(),
    });
    let clipboard = Arc::new(Clipboard::default());
    h.session().lock().artwork.source = Some(clipboard.clone());
    let (send, sent) = mpsc::channel();
    let send = Mutex::new(send);
    let actions = bae_ui::Actions::new(move |i| send.lock().unwrap().send(i).unwrap());
    h.resources.insert(actions);
    h.resources.insert(Link(Arc::new(ae)));
    (clipboard, sent)
}

// The saved AE scene contains all eleven layers. Its original selection omitted
// the null. Replay the top-to-bottom selection in tools/ae/clipboard/round_trip.py
// without changing the saved layer data or accessing the desktop clipboard.
#[test]
fn all_eleven_layers_paste_in_order_with_their_parent() {
    const ORDER: [&str; 11] = [
        "Light",
        "Camera",
        "Adjustment",
        "Null",
        "Precomp",
        "Film",
        "Still",
        "Shape",
        "Text",
        "Animated",
        "Solid",
    ];
    struct Selection;
    impl Ae for Selection {
        fn version(&self) -> Option<u32> {
            Some(26)
        }
        fn ask(&self, what: What, file: &Path) -> Result<Said, Why> {
            assert!(matches!(what, What::Copy));
            let mut scene: serde_json::Value =
                serde_json::from_slice(&std::fs::read(LAYERS).unwrap()).unwrap();
            scene["copied"]["layers"] =
                serde_json::json!(ORDER.map(|name| format!("/comps/Scene/layers/{name}")));
            std::fs::write(file, serde_json::to_vec(&scene).unwrap()).unwrap();
            Ok(Said {
                layers: ORDER.len(),
                comp: "Scene".into(),
                project: None,
            })
        }
    }

    let mut h = Harness::new();
    let (comp, solid, _) = h.comp_with_layers();
    let mut tl = TimelinePanel::default();
    let (clipboard, sent) = window(&mut h, Selection);
    h.session().lock().selected_layers = vec![solid.clone()];
    let mut clips = CLIPS.to_vec();
    clips.push("空 1");
    clipboard.copy(Some(&clips));
    h.action(&mut tl, Invocation::new(ids::PASTE));
    let paste = next(&sent);
    assert_eq!(paste.id, "layer.paste_from_ae", "{paste:?}");
    h.exec(&paste);
    h.frame("timeline", &mut tl, Vec::new());
    let layers = query::comp_layers(&h.stage, &comp);
    assert_eq!(layers.len(), 13);
    assert_eq!(layers[12], solid);
    let inserted = &layers[1..12];
    assert_eq!(h.session().lock().selected_layers, inserted);
    let names: Vec<_> = inserted
        .iter()
        .map(|path| query::display_name_of(&h.stage, path))
        .collect();
    assert_eq!(names, ORDER);
    let parent = h
        .stage
        .prim(&inserted[10])
        .unwrap()
        .value("parent")
        .unwrap();
    assert_eq!(parent.as_prim_ref(), Some(&inserted[3]));
    let keys = query::attr_spec(&h.stage, &inserted[10], "transform:position").unwrap();
    assert_eq!(keys.keyframes.len(), 2);
}

fn next(sent: &mpsc::Receiver<Invocation>) -> Invocation {
    sent.recv_timeout(Duration::from_secs(20)).unwrap()
}

/// The alert that comes up, after what [`next`] gives; closes it.
fn alert(h: &Harness) -> String {
    let (dialogs, end) = (h.dialogs(), Instant::now() + Duration::from_secs(5));
    while dialogs.lock().open.is_none() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(2));
    }
    format!("{:?}", dialogs.lock().open.take())
}

#[test]
fn layers_copied_in_after_effects_are_pasted() {
    let mut h = Harness::new();
    let (comp, solid, _) = h.comp_with_layers();
    let mut tl = TimelinePanel::default();
    let (clipboard, sent) = window(&mut h, Fake(Ok(())));
    let layers = |h: &Harness| query::comp_layers(&h.stage, &comp);
    h.session().lock().selected_layers = vec![solid.clone()];

    clipboard.copy(Some(&CLIPS));
    h.action(&mut tl, Invocation::new(ids::PASTE));
    let paste = next(&sent);
    assert_eq!(paste.id, "layer.paste_from_ae");
    h.exec(&paste);
    h.frame("timeline", &mut tl, Vec::new());
    let all = layers(&h);
    assert_eq!(
        (all.len(), all.last()),
        (12, Some(&solid)),
        "above the selected one"
    );
    assert_eq!(h.session().lock().selected_layers, all[1..11]);
    // This BAE has no such effect, and that is said.
    let said = alert(&h);
    assert!(said.contains("Gaussian"), "{said}");

    // At the current time: the first of them begins there.
    let info = query::comp_info(&h.stage, &comp).unwrap();
    let second = Time::from_seconds(1.0);
    h.session().lock().set_time(&info, second);
    h.action(&mut tl, Invocation::new(ids::PASTE_AT_TIME));
    h.exec(&next(&sent));
    let first = &layers(&h)[1..11];
    let first = first
        .iter()
        .map(|l| query::layer_timing(&h.stage, l).in_point)
        .min();
    assert_eq!(first, Some(second));

    // Something else is selected there by now: nothing is pasted, and that is said.
    clipboard.copy(Some(&["Another"]));
    h.action(&mut tl, Invocation::new(ids::PASTE));
    let said = next(&sent);
    assert_eq!(said.id, bae_ui::action::ids::NOTICE);
    assert!(
        said.params["text"]
            .to_string()
            .contains("Copy the layers again"),
        "{said:?}"
    );
    assert_eq!(layers(&h).len(), 22);

    // Copied in BAE after it: that is pasted.
    h.session().lock().selected_layers = vec![solid.clone()];
    let copied = h.action(&mut tl, Invocation::new(ids::COPY));
    h.apply(copied);
    let pasted = h.action(&mut tl, Invocation::new(ids::PASTE));
    h.apply(pasted);
    assert_eq!(layers(&h).len(), 23);
    assert!(sent.try_recv().is_err());
}

#[test]
fn why_after_effects_gives_nothing_is_said() {
    let mut h = Harness::new();
    let (comp, ..) = h.comp_with_layers();
    let mut tl = TimelinePanel::default();
    let (clipboard, sent) = window(&mut h, Fake(Err("it has a dialog open")));
    clipboard.copy(Some(&CLIPS));
    h.action(&mut tl, Invocation::new(ids::PASTE));
    assert_eq!(next(&sent).params["text"], "it has a dialog open");
    assert_eq!(query::comp_layers(&h.stage, &comp).len(), 2);
}

#[test]
fn layers_go_to_after_effects_alone() {
    let mut h = Harness::new();
    let (_, solid, _) = h.comp_with_layers();
    let mut tl = TimelinePanel::default();
    let (_, sent) = window(&mut h, Fake(Ok(())));
    // Its "file": a line for each layer of the comp.
    let write = |stage: &Stage, _: Option<&Path>, to: &Path, version: u32| {
        assert_eq!(version, 26);
        let comps = query::comps(stage);
        assert_eq!(comps.len(), 1);
        let layers: Vec<PrimPath> = query::comp_layers(stage, &comps[0]);
        let names = layers
            .iter()
            .map(|l| query::display_name_of(stage, l) + "\n");
        std::fs::write(to, names.collect::<String>()).map_err(|e| e.to_string())?;
        Ok(Unlike {
            lacks: vec!["a thing AE has no place for".to_owned()],
            fonts: vec!["NoSuchFont".to_owned()],
        })
    };
    h.resources.insert(Writer(Arc::new(write)));
    let before = h.stage.flatten();
    h.session().lock().selected_layers = vec![solid];
    let keys = bae_ui::Keymap::new("test", crate::actions::bindings().bindings);
    let modifiers = egui::Modifiers::ALT | egui::Modifiers::SHIFT;
    let binding = keys
        .match_event(egui::Key::E, None, modifiers, Some("timeline"))
        .expect("Alt+Shift+E with the Timeline focused");
    assert_eq!(binding.action, ids::COPY_TO_AE);
    h.action(&mut tl, binding.invocation());
    let said = next(&sent);
    assert!(
        said.params["text"].to_string().contains("“Scene”"),
        "{said:?}"
    );
    assert!(said.params["text"].to_string().contains('1'), "{said:?}");
    assert_eq!(h.stage.flatten(), before);
    // What is not in it is said; that comes right after the line.
    let said = alert(&h);
    assert!(said.contains("no place for") && said.contains("NoSuchFont"));
}

#[test]
fn where_the_layers_went_is_said_with_more_than_one_after_effects() {
    let said = |project: Option<&str>| {
        let project = project.map(str::to_owned);
        let comp = "Scene".to_owned();
        let layers = 2;
        Said {
            layers,
            comp,
            project,
        }
        .text()
    };
    assert!(!said(None).contains("More than one"));
    let saved = said(Some("film.aep"));
    assert!(saved.contains("“Scene” of the project “film.aep”") && saved.contains("More than one"));
    assert!(said(Some("")).contains("never saved"));
}
