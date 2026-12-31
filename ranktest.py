"""Instrument the actual preset order calculation with a counter on both revisions."""
from pathlib import Path
src = Path("crates/bae-motion/src/preset_save.rs")
text = src.read_text()
begin = text.index("    parts.",text.index("// The items of a list in their order"))
end = text.index("\n",begin)
sort = text[begin:end]
assert sort.count("rank(&p.path)") == 1
sort = sort.replace("rank(&p.path)", "{ calls += 1; rank(&p.path) }")
src.write_text(text + '''
#[test]
fn preset_ranks_are_made_at_most_once_per_part() {
    let mut parts: Vec<_> = (0..24).rev().map(|n| FfxPart {
        path: vec![(EFFECTS.to_string(), Some(n % 4))],
        name: n.to_string(),
    }).collect();
    let mut calls = 0;
''' + sort + '''
    let got: Vec<_> = parts.iter().map(|p| p.name.parse::<usize>().unwrap()).collect();
    let want: Vec<_> = (0..4).flat_map(|k| (0..24).rev().filter(move |n| n % 4 == k)).collect();
    assert_eq!(got, want);
    assert!(calls <= parts.len(), "too many preset ranks: {calls}");
}
''')
