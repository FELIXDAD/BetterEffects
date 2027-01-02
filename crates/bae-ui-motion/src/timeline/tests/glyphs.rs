//! Mark drawing and interaction use independent dimensions.

use super::*;

#[test]
fn timeline_glyphs_keep_the_old_target_and_batch_the_row() {
    let mut h = H::new();
    h.keys(ROT, &[(1., float(0.)), (3., float(1.)), (5., float(2.))]);
    let mut tl = h.bars();
    let key = h.key(ROT, 3.);
    let center = bar_key(&tl, &key);
    // Outside the nine-point mark but inside the 11 by 13 hit box.
    h.click(&mut tl, center + vec2(5., 6.), Modifiers::NONE);
    assert_eq!(h.session().lock().selected_keys, [key]);
    h.painted_meshes = Some(Vec::new());
    h.frame(&mut tl, vec![], Modifiers::NONE);
    let row = h
        .painted_meshes
        .as_ref()
        .unwrap()
        .iter()
        .find(|(_, mesh)| mesh.vertices.len() == 20 && mesh.calc_bounds().contains(center))
        .expect("one row, two end halves each and one solid middle");
    let v = &row.1.vertices;
    assert_eq!(v[8].pos + vec2(15., 15.), v[11].pos);
    assert!(v[0].uv.y < v[4].uv.y && v[16].uv.y < v[12].uv.y);
}

#[test]
fn timeline_glyphs_graph_squares_grow_on_selection() {
    let mut h = H::new();
    h.keys(ROT, &[(1., float(0.)), (3., float(1.))]);
    h.painted_text = Some(Vec::new());
    let mut tl = h.graph();
    let key = h.key(ROT, 1.);
    let center = key_pos(&mut tl, &key, 0);
    let square = |h: &H, side| {
        h.painted_fills
            .iter()
            .any(|(r, _)| r.size() == vec2(side, side) && r.center().distance(center) < 1.)
    };
    assert!(square(&h, 5.));
    h.click(&mut tl, center, Modifiers::NONE);
    h.frame(&mut tl, vec![], Modifiers::NONE);
    assert!(square(&h, 7.));
}
