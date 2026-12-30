
#[test]
fn hevc_queue_after_saving_aep() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = gui();
    new_comp(&mut h);
    key(&mut h, Modifiers::COMMAND | Modifiers::CTRL, Key::M);
    let queue = h.state().render_queue();
    {
        let mut q = queue.lock();
        let id = q.items()[0].id;
        let output = &mut q.item_mut(id).unwrap().outputs[0];
        output.set_format(bae_render::ExportFormat::Hevc);
        output.bits = 8;
        assert!(output.output.ends_with(".mp4"));
        eprintln!("Before .aep save: {:?}, {} bits", output.format, output.bits);
    }
    let file = dir.path().join("Demo.aep");
    h.state_mut().doc.save_as(&file).unwrap();
    assert!(file.is_file());
    drop(h);
    let mut notes = Vec::new();
    let again = open(&file, &mut notes);
    assert!(notes.is_empty(), "{notes:?}");
    let comps = bae_motion::query::comps(again.state().stage());
    let queue = again.state().render_queue();
    let q = queue.lock();
    eprintln!("Reopened AEP: {} bytes, {} comp(s), queue: {:?}", file.metadata().unwrap().len(), comps.len(), q.items().iter().map(|i| i.outputs[0].format).collect::<Vec<_>>());
    assert_eq!(comps.len(), 1);
    assert!(q.items().is_empty());
}
