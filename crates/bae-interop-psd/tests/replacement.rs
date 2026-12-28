use bae_interop_psd::{
    format::PsdFile,
    import::{Document, describe},
};
use bae_model::psd::LayerKey;

/// 工程按图层在 PSD 图层记录中的位置（.aep 的 PSD 图层索引）记住的图层，
/// 在 Photoshop 重新保存文件（每个图层都有 ID、且存在重名图层）后仍能找到原来那一层。
/// A layer the project knows by its place among the file's layer records
/// (an .aep's PSD layer index) keeps that layer when it is saved again from
/// Photoshop, which gives every layer an ID and shares the name among copies.
#[test]
fn index_keyed_layer_with_a_shared_name_finds_its_place() {
    let file = PsdFile::from_bytes(include_bytes!("fixtures/art.psd")).unwrap();
    let mut doc: Document = describe(&file).unwrap();
    let group = doc
        .layers
        .iter_mut()
        .find_map(|l| l.children.as_mut())
        .expect("a group with layers");
    let leaf = group
        .iter()
        .find(|l| l.children.is_none())
        .expect("a layer inside the group")
        .clone();
    let mut twin = leaf.clone();
    twin.key = LayerKey::Id(9001);
    twin.index = 9001;
    group.push(twin);
    // 复制出一个同名图层：现在文件里有两个同名图层，只能靠位置区分。
    // Two layers now share the name: only the place tells them apart.
    assert_eq!(
        doc.replacement(LayerKey::Index(leaf.index), Some(&leaf.name)),
        Some(leaf.key)
    );
    // 位置不对（那里不是这个名字的图层）时不应误认。
    // A place that does not hold that name is not it.
    let other = if leaf.index == 0 { 1 } else { 0 };
    assert_eq!(doc.replacement(LayerKey::Index(other), Some(&leaf.name)), None);
    // 按 Photoshop ID 的引用照常能找回，不依赖名字。
    // A Photoshop ID still finds its layer without the name.
    assert_eq!(doc.replacement(leaf.key, None), Some(leaf.key));
}
