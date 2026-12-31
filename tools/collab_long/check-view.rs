use bae_model::{AuthorId, Op, project::Project};
use bae_sync::{
    History, Line,
    history::{prepare_past_layers, prepared_count, view_sizes},
};
#[test]
fn the_shared_mask_document_skips_all_prefetch() {
    let mut stage = Project::open(std::env::var("SEED").unwrap()).unwrap().stage;
    let author = AuthorId::new("user:reader").unwrap();
    let mut h = History::new();
    let cp = h
        .create_checkpoint(&Line::Main, &stage, &author, "v1", "")
        .unwrap();
    let start = std::time::Instant::now();
    let (size, replay) = view_sizes(&stage, Some(&cp.version));
    println!(
        "SIZE encoded={size} replay={replay} elapsed={:?}",
        start.elapsed()
    );
    assert!(size > 300_000_000 && size < 400_000_000);
    assert_eq!(replay, 0);
    prepare_past_layers(&stage, std::slice::from_ref(&cp.version));
    assert_eq!(prepared_count(), 0);
    let held = h.view(&stage, &cp.id).unwrap();
    stage
        .transact(&author, "marker", |tx| {
            tx.apply(Op::SetMeta {
                key: "mark".into(),
                value: Some("later".into()),
            })
        })
        .unwrap();
    assert_eq!(held.stage().sublayers().next().unwrap().meta("mark"), None);
    let (size, replay) = view_sizes(&stage, Some(&cp.version));
    println!("SIZE after_edit={size} replay={replay}");
    assert_eq!(size, replay);
    assert!(replay > 300_000_000);
    prepare_past_layers(&stage, &[cp.version]);
    assert_eq!(prepared_count(), 0);
}
