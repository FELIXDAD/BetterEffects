#[test]
fn reopen_mcp_shape_groups() {
    use crate::aep;
    for n in 1..=5 {
        let bytes = std::fs::read(format!("snapshots/{n}.json")).unwrap();
        let st=stage(serde_json::from_slice(&bytes).unwrap());
        let doc = aep::with_ids(export(&st, &Default::default()), None);
        let bytes = aep::encode(&doc, &|_: &str| None).unwrap();
        std::fs::write(format!("/tmp/saved/Mcp{n}.aep"),&bytes).unwrap();
        assert_eq!(aep::missing(&doc, &bytes, true), None);
        let back = aep::read_aep(&bytes, "mcp.aep").unwrap();
        let mut group = find(&back.prims, "/comps/Scene/layers/Ink/contents/Spots/contents");
        if n == 3 { group=find(&group.children,"Inner/contents"); }
        assert_eq!(group.children.len(),13);
        for (i,c) in group.children.iter().enumerate().take(12) {
          assert_eq!(c.name,format!("Dot{i}"));
        }
        assert_eq!(group.children[12].name, "Paint");
        eprintln!("MCP {n} saved and reopened with all 13 children in order");
    }
}
