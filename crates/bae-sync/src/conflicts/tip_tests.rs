use super::*;
use bae_model::loro::ExportMode;

fn compare(doc: &LoroDoc, id: ID, fast: bool) {
    let c = doc.get_change(id).unwrap();
    let result = tip_base(doc, &doc.oplog_vv(), &c);
    assert_eq!(result.is_some(), fast);
    if let Some(base) = result {
        let expected = doc.frontiers_to_vv(&c.deps).unwrap();
        assert_eq!(base.len(), expected.len());
        for (peer, end) in expected.iter() {
            assert_eq!(base.get(peer), Some(end));
        }
    }
}

fn edit(doc: &LoroDoc, x: i32) -> ID {
    doc.get_map("data").insert("x", x).unwrap();
    doc.commit();
    doc.oplog_frontiers().as_single().unwrap()
}

fn merge(from: &LoroDoc, to: &LoroDoc) {
    let data = from.export(ExportMode::updates(&to.oplog_vv())).unwrap();
    to.import(&data).unwrap();
}

#[test]
fn same_author_uses_the_start_of_the_coalesced_change() {
    let doc = LoroDoc::new();
    doc.set_change_merge_interval(1000);
    let first = edit(&doc, 1);
    let last = edit(&doc, 2);
    assert_eq!(doc.get_change(last).unwrap().id, first);
    compare(&doc, last, true);
}

#[test]
fn sole_tip_matches_dependencies_across_random_merges_and_shallow_roots() {
    let mut state = 81_u32;
    let mut next = || {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        state >> 8
    };
    for trial in 0..400 {
        let seed = LoroDoc::new();
        seed.set_peer_id(1).unwrap();
        for _ in 0..2 + next() % 6 {
            edit(&seed, next() as i32 + 10);
        }
        let cut = seed.oplog_frontiers();
        let data = seed
            .export(if trial % 2 == 0 {
                ExportMode::shallow_snapshot(&cut)
            } else {
                ExportMode::Snapshot
            })
            .unwrap();
        let docs = [2, 3, 4].map(|peer| {
            let d = LoroDoc::new();
            d.import(&data).unwrap();
            d.set_peer_id(peer).unwrap();
            d.set_change_merge_interval(if next().is_multiple_of(2) { -1 } else { 100 });
            d
        });
        let a = &docs[0];
        let b = &docs[1];
        let first = edit(a, 1);
        edit(b, 2);
        merge(b, a);
        compare(a, first, false);
        let joined = edit(a, 3);
        compare(a, joined, true);
        compare(a, first, false);
        for _ in 0..12 {
            let n = next() as usize % 3;
            let d = &docs[n];
            if !next().is_multiple_of(3) {
                merge(&docs[(n + 1 + next() as usize % 2) % 3], d);
            }
            let tip = edit(d, next() as i32 + 10);
            compare(d, tip, true);
        }
    }
}
