//! Synthetic RIFX fixture. Keep unknown data, even non-zero alignment
//! bytes. No AE file or output plug-in needed.
use bae_interop_ae::{
    Interchange, aep, export, format::Generator, open_document_into, plan_import,
};
use bae_model::{AttrSpec, FrameRate, PrimSpec, PrimTree, PrimType, Project, Stage, Time, Value};
use std::path::Path;

const NONE: fn(&str) -> Option<bae_model::EffectDef> = |_| None;

fn chunk(tag: &[u8; 4], bytes: &[u8]) -> Vec<u8> {
    let mut out = tag.to_vec();
    out.extend((bytes.len() as u32).to_be_bytes());
    out.extend(bytes);
    if bytes.len() % 2 == 1 {
        out.push(0x9b);
    }
    out
}

fn fixture(ids: &[u32]) -> (Vec<u8>, Vec<u8>) {
    let mut doc = Interchange::new(Generator {
        name: "test".into(),
        version: "1".into(),
    });
    let mut comps = PrimTree {
        name: "comps".into(),
        spec: PrimSpec::default(),
        children: vec![],
    };
    for id in [13, 25] {
        let mut spec = PrimSpec::def(PrimType::COMP);
        for (attr, value) in [
            ("ae:id", Value::Int(id)),
            ("width", Value::Int(65)),
            ("height", Value::Int(33)),
            ("frame_rate", Value::FrameRate(FrameRate::FPS_24)),
            ("duration", Value::Time(Time::from_seconds(0.125))),
        ] {
            spec.attrs.insert(attr.into(), AttrSpec::with_value(value));
        }
        comps.children.push(PrimTree {
            name: format!("Comp{id}"),
            spec,
            children: vec![],
        });
    }
    doc.prims.push(comps);
    let mut file = aep::encode(&doc, &NONE).unwrap();
    let at = file.windows(4).position(|w| w == b"LRdr").unwrap() - 8;
    let len = u32::from_be_bytes(file[at + 4..at + 8].try_into().unwrap()) as usize;
    let mut header = [0; 52];
    header[8..12].copy_from_slice(&(ids.len() as u32).to_be_bytes());
    header[16..20].copy_from_slice(&2246u32.to_be_bytes());
    let mut list = b"list".to_vec();
    list.extend(chunk(b"lhd3", &header));
    let mut data = vec![0; 2246 * ids.len()];
    for (row, id) in data.chunks_exact_mut(2246).zip(ids) {
        row[8..12].copy_from_slice(&id.to_be_bytes());
    }
    if !data.is_empty() {
        list.extend(chunk(b"ldat", &data));
    }
    let mut queue = b"LRdr".to_vec();
    queue.extend(chunk(b"Rhed", &[0; 20]));
    queue.extend(chunk(b"Rout", &[0; 4]));
    queue.extend(chunk(b"LIST", &list));
    for _ in ids {
        let mut item = b"LItm".to_vec();
        item.extend(chunk(b"xopt", b"\0\xffLRdr\0"));
        item.extend(chunk(b"xopt", b"second.mov\0"));
        queue.extend(chunk(b"LIST", &item));
    }
    queue.extend(chunk(b"junk", b"unrecognised\0"));
    let queue = chunk(b"LIST", &queue);
    file.splice(at..at + 8 + len, queue.iter().copied());
    let size = (file.len() - 8) as u32;
    file[4..8].copy_from_slice(&size.to_be_bytes());
    (file, queue)
}

fn assert_kept(bytes: &[u8], queue: &[u8]) {
    let at = bytes
        .windows(4)
        .position(|w| w == b"LRdr")
        .expect("missing queue")
        - 8;
    assert!(bytes[at..].starts_with(queue), "render queue changed");
}

#[test]
fn unchanged_queue_survives_rewrite_patch_and_native_project() {
    for ids in [&[][..], &[25], &[25, 25], &[25, 13]] {
        let (file, queue) = fixture(ids);
        let doc = aep::read_aep(&file, "queue.aep").unwrap();
        assert_kept(&aep::encode(&doc, &NONE).unwrap(), &queue);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bridge.bae");
        let mut project = Project::new();
        open_document_into(&doc, Path::new("queue.aep"), &mut project.stage, &NONE).unwrap();
        project.save_as(&path).unwrap();
        let reopened = Project::open(&path).unwrap();
        let before = export::export(&reopened.stage, &Default::default());
        let mut after = before.clone();
        let comps = after.prims.iter_mut().find(|t| t.name == "comps").unwrap();
        comps.children[0]
            .spec
            .attrs
            .insert("width".into(), AttrSpec::with_value(Value::Int(128)));
        let after = aep::with_ids(after, Some((&before, &file)));
        assert_kept(&aep::encode(&after, &NONE).unwrap(), &queue);
        let edited = aep::encode_edits(&file, &before, &after, &NONE).unwrap();
        assert_ne!(file, edited);
        assert_kept(&edited, &queue);
        let (older, _) = aep::for_older(&edited, aep::Older::V25).unwrap();
        assert_kept(&older, &queue);
        assert_kept(&aep::current(&older).unwrap(), &queue);
    }
}

#[test]
fn importing_items_does_not_replace_the_project_queue() {
    let (file, _) = fixture(&[25]);
    let doc = aep::read_aep(&file, "import.aep").unwrap();
    let plan = plan_import(
        &doc,
        Path::new("import.aep"),
        &Stage::new(),
        &NONE,
        &Default::default(),
    )
    .unwrap();
    assert!(plan.settings.iter().all(|(k, _)| k != "ae:renderQueue"));
}

#[test]
fn queued_comp_must_still_exist() {
    let (file, _) = fixture(&[25, 13]);
    let doc = aep::read_aep(&file, "queue.aep").unwrap();
    let mut after = doc.clone();
    after
        .prims
        .iter_mut()
        .find(|t| t.name == "comps")
        .unwrap()
        .children
        .clear();
    assert!(aep::encode(&after, &NONE).is_err());
    assert!(aep::encode_edits(&file, &doc, &after, &NONE).is_err());
}

#[test]
fn saved_queue_cannot_add_another_root_chunk() {
    let (file, mut queue) = fixture(&[13]);
    let mut doc = aep::read_aep(&file, "queue.aep").unwrap();
    queue.extend(chunk(b"fake", b"unexpected"));
    let project = doc.prims.iter_mut().find(|t| t.name == "project").unwrap();
    project.spec.attrs.insert(
        "ae:renderQueue".into(),
        AttrSpec::with_value(Value::Bytes(queue.into())),
    );
    assert!(aep::encode(&doc, &NONE).is_err());
}
