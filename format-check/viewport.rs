
#[test]
fn svg_nested_coordinates() {
    let xml="<svg width='100' height='80'><symbol id='s' viewBox='0 0 10 5'><rect rx='2' ry='1' width='10' height='5'/></symbol><use href='#s' x='15' y='7' width='30' height='15'/></svg>";
    let board=parse(xml,"sizes",&mut BTreeSet::new()).unwrap();
    let mut items=&board.layers[0].items;
    while let [AiItem::Group(g)] = items.as_slice(){items=&g.items;}
    let [AiItem::Path(p)] = items.as_slice() else { panic!("{items:?}") };
    let path=bae_vector::path::to_bez_path(&p.subpaths[0]);
    eprintln!("{path:?}");
    assert_eq!(path.bounding_box(),Rect::new(15.,7.,45.,22.));
    let points=path.elements().iter().filter_map(|el| match el {
        kurbo::PathEl::MoveTo(p)|kurbo::PathEl::LineTo(p)|kurbo::PathEl::CurveTo(_,_,p) => Some(*p),
        _=>None,
    }).collect::<Vec<_>>();
    assert!(points.contains(&Point::new(21.,7.)) && points.contains(&Point::new(15.,10.)));
}
