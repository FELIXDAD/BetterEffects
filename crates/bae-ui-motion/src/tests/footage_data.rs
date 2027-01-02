use super::*;
use crate::footage_data::{Drag, check};
use bae_ui::data::{Entry, install};
use std::fs;
use std::sync::Arc;

#[test]
fn rejects_broken_contributions_before_import() {
    let dir = tempfile::tempdir().unwrap();
    for (kind, file) in [
        ("picture", "grid.png"),
        ("video", "line.mov"),
        ("music", "beat.wav"),
        ("sound-effect", "tick.mp3"),
        ("model", "triangle.glb"),
        ("graphic", "dot.svg"),
        ("tutorial", "exercise.baez"),
    ] {
        let path = dir.path().join(file);
        fs::write(&path, b"broken").unwrap();
        assert!(check(kind, &path, b"broken").is_err(), "{kind}");
    }
    let path = dir.path().join("exercise.baez");
    fs::remove_file(&path).unwrap();
    bae_model::Project::new().save_as(&path).unwrap();
    check("tutorial", &path, &fs::read(&path).unwrap()).unwrap();
    let mut doc = br#"{"asset":{"version":"2.0"},"buffers":[{"uri":"../escape.bin"}]}"#.to_vec();
    while !doc.len().is_multiple_of(4) {
        doc.push(b' ');
    }
    let mut file = b"glTF\x02\0\0\0".to_vec();
    file.extend(((doc.len() + 20) as u32).to_le_bytes());
    file.extend((doc.len() as u32).to_le_bytes());
    file.extend(b"JSON");
    file.extend(doc);
    assert_eq!(
        check("model", &path, &file).unwrap_err(),
        "external GLB resource"
    );
}

fn drop_entry(h: &Harness, entry: &Entry, viewer: bool) -> PanelRequests {
    let mut result = PanelRequests::default();
    let mut events = Vec::new();
    pointer(&mut events, pos2(100., 100.), Some(true));
    pointer(&mut events, pos2(200., 120.), Some(false));
    let raw = RawInput {
        events,
        ..Default::default()
    };
    let id = PanelId::new("test");
    let _ = h.ctx.run_ui(raw, |ui| {
        let mut cx = PanelContext::new(&id, "test", &h.stage, &h.author, &h.resources, &mut result);
        egui::DragAndDrop::set_payload(ui.ctx(), Drag(entry.clone()));
        crate::footage_data::drop_on(ui, &mut cx, || None, viewer, false);
    });
    let deadline = hang_deadline();
    while h.dialogs().is_open() {
        assert!(std::time::Instant::now() < deadline, "import timed out");
        assert!(matches!(
            h.dialogs().lock().open,
            Some(crate::dialogs::Dialog::ImportData(_))
        ));
        result
            .invocations
            .extend(h.dialog_frame(vec![]).invocations);
        std::thread::yield_now();
    }
    result
}

#[test]
fn drag_into_project_and_comp_survives_uninstall_and_undo() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("grid.png");
    let mut png = png::Encoder::new(fs::File::create(&path).unwrap(), 2, 2);
    png.set_color(png::ColorType::Rgb);
    png.write_header()
        .unwrap()
        .write_image_data(&[127; 12])
        .unwrap();
    check("picture", &path, &fs::read(&path).unwrap()).unwrap();
    let picture = Entry {
        path,
        name: "Tiny grid".into(),
        kind: "picture".into(),
        id: "data:studio.grid".into(),
        category: "basics".into(),
        payload: Arc::new(()),
    };
    let svg = Entry {
        path: dir.path().join("dot.svg"),
        name: "Dot".into(),
        id: "data:studio.dot".into(),
        kind: "graphic".into(),
        category: "shape".into(),
        payload: Arc::new(()),
    };
    let source = br#"<svg width="20" height="20"><circle cx="10" cy="10" r="6"/></svg>"#;
    fs::write(&svg.path, source).unwrap();
    check("graphic", &svg.path, source).unwrap();
    let mut h = Harness::new();
    let dirs = bae_platform::AppDirs::under_root(dir.path());
    let copies = dirs.data.join("BAE Footage");
    h.resources.insert(dirs);
    let (comp, _, _) = h.comp_with_layers();
    let count = |h: &Harness| query::comp_layers(&h.stage, &comp).len();
    let before = count(&h);
    let spaces = Default::default();
    let maps = Default::default();
    install(vec![picture.clone(), svg.clone()].into(), &spaces, &maps);
    let mut panel = crate::effects::browser::EffectsPanel::default();
    panel.search("Tiny grid");
    assert!(h.labels("effects", &mut panel).contains(&picture.name));
    for viewer in [false, true] {
        let requests = drop_entry(&h, &picture, viewer);
        assert_eq!(requests.invocations.len(), 1);
        let item = &requests.invocations[0];
        assert_eq!(item.id, "item.import");
        assert_eq!(item.params["files"][0]["name"], picture.name);
        h.apply(requests);
        assert_eq!(count(&h), before + usize::from(viewer));
    }
    let requests = drop_entry(&h, &svg, true);
    h.apply(requests);
    assert_eq!(count(&h), before + 2);
    install(Arc::from([]), &spaces, &maps);
    assert!(!h.labels("effects", &mut panel).contains(&picture.name));
    assert!(drop_entry(&h, &picture, true).invocations.is_empty());
    let image = fs::read(&picture.path).unwrap();
    fs::remove_file(&picture.path).unwrap();
    fs::remove_file(&svg.path).unwrap();
    let kept: Vec<_> = fs::read_dir(copies).unwrap().collect();
    assert_eq!(kept.len(), 1);
    assert_eq!(fs::read(kept[0].as_ref().unwrap().path()).unwrap(), image);
    for expected in [before + 1, before] {
        h.stage.undo(&h.author).unwrap();
        assert_eq!(count(&h), expected);
    }
}

#[test]
fn exercise_cannot_depend_on_a_file_outside_the_package() {
    let dir = tempfile::tempdir().unwrap();
    let media = dir.path().join("grid.png");
    let mut png = png::Encoder::new(fs::File::create(&media).unwrap(), 1, 1);
    png.set_color(png::ColorType::Rgb);
    png.write_header()
        .unwrap()
        .write_image_data(&[127; 3])
        .unwrap();
    let mut h = Harness::new();
    h.run("item.import", json!({"files":[{"path":media}]}));
    let mut project = bae_model::Project::from_stage(h.stage);
    let loose = dir.path().join("linked.baez");
    project.save_as(&loose).unwrap();
    assert!(check("tutorial", &loose, &fs::read(&loose).unwrap()).is_err());
    let exercise = dir.path().join("embedded.baez");
    assert!(
        bae_package::embed::save_as(&mut project, &exercise)
            .unwrap()
            .is_empty()
    );
    fs::remove_file(media).unwrap();
    check("tutorial", &exercise, &fs::read(&exercise).unwrap()).unwrap();
    let staged = bae_package::footage::keep(&exercise, &dir.path().join("data")).unwrap();
    fs::remove_file(exercise).unwrap();
    let reopened = bae_package::open_project(staged).unwrap();
    assert!(reopened.missing().is_empty());
    assert_eq!(reopened.assets.package().unwrap().entries().len(), 1);
}
