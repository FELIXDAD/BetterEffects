//! Files are read beside the window: it goes on, and says that something is coming.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use bae_ui::PanelContext;
use serde_json::json;

use super::Harness;
use crate::import::{ReadingPatience, Shown, poll_reading, read, reading_rows};
use crate::project::ProjectPanel;

/// What `f` asks for, as a dialog of the window.
fn asked(h: &Harness, f: impl FnOnce(&mut PanelContext<'_>)) -> Vec<bae_ui::Invocation> {
    let id = bae_ui::PanelId::new("dialog");
    let mut requests = bae_ui::PanelRequests::default();
    let (stage, author, resources) = (&h.stage, &h.author, &h.resources);
    let mut cx = PanelContext::new(&id, "", stage, author, resources, &mut requests);
    f(&mut cx);
    requests.invocations
}

fn make_folder(cx: &mut PanelContext<'_>, name: &str) {
    cx.invoke_with("folder.create", json!({ "name": name }));
}

/// A file that takes long: the window goes on, the Project panel has a row for it, which is not
/// in the project; what comes in the end is imported.
#[test]
fn the_window_does_not_wait_for_a_file() {
    let mut h = Harness::new();
    h.resources
        .insert(ReadingPatience(Duration::from_millis(20)));
    let mut project = ProjectPanel::default();
    let (release, held) = mpsc::channel::<()>();
    let began = Instant::now();
    let now = asked(&h, |cx| {
        let work = move || {
            let _ = held.recv();
            "came"
        };
        let rows = Shown::Rows(vec!["slow.mov".into()]);
        read(cx, rows, work, make_folder);
    });
    assert!(began.elapsed() < Duration::from_secs(5), "it did not wait");
    assert!(now.is_empty(), "nothing is imported yet: {now:?}");
    assert!(asked(&h, poll_reading).is_empty());
    let session = h.session();
    assert_eq!(reading_rows(&session.lock().reading), ["slow.mov"]);
    let revision = h.stage.revision();
    h.frame("project", &mut project, Vec::new());
    assert_eq!(project.reading_rows, 1, "it has a row");
    assert_eq!(h.stage.revision(), revision, "and is not in the project");

    release.send(()).unwrap();
    let began = Instant::now();
    let then = loop {
        let then = asked(&h, poll_reading);
        if !then.is_empty() || began.elapsed() > Duration::from_secs(20) {
            break then;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let ids: Vec<_> = then.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(ids, ["folder.create"]);
    assert!(session.lock().reading.is_empty());
    h.frame("project", &mut project, Vec::new());
    assert_eq!(project.reading_rows, 0);
}

/// Another project is open when it comes: it is not for that one.
#[test]
fn what_was_read_for_another_project_is_dropped() {
    let mut h = Harness::new();
    h.resources.insert(ReadingPatience(Duration::ZERO));
    let (release, held) = mpsc::channel::<()>();
    let now = asked(&h, |cx| {
        let work = move || {
            let _ = held.recv();
            "came"
        };
        let item = Shown::Notice("a.mov".into());
        read(cx, item, work, make_folder);
    });
    let said: Vec<_> = now.iter().map(|i| &i.params["text"]).collect();
    assert_eq!(said.len(), 1, "the status bar says that it takes a while");
    assert!(said[0].as_str().unwrap().contains("a.mov"), "{said:?}");
    h.session().replace_project();
    drop(release);
    std::thread::sleep(Duration::from_millis(50));
    assert!(asked(&h, poll_reading).is_empty());
}

/// What is read at once is used in the same frame, as if there were no thread.
#[test]
fn what_is_there_at_once_is_used_at_once() {
    let h = Harness::new();
    let now = asked(&h, |cx| {
        read(cx, Shown::Rows(Vec::new()), || "now", make_folder)
    });
    assert_eq!(now.len(), 1);
    assert!(h.session().lock().reading.is_empty());
}

/// Said once; taken back when it is not so any more; and not said again.
#[test]
fn a_decoder_that_does_not_answer_is_said_once() {
    let h = Harness::new();
    let said = |silent| {
        let tell = |cx: &mut PanelContext<'_>| crate::import::tell_of_decoder(&h.ctx, cx, silent);
        let texts = asked(&h, tell).into_iter();
        let texts = texts.map(|i| i.params["text"].as_str().unwrap_or_default().to_owned());
        texts.collect::<Vec<_>>()
    };
    assert!(said(false).is_empty());
    let first = said(true);
    assert_eq!(first.len(), 1);
    assert!(first[0].contains("restart"), "{first:?}");
    assert!(said(true).is_empty());
    assert_eq!(said(false), [""], "the notice goes");
    assert!(said(true).is_empty());
}
