use super::*;
use serde_json::json;

#[test]
fn tab_saves_are_byte_stable() {
    fn session(order: impl Iterator<Item = u32>) -> Session {
        let mut s = Session::default();
        let comp = PrimPath::new("/comp").unwrap();
        s.open_comp(&comp);
        let tab = s.tabs.entry(comp).or_default();
        for n in order {
            let path = PrimPath::new(&format!("/comp/layer{n:02}")).unwrap();
            let name = format!("{path}#transform");
            tab.expanded.insert(name.clone());
            tab.closed.insert(name, Reveal::Keyframed);
            tab.folded.insert(path.clone(), Reveal::Modified);
            s.reveal.insert(path, Reveal::Animated);
        }
        s
    }
    let s = session((0..32).rev());
    let bytes = |s: &Session| serde_json::to_vec(&s.tab_state()).unwrap();
    let first = bytes(&s);
    assert_eq!(first, bytes(&s));
    let state = s.tab_state();
    let tab = &state[0]["/comp"];
    let names = (0..32)
        .map(|i| format!("/comp/layer{i:02}"))
        .collect::<Vec<_>>();
    let groups = names
        .iter()
        .map(|n| format!("{n}#transform"))
        .collect::<Vec<_>>();
    assert_eq!(tab["expanded"], json!(groups));
    let keys =
        |obj: &serde_json::Value| obj.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    assert_eq!(keys(&tab["closed"]), groups);
    assert_eq!(keys(&tab["folded"]), names);
    assert_eq!(keys(&state[1]), names);
    assert_eq!(first, bytes(&session(0..32)));
}
