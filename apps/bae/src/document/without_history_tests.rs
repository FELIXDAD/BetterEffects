//! Save As without the edit history: taken apart, the new file has what is seen and nothing of
//! how it came about, and the open project and its file are as they were.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use bae_model::{AuthorId, Stage, Sublayer, SublayerId};
use bae_sync::Line;
use bae_ui::Invocation;

use super::single_file_tests::{close, create, footage, has, link, opened, until};
use super::{Document, Outcome};

/// Read in the project's own file, and in no copy without the history.
const SECRETS: [&str; 11] = [
    "alice-geheim",
    "bob-geheim",
    "gehilfe",
    "GeheimeVersion",
    "GeheimerZweig",
    "NurImZweig",
    "GeloeschteComp",
    "entferntes",
    "AlterName",
    "VerdeckterName",
    "MeinPlatz",
];
/// What the user wrote.
const NOTE: &str = "siehe /Users/me/notiz.txt";

fn run(doc: &mut Document, id: &str, params: serde_json::Value) {
    let done = doc.run(&Invocation::with_params(id, params));
    assert!(matches!(done, Outcome::Changed), "{id}");
}

fn text(doc: &mut Document, path: &str, attr: &str, text: &str) {
    let value = serde_json::json!({ "type": "string", "value": text });
    let params = serde_json::json!({ "path": path, "attr": attr, "value": value });
    run(doc, "attr.set", params);
}

fn author(name: &str) -> AuthorId {
    AuthorId::new(name).unwrap()
}

struct Files {
    dir: tempfile::TempDir,
    /// Where copies go, far from most of the footage.
    out: PathBuf,
}

/// A project two people and an agent worked on, with a version, a branch, and footage that was
/// removed again, saved as `Film.<kind>`.
fn worked_on(kind: &str) -> (Files, Document) {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("a/b/c/d/e/f");
    let client = dir.path().join("GeheimerKunde");
    fs::create_dir_all(out.join("shots")).unwrap();
    fs::create_dir_all(&client).unwrap();
    let file = |path: PathBuf, content: &str| {
        fs::write(&path, content.repeat(100)).unwrap();
        path
    };
    let near = file(out.join("shots/near.mov"), "near footage ");
    let far = file(client.join("far.mov"), "far footage ");
    let removed = file(client.join("entferntes.mov"), "REMOVED FOOTAGE ");

    let path = dir.path().join(format!("Film.{kind}"));
    let mut alice = Document::new(None);
    alice.author = author("user:alice-geheim");
    for comp in ["/Film", "/Titel", "/GeloeschteComp"] {
        create(&mut alice, comp);
    }
    for (name, file) in [("/near", &near), ("/far", &far), ("/removed", &removed)] {
        footage(&mut alice, name, file);
    }
    text(&mut alice, "/Film", "name", "AlterName");
    text(&mut alice, "/Film", "name", "Der Film");
    text(&mut alice, "/Titel", "name", "VerdeckterName");
    text(&mut alice, "/Titel", "comment", NOTE);
    alice.save_as(&path).unwrap();
    drop(alice);

    let mut bob = opened(&path);
    bob.author = author("user:bob-geheim");
    bob.create_version("GeheimeVersion", "").unwrap();
    bob.create_branch("GeheimerZweig", "", None).unwrap();
    create(&mut bob, "/NurImZweig");
    bob.switch_line(&Line::Main).unwrap();
    for gone in ["/GeloeschteComp", "/removed"] {
        run(&mut bob, "prim.delete", serde_json::json!({ "path": gone }));
    }
    let agents = SublayerId::new("agent/gehilfe").unwrap();
    let stage = &mut bob.project.stage;
    let target = stage.edit_target().clone();
    stage
        .insert_sublayer(Sublayer::new(agents.clone()), 0)
        .unwrap();
    stage.set_edit_target(&agents).unwrap();
    let edit = serde_json::json!({
        "path": "/Titel", "attr": "name", "value": { "type": "string", "value": "Titel vom Agenten" },
    });
    bae_model::CommandRegistry::with_builtins()
        .execute(stage, &author("agent:gehilfe"), "attr.set", edit)
        .unwrap();
    stage.set_edit_target(&target).unwrap();
    bob.set_manifest_field("workspace", Some("MeinPlatz".into()));
    bob.save().unwrap();
    // One more edit, which is not saved.
    create(&mut bob, "/Ungespeichert");
    (Files { dir, out }, bob)
}

/// Everything in the project's file at `path`, as text: its bytes, its entries unpacked, and
/// each edit in its documents with who made it.
fn all_text(path: &Path) -> String {
    use std::io::Read as _;
    let mut bytes = fs::read(path).unwrap();
    let mut text = String::new();
    let mut zip = bae_model::project::open_zip(fs::File::open(path).unwrap()).unwrap();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let name = entry.name().unwrap().into_owned();
        let mut content = Vec::new();
        entry.read_to_end(&mut content).unwrap();
        if name.ends_with(".loro") {
            let doc = bae_model::loro::LoroDoc::new();
            doc.import(&content).unwrap();
            let all = doc.export_json_updates(&Default::default(), &doc.oplog_vv());
            text += &serde_json::to_string(&all.unwrap()).unwrap();
        }
        text += &name;
        bytes.extend(content);
    }
    text + &String::from_utf8_lossy(&bytes)
}

/// The names of the entries, one right after the other: no byte of the file at `path` belongs
/// to none.
fn entries(path: &Path) -> Vec<String> {
    let mut zip = bae_model::project::open_zip(fs::File::open(path).unwrap()).unwrap();
    let mut places = BTreeMap::new();
    for i in 0..zip.len() {
        let entry = zip.by_index_raw(i).unwrap();
        let end = entry.data_start().unwrap() + entry.compressed_size();
        places.insert(
            entry.header_start(),
            (end, entry.name().unwrap().into_owned()),
        );
    }
    let mut at = 0;
    for (start, (end, name)) in &places {
        assert_eq!(*start, at, "something is before {name}");
        at = *end;
    }
    assert_eq!(zip.central_directory_start(), at);
    let mut names: Vec<String> = places.into_values().map(|(_, name)| name).collect();
    names.sort();
    names
}

/// What is seen: every prim in its order, its name and its comment.
fn seen(stage: &Stage) -> Vec<(String, Option<String>, Option<String>)> {
    let said = |path: &bae_model::PrimPath, attr: &str| {
        let prim = stage.prim(path)?;
        prim.value(attr)?.as_str().map(str::to_owned)
    };
    let paths = stage.traverse().into_iter();
    paths
        .map(|p| (p.to_string(), said(&p, "name"), said(&p, "comment")))
        .collect()
}

#[test]
fn a_file_without_history_has_only_what_is_seen() {
    for kind in ["bae", "baez"] {
        let (files, mut doc) = worked_on(kind);
        let film = files.dir.path().join(format!("Film.{kind}"));
        let before = all_text(&film);
        for secret in SECRETS {
            assert!(before.contains(secret), "the check finds {secret}");
        }
        let was = (
            fs::read(&film).unwrap(),
            doc.stage().revision(),
            seen(doc.stage()),
        );

        for to in ["bae", "baez"] {
            let what = format!("{kind} to {to}");
            let copy = files.out.join(format!("Weg.{to}"));
            // In the place of a file full of history.
            fs::copy(&film, &copy).unwrap();
            doc.save_without_history(&copy).unwrap();

            let after = all_text(&copy);
            for secret in SECRETS {
                assert!(!after.contains(secret), "{what}: {secret}");
            }
            assert!(!after.contains("REMOVED FOOTAGE"), "{what}");
            assert!(after.contains(NOTE), "{what}: what the user wrote");
            let mut expected = vec!["project.json", "sublayers/root.loro"];
            if to == "baez" || kind == "baez" {
                expected.splice(0..0, ["assets/far.mov", "assets/near.mov"]);
            }
            assert_eq!(entries(&copy), expected, "{what}");
            let ids = [&film, &copy].map(|file| bae_model::project::file_id(file));
            assert!(
                ids[1].is_some() && ids[0] != ids[1],
                "{what}: its own project"
            );

            // The same to look at, with its footage.
            let there = bae_package::open_project(&copy).unwrap();
            assert_eq!(seen(&there.project.stage), was.2, "{what}");
            assert_eq!(there.missing(), [], "{what}");

            // The user is told what still names a folder; only far footage does by itself.
            let told = doc.take_seen().expect("said once");
            assert_eq!(doc.take_seen(), None);
            let far = usize::from(kind == "bae" && to == "bae");
            assert_eq!(told.far, far, "{what}");
            assert_eq!(after.contains("GeheimerKunde"), far > 0, "{what}");
            assert!(
                matches!(&told.says[..], [place] if place.starts_with("Titel vom Agenten")),
                "{what}: {:?}",
                told.says
            );
            assert!(told.left_out.is_empty(), "{what}: {:?}", told.left_out);
            let (text, more) = crate::files::seen_text(&copy, &told);
            assert!(more && text.contains(&told.says[0]), "{text}");
        }

        // The open project and its file did not notice.
        assert_eq!(fs::read(&film).unwrap(), was.0);
        assert_eq!(doc.stage().revision(), was.1);
        assert_eq!(doc.location(), Some(film.as_path()));
        assert!(doc.is_dirty(), "its last edit is still not saved");
        doc.save().unwrap();
        assert!(all_text(&film).contains("GeheimeVersion"));

        // On a branch it is the branch that is seen.
        let branch = doc.versions().lock().history.branches()[0].id.clone();
        doc.switch_line(&Line::Branch(branch)).unwrap();
        let copy = files.out.join("Zweig.bae");
        doc.save_without_history(&copy).unwrap();
        assert!(has(&opened(&copy), "/NurImZweig"));
        assert!(!all_text(&copy).contains("GeheimerZweig"));
    }
}

/// Written by the save thread; stopped it leaves what was there.
#[test]
fn it_is_written_in_the_background_and_can_be_stopped() {
    let (files, mut doc) = worked_on("bae");
    let (tx, woken) = std::sync::mpsc::channel();
    doc.save_on_worker(std::sync::Arc::new(move || {
        let _ = tx.send(());
    }));
    let copy = files.out.join("Weg.baez");
    fs::write(&copy, b"something else").unwrap();
    let limit = std::time::Duration::from_secs(20);
    doc.save_without_history(&copy).unwrap();
    doc.cancel_save();
    woken.recv_timeout(limit).unwrap();
    let done = doc.poll_save().unwrap();
    // (It may have been faster.)
    if let Err(error) = &done.result {
        assert!(error.is::<super::SaveCanceled>(), "{error:#}");
        assert_eq!(fs::read(&copy).unwrap(), b"something else");
    }
    doc.save_without_history(&copy).unwrap();
    assert!(doc.is_saving());
    woken.recv_timeout(limit).unwrap();
    let done = doc.poll_save().unwrap();
    assert!(done.result.is_ok() && done.copy, "{done:?}");
    assert_eq!(done.target, copy);
    assert!(doc.take_seen().is_some() && doc.is_dirty());
    assert!(has(&opened(&copy), "/Ungespeichert"));
}

/// Two people open the new file and work on it together like on any other.
#[test]
fn people_work_together_on_the_new_file() {
    let (files, mut doc) = worked_on("bae");
    let copy = files.out.join("Weg.bae");
    doc.save_without_history(&copy).unwrap();
    let mut ann = opened(&copy);
    link(&mut ann, "ann");
    create(&mut ann, "/FromAnn");
    let mut ben = opened(&copy);
    link(&mut ben, "ben");
    text(&mut ben, "/Titel", "name", "Von Ben");
    until("each other's edits", || {
        ann.pump_sync();
        ben.pump_sync();
        let named = seen(ann.stage())
            .iter()
            .any(|(_, name, _)| name.as_deref() == Some("Von Ben"));
        named && has(&ben, "/FromAnn")
    });
    let together = seen(ann.stage());
    close(ben);
    close(ann);
    assert_eq!(seen(opened(&copy).stage()), together);
}
